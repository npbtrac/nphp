//! PHP's functions on numbers (epic 20, story 6), written once for both
//! modes: interpreter mode calls them from `script_interpreter.rs`,
//! compiled programs carry them in a piece of the runtime of their own
//! (`runtime/numbers_runtime.rs`), and only when the script can call one.
//!
//! [`NUMBER_FUNCTION_ITEMS`] says how many values each takes and names its
//! parameters; [`call_number_function`] does the call, with PHP's
//! conversions, warnings and errors. The functions of the C library that
//! PHP calls are in `float_functions.rs`, and the numbers after a seed in
//! `seeded_source.rs`.

use crate::array_blocks::ArrayView;
use crate::array_items::ItemValue;
use crate::float_functions::*;
use crate::php_messages::{NoticeList, TextBuffer, ValueNotice};
use crate::random_source::{RandomSource, measure_range};
use crate::seeded_source::{
    LARGEST_NUMBER, fill_secure_bytes, is_seeded, pick_within, start_seeded, use_seeded,
};
use crate::type_functions::{TYPE_FUNCTION_ITEMS, call_type_function, read_whole_text};
use crate::value_rules::float_power::{
    convert_whole, has_fused_path, is_path_fused, raise_power, raise_usual_exponential,
    raise_usual_power, round_at_once,
};
use crate::value_rules::*;

/// Any number of values, for [`NumberFunction::most_count`].
const ANY_COUNT: u8 = u8::MAX;
/// The most bytes [`write_float_digits`] writes: the largest float has 1024
/// digits in base 2.
const MAX_DIGITS: usize = 1100;
/// The digits of bases up to 36.
const DIGIT_BYTES: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
/// `MT_RAND_PHP`.
const OLD_VARIANT_MODE: i64 = 1;

/// A number function's name and parameters.
pub(crate) struct NumberFunction {
    pub(crate) function_name: &'static str,
    /// How many values it needs, and how many it takes.
    needed_count: u8,
    most_count: u8,
    parameter_names: &'static [&'static str],
}

impl NumberFunction {
    pub(crate) const fn create_item(
        function_name: &'static str,
        needed_count: u8,
        most_count: u8,
        parameter_names: &'static [&'static str],
    ) -> NumberFunction {
        NumberFunction {
            function_name,
            needed_count,
            most_count,
            parameter_names,
        }
    }

    /// PHP's ArgumentCountError for `given_count` values, when the
    /// function doesn't take as many.
    fn check_count(&self, given_count: u32) -> Result<(), FunctionFailure<'static>> {
        let expected_text = if given_count < u32::from(self.needed_count) {
            match (self.needed_count, self.needed_count == self.most_count) {
                (1, true) => "exactly 1 argument",
                (2, true) => "exactly 2 arguments",
                (3, true) => "exactly 3 arguments",
                _ => "at least 1 argument",
            }
        } else if self.most_count != ANY_COUNT && given_count > u32::from(self.most_count) {
            match (self.most_count, self.needed_count == self.most_count) {
                (0, _) => "exactly 0 arguments",
                (1, _) => "exactly 1 argument",
                (2, true) => "exactly 2 arguments",
                (3, true) => "exactly 3 arguments",
                (2, false) => "at most 2 arguments",
                _ => "at most 3 arguments",
            }
        } else {
            return Ok(());
        };
        Err(FunctionFailure::WrongCount(
            self.function_name,
            expected_text,
            given_count,
        ))
    }
}

/// The functions, in the order of their numbers down from
/// [`FIRST_NUMBER_FUNCTION`].
const NUMBER_FUNCTION_ITEMS: [NumberFunction; 37] = [
    NumberFunction::create_item("abs", 1, 1, &["num"]),
    NumberFunction::create_item("ceil", 1, 1, &["num"]),
    NumberFunction::create_item("floor", 1, 1, &["num"]),
    NumberFunction::create_item("round", 1, 3, &["num", "precision", "mode"]),
    NumberFunction::create_item("sqrt", 1, 1, &["num"]),
    NumberFunction::create_item("pow", 2, 2, &["num", "exponent"]),
    NumberFunction::create_item("fpow", 2, 2, &["num", "exponent"]),
    NumberFunction::create_item("intdiv", 2, 2, &["num1", "num2"]),
    NumberFunction::create_item("fmod", 2, 2, &["num1", "num2"]),
    NumberFunction::create_item("fdiv", 2, 2, &["num1", "num2"]),
    NumberFunction::create_item("exp", 1, 1, &["num"]),
    NumberFunction::create_item("log", 1, 2, &["num", "base"]),
    NumberFunction::create_item("log10", 1, 1, &["num"]),
    NumberFunction::create_item("pi", 0, 0, &[]),
    NumberFunction::create_item("hypot", 2, 2, &["x", "y"]),
    NumberFunction::create_item("deg2rad", 1, 1, &["num"]),
    NumberFunction::create_item("rad2deg", 1, 1, &["num"]),
    NumberFunction::create_item("min", 1, ANY_COUNT, &["value"]),
    NumberFunction::create_item("max", 1, ANY_COUNT, &["value"]),
    NumberFunction::create_item("is_finite", 1, 1, &["num"]),
    NumberFunction::create_item("is_infinite", 1, 1, &["num"]),
    NumberFunction::create_item("is_nan", 1, 1, &["num"]),
    NumberFunction::create_item("bindec", 1, 1, &["binary_string"]),
    NumberFunction::create_item("decbin", 1, 1, &["num"]),
    NumberFunction::create_item("hexdec", 1, 1, &["hex_string"]),
    NumberFunction::create_item("dechex", 1, 1, &["num"]),
    NumberFunction::create_item("octdec", 1, 1, &["octal_string"]),
    NumberFunction::create_item("decoct", 1, 1, &["num"]),
    NumberFunction::create_item("base_convert", 3, 3, &["num", "from_base", "to_base"]),
    NumberFunction::create_item("mt_rand", 0, 2, &["min", "max"]),
    NumberFunction::create_item("mt_srand", 0, 2, &["seed", "mode"]),
    NumberFunction::create_item("srand", 0, 2, &["seed", "mode"]),
    NumberFunction::create_item("random_int", 2, 2, &["min", "max"]),
    NumberFunction::create_item("random_bytes", 1, 1, &["length"]),
    NumberFunction::create_item("getrandmax", 0, 0, &[]),
    NumberFunction::create_item("mt_getrandmax", 0, 0, &[]),
    NumberFunction::create_item("lcg_value", 0, 0, &[]),
];
/// `rand`, whose number is with the first functions nphp had.
const RAND_ITEM: NumberFunction = NumberFunction::create_item("rand", 0, 2, &["min", "max"]);

/// A call of a number function.
#[derive(Clone, Copy)]
pub struct NumberCall {
    pub function_number: i64,
    pub argument_count: u32,
    /// Whether the call is in code with `declare(strict_types=1)`: a value
    /// of another type than the parameter's then stops the script, but for
    /// a whole number given for a float.
    pub is_strict: bool,
}

/// What a number function gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GivenNumber {
    NullValue,
    BooleanValue(bool),
    NumberValue(NumberValue),
    /// One of its values, as it is: by its index.
    ArgumentValue(u32),
    /// An element of its first value, an array: by its place.
    ElementValue(u32),
    /// A string: the digits of a number in a base ([`write_digits`]).
    NumberDigits(NumberValue, u8),
    /// One of its values, made an array: by its index.
    ArgumentArray(u32),
    /// A string that is written in nphp.
    NamedText(&'static str),
    /// A number as `(string)` shows it: not NAN, which warns.
    NumberText(NumberValue),
    /// A string of as many random bytes
    /// ([`crate::seeded_source::fill_secure_bytes`]).
    SecureBytes(u64),
}

/// A call whose values need no conversion, no warning and no message, as
/// nearly every call's: numbers, and strings of nothing but digits for
/// `hexdec` and those like it. `None` for any other call, which
/// [`call_number_function`] does.
#[inline(always)]
pub fn call_quick_function<'value>(
    number_call: NumberCall,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    random_source: &mut RandomSource,
) -> Option<GivenNumber> {
    match number_call.argument_count {
        1 => call_quick_single(number_call.function_number, read_argument(0)),
        2 => call_quick_pair(
            number_call.function_number,
            read_argument(0),
            read_argument(1),
            random_source,
        ),
        _ => call_quick_list(number_call, read_argument, random_source),
    }
}

/// [`call_quick_function`] of one value.
#[inline(always)]
fn call_quick_single(function_number: i64, first_view: ValueView<'_>) -> Option<GivenNumber> {
    use NumberValue::{FloatNumber, IntegerNumber};
    let (float_value, whole_value) = match first_view {
        ValueView::IntegerNumber(integer_value) => {
            (convert_whole(integer_value), Some(integer_value))
        }
        ValueView::FloatNumber(float_value) => (float_value, None),
        ValueView::TextBytes(digit_text) => {
            let base_shift = match function_number {
                READ_BINARY_FUNCTION => 1,
                READ_OCTAL_FUNCTION => 3,
                READ_HEX_FUNCTION => 4,
                _ => return None,
            };
            return read_plain_digits(digit_text, 1 << base_shift)
                .map(|whole_number| GivenNumber::NumberValue(IntegerNumber(whole_number)));
        }
        _ => return None,
    };
    let given_float = match function_number {
        ABSOLUTE_FUNCTION => match whole_value {
            Some(integer_value) => {
                return Some(GivenNumber::NumberValue(IntegerNumber(
                    integer_value.checked_abs()?,
                )));
            }
            None => float_value.abs(),
        },
        ROUND_DOWN_FUNCTION => round_down(float_value),
        ROUND_UP_FUNCTION => round_up(float_value),
        SQUARE_ROOT_FUNCTION => find_square_root(float_value),
        ROUND_FUNCTION if whole_value.is_some() => float_value,
        ROUND_FUNCTION => round_float(float_value, 0, HALF_UP_MODE),
        EXPONENTIAL_FUNCTION => find_exponential(float_value),
        NATURAL_LOG_FUNCTION => find_natural_log(float_value),
        COMMON_LOG_FUNCTION => find_common_log(float_value),
        TO_RADIANS_FUNCTION => float_value / 180.0 * core::f64::consts::PI,
        TO_DEGREES_FUNCTION => float_value / core::f64::consts::PI * 180.0,
        IS_NAN_FUNCTION => return Some(GivenNumber::BooleanValue(float_value.is_nan())),
        IS_FINITE_FUNCTION => return Some(GivenNumber::BooleanValue(float_value.is_finite())),
        IS_INFINITE_FUNCTION => {
            return Some(GivenNumber::BooleanValue(float_value.is_infinite()));
        }
        WRITE_BINARY_FUNCTION => {
            return Some(GivenNumber::NumberDigits(IntegerNumber(whole_value?), 2));
        }
        WRITE_OCTAL_FUNCTION => {
            return Some(GivenNumber::NumberDigits(IntegerNumber(whole_value?), 8));
        }
        WRITE_HEX_FUNCTION => {
            return Some(GivenNumber::NumberDigits(IntegerNumber(whole_value?), 16));
        }
        _ => return None,
    };
    Some(GivenNumber::NumberValue(FloatNumber(given_float)))
}

/// [`call_quick_function`] of two values.
#[inline(always)]
fn call_quick_pair(
    function_number: i64,
    first_view: ValueView<'_>,
    second_view: ValueView<'_>,
    random_source: &mut RandomSource,
) -> Option<GivenNumber> {
    use NumberValue::{FloatNumber, IntegerNumber};
    if let (ValueView::IntegerNumber(first_number), ValueView::IntegerNumber(second_number)) =
        (first_view, second_view)
    {
        let given_integer = match function_number {
            DIVIDE_WHOLE_FUNCTION if second_number != 0 => {
                first_number.checked_div(second_number)?
            }
            RAISE_FUNCTION => raise_whole_number(first_number, second_number)?,
            LEAST_FUNCTION | LEAST_PAIR_FUNCTION => first_number.min(second_number),
            GREATEST_FUNCTION | GREATEST_PAIR_FUNCTION => first_number.max(second_number),
            MERSENNE_RAND_FUNCTION if first_number <= second_number => {
                let range_size = measure_range(first_number, second_number);
                random_source.pick_random(first_number, range_size)
            }
            _ => {
                return call_quick_floats(
                    function_number,
                    convert_whole(first_number),
                    convert_whole(second_number),
                );
            }
        };
        return Some(GivenNumber::NumberValue(IntegerNumber(given_integer)));
    }
    if let (
        ROUND_FUNCTION,
        ValueView::FloatNumber(float_value),
        ValueView::IntegerNumber(place_count),
    ) = (function_number, first_view, second_view)
    {
        let place_count = i32::try_from(place_count).ok()?;
        return Some(GivenNumber::NumberValue(FloatNumber(round_float(
            float_value,
            place_count,
            HALF_UP_MODE,
        ))));
    }
    if let (INTEGER_VALUE_FUNCTION, ValueView::IntegerNumber(base_number)) =
        (function_number, second_view)
    {
        return read_whole_text(first_view, base_number).map(GivenNumber::NumberValue);
    }
    let (first_float, second_float) = match (first_view, second_view) {
        (ValueView::FloatNumber(first_float), ValueView::FloatNumber(second_float)) => {
            (first_float, second_float)
        }
        (ValueView::IntegerNumber(first_number), ValueView::FloatNumber(second_float)) => {
            (convert_whole(first_number), second_float)
        }
        (ValueView::FloatNumber(first_float), ValueView::IntegerNumber(second_number)) => {
            (first_float, convert_whole(second_number))
        }
        _ => return None,
    };
    match function_number {
        // `**` of whole numbers has rules of its own; 0 with an exponent
        // below 0 is deprecated.
        RAISE_FUNCTION if first_float != 0.0 => Some(GivenNumber::NumberValue(FloatNumber(
            raise_power(first_float, second_float),
        ))),
        LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION => {
            let (first_float, second_float) = find_float_pair(first_view, second_view)?;
            let takes_first = if function_number == GREATEST_PAIR_FUNCTION {
                first_float >= second_float
            } else {
                first_float < second_float
            };
            Some(GivenNumber::ArgumentValue(u32::from(!takes_first)))
        }
        _ => call_quick_floats(function_number, first_float, second_float),
    }
}

/// [`call_quick_function`] of two numbers taken as floats.
#[inline(always)]
fn call_quick_floats(
    function_number: i64,
    first_float: f64,
    second_float: f64,
) -> Option<GivenNumber> {
    let given_float = match function_number {
        RAISE_FLOAT_FUNCTION => raise_power(first_float, second_float),
        REMAINDER_FUNCTION => find_remainder(first_float, second_float),
        DIVIDE_FLOAT_FUNCTION => first_float / second_float,
        HYPOTENUSE_FUNCTION => find_hypotenuse(first_float, second_float),
        _ => return None,
    };
    Some(GivenNumber::NumberValue(NumberValue::FloatNumber(
        given_float,
    )))
}

/// [`call_quick_function`] of no value, or of three and more.
#[inline(always)]
fn call_quick_list<'value>(
    number_call: NumberCall,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    random_source: &mut RandomSource,
) -> Option<GivenNumber> {
    use NumberValue::IntegerNumber;
    let given_integer = match number_call.function_number {
        LEAST_FUNCTION | GREATEST_FUNCTION => pick_extreme(
            number_call.function_number,
            number_call.argument_count,
            |argument_index| match read_argument(argument_index) {
                ValueView::IntegerNumber(whole_number) => Some(whole_number),
                _ => None,
            },
        )?,
        RAND_FUNCTION | MERSENNE_RAND_FUNCTION if number_call.argument_count == 0 => {
            pick_plain_number(random_source)
        }
        CONVERT_BASE_FUNCTION if number_call.argument_count == 3 => {
            let (
                ValueView::TextBytes(digit_text),
                ValueView::IntegerNumber(old_base @ 2..=36),
                ValueView::IntegerNumber(new_base @ 2..=36),
            ) = (read_argument(0), read_argument(1), read_argument(2))
            else {
                return None;
            };
            let whole_number = read_plain_digits(digit_text, old_base as u8)?;
            return Some(GivenNumber::NumberDigits(
                IntegerNumber(whole_number),
                new_base as u8,
            ));
        }
        _ => return None,
    };
    Some(GivenNumber::NumberValue(IntegerNumber(given_integer)))
}

/// Whether [`find_usual_float`] knows a function of that many values.
pub const fn has_usual_form(function_number: i64, argument_count: u32) -> bool {
    match argument_count {
        1 => matches!(
            function_number,
            ROUND_FUNCTION
                | ROUND_DOWN_FUNCTION
                | ROUND_UP_FUNCTION
                | SQUARE_ROOT_FUNCTION
                | EXPONENTIAL_FUNCTION
                | NATURAL_LOG_FUNCTION
                | COMMON_LOG_FUNCTION
        ),
        2 => matches!(
            function_number,
            RAISE_FUNCTION
                | RAISE_FLOAT_FUNCTION
                | REMAINDER_FUNCTION
                | DIVIDE_FLOAT_FUNCTION
                | HYPOTENUSE_FUNCTION
        ),
        _ => false,
    }
}

/// A function of [`has_usual_form`] where it stands: the float it gives for
/// one value, or for two when there is a second. `None` for numbers with
/// rules of their own, which [`call_quick_function`] knows.
#[inline(always)]
pub fn find_usual_float(
    function_number: i64,
    first_float: f64,
    second_float: Option<f64>,
) -> Option<f64> {
    let Some(second_float) = second_float else {
        return match function_number {
            SQUARE_ROOT_FUNCTION => Some(find_square_root(first_float)),
            EXPONENTIAL_FUNCTION => raise_usual_exponential(first_float),
            NATURAL_LOG_FUNCTION => find_usual_log(first_float),
            COMMON_LOG_FUNCTION => find_usual_common(first_float),
            ROUND_FUNCTION if is_path_fused() => Some(round_half_up(first_float)),
            ROUND_DOWN_FUNCTION if is_path_fused() => Some(round_at_once::<1>(first_float)),
            ROUND_UP_FUNCTION if is_path_fused() => Some(round_at_once::<2>(first_float)),
            _ => None,
        };
    };
    match function_number {
        RAISE_FUNCTION | RAISE_FLOAT_FUNCTION => raise_usual_power(first_float, second_float),
        REMAINDER_FUNCTION => find_usual_remainder(first_float, second_float),
        DIVIDE_FLOAT_FUNCTION => Some(first_float / second_float),
        HYPOTENUSE_FUNCTION => find_usual_hypotenuse(first_float, second_float),
        _ => None,
    }
}

/// `min` or `max` of whole numbers alone; `None` for another function, for
/// no value, and once `read_whole` gives none.
#[inline(always)]
pub fn pick_extreme(
    function_number: i64,
    argument_count: u32,
    read_whole: impl Fn(u32) -> Option<i64>,
) -> Option<i64> {
    let takes_greatest = match function_number {
        LEAST_FUNCTION => false,
        GREATEST_FUNCTION => true,
        _ => return None,
    };
    (0..argument_count)
        .map(read_whole)
        .try_fold(None, |found_number: Option<i64>, next_number| {
            let next_number = next_number?;
            Some(Some(match found_number {
                Some(found_number) if takes_greatest => found_number.max(next_number),
                Some(found_number) => found_number.min(next_number),
                None => next_number,
            }))
        })
        .flatten()
}

/// The call of a number function: what it gives, or the error PHP throws.
/// PHP's warnings go in `notice_list`.
#[inline(always)]
pub fn call_number_function<'value>(
    number_call: NumberCall,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    random_source: &mut RandomSource,
    notice_list: &NoticeList,
) -> Result<GivenNumber, FunctionFailure<'static>> {
    // The runtime with `eval` calls them from the program's code and from
    // the code of `eval`: it has them once for both.
    #[cfg(nphp_runtime)]
    let read_argument: &dyn Fn(u32) -> ValueView<'value> = &read_argument;
    find_given_number(number_call, read_argument, random_source, notice_list)
}

#[inline(never)]
fn find_given_number<'value>(
    number_call: NumberCall,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    random_source: &mut RandomSource,
    notice_list: &NoticeList,
) -> Result<GivenNumber, FunctionFailure<'static>> {
    use NumberValue::{FloatNumber, IntegerNumber};
    let NumberCall {
        function_number,
        argument_count,
        is_strict,
    } = number_call;
    let listed_number = match function_number {
        LEAST_PAIR_FUNCTION => LEAST_FUNCTION,
        GREATEST_PAIR_FUNCTION => GREATEST_FUNCTION,
        _ => function_number,
    };
    let number_function = if function_number == RAND_FUNCTION {
        &RAND_ITEM
    } else if function_number <= FIRST_TYPE_FUNCTION {
        &TYPE_FUNCTION_ITEMS[(FIRST_TYPE_FUNCTION - listed_number) as usize]
    } else {
        &NUMBER_FUNCTION_ITEMS[(FIRST_NUMBER_FUNCTION - listed_number) as usize]
    };
    if function_number == COMBINED_FRACTION_FUNCTION {
        notice_list.add_notice(ValueNotice::DeprecatedUse(COMBINED_FRACTION_NOTICE));
    }
    if matches!(function_number, RAND_FUNCTION | MERSENNE_RAND_FUNCTION) {
        if argument_count == 0 {
            return Ok(GivenNumber::NumberValue(IntegerNumber(pick_plain_number(
                random_source,
            ))));
        }
        if argument_count != 2 {
            return Err(FunctionFailure::WrongCount(
                number_function.function_name,
                "exactly 2 arguments",
                argument_count,
            ));
        }
    }
    number_function.check_count(argument_count)?;
    let argument_reader = ArgumentReader {
        number_function,
        argument_count,
        is_strict,
        read_argument,
        notice_list,
    };
    let reader = &argument_reader;
    if function_number <= FIRST_TYPE_FUNCTION {
        return call_type_function(function_number, reader, notice_list);
    }
    let given_float = match function_number {
        ABSOLUTE_FUNCTION => match reader.find_number(0)? {
            IntegerNumber(integer_value)
                if let Some(positive_value) = integer_value.checked_abs() =>
            {
                return Ok(GivenNumber::NumberValue(IntegerNumber(positive_value)));
            }
            number_value => number_value.convert_to_float().abs(),
        },
        ROUND_UP_FUNCTION => round_up(reader.find_number(0)?.convert_to_float()),
        ROUND_DOWN_FUNCTION => round_down(reader.find_number(0)?.convert_to_float()),
        ROUND_FUNCTION => {
            let rounded_number = reader.find_number(0)?;
            let place_count = if argument_count > 1 {
                reader
                    .find_integer(1, "int")?
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
            } else {
                0
            };
            let round_mode = if argument_count > 2 {
                reader.find_integer(2, "RoundingMode|int")?
            } else {
                HALF_UP_MODE
            };
            if !(HALF_UP_MODE..=LAST_ROUND_MODE).contains(&round_mode) {
                return Err(reader.refuse_value(2, "be a valid rounding mode (RoundingMode::*)"));
            }
            match rounded_number {
                IntegerNumber(integer_value) if place_count >= 0 => integer_value as f64,
                _ => round_float(rounded_number.convert_to_float(), place_count, round_mode),
            }
        }
        SQUARE_ROOT_FUNCTION => find_square_root(reader.find_float(0)?),
        RAISE_FUNCTION => {
            let power_value = compute_arithmetic(
                ArithmeticOperator::PowerOperator,
                (reader.read_argument)(0),
                (reader.read_argument)(1),
                notice_list,
            )
            .map_err(FunctionFailure::OperationFailed)?;
            return Ok(GivenNumber::NumberValue(power_value));
        }
        RAISE_FLOAT_FUNCTION => raise_power(reader.find_float(0)?, reader.find_float(1)?),
        DIVIDE_WHOLE_FUNCTION => {
            let (left_number, right_number) = (
                reader.find_integer(0, "int")?,
                reader.find_integer(1, "int")?,
            );
            if right_number == 0 {
                return Err(FunctionFailure::OperationFailed(
                    OperationFailure::DivisionByZero,
                ));
            }
            return match left_number.checked_div(right_number) {
                Some(quotient_number) => {
                    Ok(GivenNumber::NumberValue(IntegerNumber(quotient_number)))
                }
                None => Err(FunctionFailure::WholeOverflow),
            };
        }
        REMAINDER_FUNCTION => find_remainder(reader.find_float(0)?, reader.find_float(1)?),
        DIVIDE_FLOAT_FUNCTION => reader.find_float(0)? / reader.find_float(1)?,
        EXPONENTIAL_FUNCTION => find_exponential(reader.find_float(0)?),
        NATURAL_LOG_FUNCTION => {
            let float_value = reader.find_float(0)?;
            if argument_count == 1 {
                find_natural_log(float_value)
            } else {
                let base_value = reader.find_float(1)?;
                if base_value == 2.0 {
                    find_binary_log(float_value)
                } else if base_value == 10.0 {
                    find_common_log(float_value)
                } else if base_value == 1.0 {
                    f64::NAN
                } else if base_value <= 0.0 {
                    return Err(reader.refuse_value(1, "be greater than 0"));
                } else {
                    find_natural_log(float_value) / find_natural_log(base_value)
                }
            }
        }
        COMMON_LOG_FUNCTION => find_common_log(reader.find_float(0)?),
        PI_VALUE_FUNCTION => core::f64::consts::PI,
        HYPOTENUSE_FUNCTION => find_hypotenuse(reader.find_float(0)?, reader.find_float(1)?),
        TO_RADIANS_FUNCTION => reader.find_float(0)? / 180.0 * core::f64::consts::PI,
        TO_DEGREES_FUNCTION => reader.find_float(0)? / core::f64::consts::PI * 180.0,
        LEAST_FUNCTION | GREATEST_FUNCTION => {
            if argument_count == 1 {
                let list_view = (reader.read_argument)(0);
                let ValueView::ArrayItems(array_view) = list_view else {
                    return Err(FunctionFailure::WrongType(
                        reader.find_spot(0),
                        "array",
                        find_given_name(list_view),
                    ));
                };
                return match find_extreme_place(array_view, function_number == GREATEST_FUNCTION) {
                    Some(place_index) => Ok(GivenNumber::ElementValue(place_index as u32)),
                    None => Err(reader.refuse_value(0, "contain at least one element")),
                };
            }
            let is_greatest = function_number == GREATEST_FUNCTION;
            return Ok(GivenNumber::ArgumentValue(find_extreme_value(
                argument_count,
                &reader.read_argument,
                is_greatest,
            )));
        }
        LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION => {
            return Ok(GivenNumber::ArgumentValue(find_extreme_pair(
                (reader.read_argument)(0),
                (reader.read_argument)(1),
                function_number == GREATEST_PAIR_FUNCTION,
            )));
        }
        IS_FINITE_FUNCTION => {
            return Ok(GivenNumber::BooleanValue(reader.find_float(0)?.is_finite()));
        }
        IS_INFINITE_FUNCTION => {
            return Ok(GivenNumber::BooleanValue(
                reader.find_float(0)?.is_infinite(),
            ));
        }
        IS_NAN_FUNCTION => return Ok(GivenNumber::BooleanValue(reader.find_float(0)?.is_nan())),
        READ_BINARY_FUNCTION | READ_OCTAL_FUNCTION | READ_HEX_FUNCTION => {
            let base_number = match function_number {
                READ_BINARY_FUNCTION => 2,
                READ_OCTAL_FUNCTION => 8,
                _ => 16,
            };
            let mut value_buffer = ValueBuffer::default();
            let digit_text = reader.find_text(0, &mut value_buffer)?;
            return Ok(GivenNumber::NumberValue(read_digits(
                digit_text,
                base_number,
                notice_list,
            )));
        }
        WRITE_BINARY_FUNCTION | WRITE_OCTAL_FUNCTION | WRITE_HEX_FUNCTION => {
            let base_number = match function_number {
                WRITE_BINARY_FUNCTION => 2,
                WRITE_OCTAL_FUNCTION => 8,
                _ => 16,
            };
            return Ok(GivenNumber::NumberDigits(
                IntegerNumber(reader.find_integer(0, "int")?),
                base_number,
            ));
        }
        CONVERT_BASE_FUNCTION => {
            let mut value_buffer = ValueBuffer::default();
            let digit_text = reader.find_text(0, &mut value_buffer)?;
            let (old_base, new_base) = (
                reader.find_integer(1, "int")?,
                reader.find_integer(2, "int")?,
            );
            for (argument_index, base_number) in [(1, old_base), (2, new_base)] {
                if !(2..=36).contains(&base_number) {
                    return Err(
                        reader.refuse_value(argument_index, "be between 2 and 36 (inclusive)")
                    );
                }
            }
            let read_number = read_digits(digit_text, old_base as u8, notice_list);
            if read_number.convert_to_float().is_infinite() {
                return Err(FunctionFailure::InfiniteBase(new_base));
            }
            return Ok(GivenNumber::NumberDigits(read_number, new_base as u8));
        }
        RAND_FUNCTION | MERSENNE_RAND_FUNCTION => {
            let (first_number, second_number) = (
                reader.find_integer(0, "int")?,
                reader.find_integer(1, "int")?,
            );
            let (low_value, high_value) = if first_number <= second_number {
                (first_number, second_number)
            } else if function_number == RAND_FUNCTION {
                (second_number, first_number)
            } else {
                return Err(
                    reader.refuse_value(1, "be greater than or equal to argument #1 ($min)")
                );
            };
            let picked_number =
                random_source.pick_random(low_value, measure_range(low_value, high_value));
            return Ok(GivenNumber::NumberValue(IntegerNumber(picked_number)));
        }
        SEED_FUNCTION | MERSENNE_SEED_FUNCTION => {
            let seed_number =
                if argument_count == 0 || (reader.read_argument)(0) == ValueView::NullValue {
                    None
                } else {
                    // PHP takes its low 32 bits.
                    Some(reader.find_integer(0, "?int")? as u32)
                };
            let is_old_variant =
                argument_count > 1 && reader.find_integer(1, "int")? == OLD_VARIANT_MODE;
            if is_old_variant {
                notice_list.add_notice(ValueNotice::DeprecatedUse(
                    "The MT_RAND_PHP variant of Mt19937 is deprecated",
                ));
            }
            if !start_seeded(seed_number, is_old_variant) {
                return Err(FunctionFailure::OperationFailed(
                    crate::script_memory::find_text_failure(),
                ));
            }
            return Ok(GivenNumber::NullValue);
        }
        SECURE_INTEGER_FUNCTION => {
            let (low_value, high_value) = (
                reader.find_integer(0, "int")?,
                reader.find_integer(1, "int")?,
            );
            if low_value > high_value {
                return Err(reader.refuse_value(0, "be less than or equal to argument #2 ($max)"));
            }
            let picked_offset = pick_within(high_value.wrapping_sub(low_value) as u64, || {
                let mut word_bytes = [0; 4];
                // The system always has some once it runs.
                let _ = fill_secure_bytes(&mut word_bytes);
                u32::from_ne_bytes(word_bytes)
            });
            return Ok(GivenNumber::NumberValue(IntegerNumber(
                low_value.wrapping_add(picked_offset as i64),
            )));
        }
        SECURE_BYTES_FUNCTION => {
            let byte_count = reader.find_integer(0, "int")?;
            if byte_count < 1 {
                return Err(reader.refuse_value(0, "be greater than 0"));
            }
            return Ok(GivenNumber::SecureBytes(byte_count as u64));
        }
        LARGEST_RAND_FUNCTION | LARGEST_MERSENNE_FUNCTION => {
            return Ok(GivenNumber::NumberValue(IntegerNumber(LARGEST_NUMBER)));
        }
        COMBINED_FRACTION_FUNCTION => {
            // PHP's `lcg_value` has a generator of its own, with no seed a
            // script can give: these are the fractions it can give.
            random_source.pick_from(1, 2_147_483_562) as f64 * 4.656_613e-10
        }
        _ => unreachable!("a number function"),
    };
    Ok(GivenNumber::NumberValue(FloatNumber(given_float)))
}

/// The value of a call that failed that a stack trace shows converted, as
/// the function already did it for its parameter: a string for
/// `base_convert`, a number for `round`, both the first, and a string for
/// the second of `settype`; with its index. `None` when all are shown as
/// given.
pub fn convert_shown_value<'shown>(
    function_number: i64,
    function_failure: &FunctionFailure<'_>,
    read_argument: impl Fn(u32) -> ValueView<'shown>,
    value_buffer: &'shown mut ValueBuffer,
) -> Option<(u32, ValueView<'shown>)> {
    match (function_number, function_failure) {
        (_, FunctionFailure::WrongCount(..)) => None,
        // Refused as given.
        (_, FunctionFailure::WrongType(argument_spot, ..))
            if argument_spot.argument_number == 1 =>
        {
            None
        }
        // The type's name itself was refused as given.
        (SET_TYPE_FUNCTION, FunctionFailure::WrongType(..)) => None,
        (CONVERT_BASE_FUNCTION | SET_TYPE_FUNCTION, _) => {
            let shown_index = u32::from(function_number == SET_TYPE_FUNCTION);
            let shown_text = format_value(
                read_argument(shown_index),
                value_buffer,
                &NoticeList::default(),
            );
            Some((shown_index, ValueView::TextBytes(shown_text)))
        }
        (
            ROUND_FUNCTION,
            FunctionFailure::WrongType(argument_spot, ..)
            | FunctionFailure::RefusedValue(argument_spot, _),
        ) if argument_spot.argument_number > 1 => {
            let shown_number = match read_argument(0) {
                ValueView::TextBytes(text_bytes) => parse_numeric_text(text_bytes).find_number(),
                ValueView::FloatNumber(float_value) => NumberValue::FloatNumber(float_value),
                ValueView::IntegerNumber(integer_value) => {
                    NumberValue::IntegerNumber(integer_value)
                }
                first_view => {
                    NumberValue::IntegerNumber((first_view == ValueView::BooleanValue(true)).into())
                }
            };
            Some((0, shown_number.into()))
        }
        _ => None,
    }
}

/// Gives `use_digits` a number written in base `base_number`
/// ([`GivenNumber::NumberDigits`]).
#[inline(always)]
pub fn write_digits<Made>(
    digit_number: NumberValue,
    base_number: u8,
    use_digits: impl FnOnce(&[u8]) -> Made,
) -> Made {
    match digit_number {
        NumberValue::IntegerNumber(integer_value) => {
            let mut digit_buffer = [0; 64];
            // One below 0 is shown as its 64 bits.
            use_digits(write_whole_digits(
                integer_value as u64,
                base_number,
                &mut digit_buffer,
            ))
        }
        NumberValue::FloatNumber(float_value) => {
            let mut digit_buffer = [0; MAX_DIGITS];
            use_digits(write_float_digits(
                float_value,
                base_number,
                &mut digit_buffer,
            ))
        }
    }
}

fn write_whole_digits(mut left_number: u64, base_number: u8, digit_buffer: &mut [u8; 64]) -> &[u8] {
    match base_number {
        2 => return write_shifted_digits::<1>(left_number, digit_buffer),
        8 => return write_shifted_digits::<3>(left_number, digit_buffer),
        16 => return write_shifted_digits::<4>(left_number, digit_buffer),
        _ => {}
    }
    let mut digit_start = digit_buffer.len();
    let mut write_digit = |digit_value: u64| {
        digit_start -= 1;
        digit_buffer[digit_start] = DIGIT_BYTES[digit_value as usize];
    };
    if base_number.is_power_of_two() {
        // A shift takes a cycle, a division more than twenty.
        let base_shift = base_number.trailing_zeros();
        loop {
            write_digit(left_number & (u64::from(base_number) - 1));
            left_number >>= base_shift;
            if left_number == 0 {
                break;
            }
        }
    } else {
        loop {
            write_digit(left_number % u64::from(base_number));
            left_number /= u64::from(base_number);
            if left_number == 0 {
                break;
            }
        }
    }
    &digit_buffer[digit_start..]
}

/// How many digits [`make_digit_group`] makes at once.
pub const DIGIT_GROUP_SIZE: usize = 8;
/// 1 in each byte of a group.
const EACH_BYTE: u64 = 0x0101_0101_0101_0101;
/// Eight times the digit "0".
const ZERO_DIGITS: u64 = 0x3030_3030_3030_3030;

/// The digits of a number, `BASE_SHIFT` bits each: with that known, no
/// step is a division.
#[inline(always)]
fn write_shifted_digits<const BASE_SHIFT: u32>(
    shown_number: u64,
    digit_buffer: &mut [u8; 64],
) -> &[u8] {
    let digit_count = count_shifted_digits::<BASE_SHIFT>(shown_number);
    let (digit_groups, _) = digit_buffer.as_chunks_mut::<DIGIT_GROUP_SIZE>();
    for (group_index, group_bytes) in (0..digit_count.div_ceil(DIGIT_GROUP_SIZE)).zip(digit_groups)
    {
        let digit_group = make_digit_group::<BASE_SHIFT>(shown_number, digit_count, group_index);
        *group_bytes = digit_group;
    }
    &digit_buffer[..digit_count]
}

/// How many digits of `BASE_SHIFT` bits a number has: 1 for 0.
#[inline(always)]
pub fn count_shifted_digits<const BASE_SHIFT: u32>(shown_number: u64) -> usize {
    (u64::BITS - (shown_number | 1).leading_zeros()).div_ceil(BASE_SHIFT) as usize
}

/// The digits from `8 * group_index` on, counted from the left, of a number
/// that has `digit_count` of them of `BASE_SHIFT` bits, all eight worked
/// out at once; past its last digit any bytes.
#[inline(always)]
pub fn make_digit_group<const BASE_SHIFT: u32>(
    shown_number: u64,
    digit_count: usize,
    group_index: usize,
) -> [u8; DIGIT_GROUP_SIZE] {
    // The group's last digit to the lowest bits.
    let after_count = digit_count as i32 - (DIGIT_GROUP_SIZE * (group_index + 1)) as i32;
    let group_bits = if after_count >= 0 {
        shown_number >> (after_count as u32 * BASE_SHIFT)
    } else {
        shown_number << (after_count.unsigned_abs() * BASE_SHIFT)
    };
    // Each digit's bits to a byte of their own, the first digit's last.
    let spread_bits = match BASE_SHIFT {
        1 => {
            // The multiplication puts each bit at the top of its byte.
            let spread_bits = (group_bits & 0xFF).wrapping_mul(0x8040_2010_0804_0201);
            return ((spread_bits & 0x8080_8080_8080_8080) >> 7 | 0x3030_3030_3030_3030)
                .to_le_bytes();
        }
        3 => {
            let half_bits = group_bits & 0xFF_FFFF;
            let half_bits = (half_bits | half_bits << 20) & 0x0000_0FFF_0000_0FFF;
            let pair_bits = (half_bits | half_bits << 10) & 0x003F_003F_003F_003F;
            (pair_bits | pair_bits << 5) & 0x0707_0707_0707_0707
        }
        _ => {
            let half_bits = group_bits & 0xFFFF_FFFF;
            let half_bits = (half_bits | half_bits << 16) & 0x0000_FFFF_0000_FFFF;
            let pair_bits = (half_bits | half_bits << 8) & 0x00FF_00FF_00FF_00FF;
            (pair_bits | pair_bits << 4) & 0x0F0F_0F0F_0F0F_0F0F
        }
    };
    // A digit above 9 is a letter, so many bytes further.
    let letter_marks = (spread_bits + 0x0606_0606_0606_0606) >> 4 & 0x0101_0101_0101_0101;
    let digit_group =
        spread_bits + 0x3030_3030_3030_3030 + letter_marks * u64::from(b'a' - b'9' - 1);
    digit_group.to_be_bytes()
}

#[cold]
#[inline(never)]
fn write_float_digits(
    float_value: f64,
    base_number: u8,
    digit_buffer: &mut [u8; MAX_DIGITS],
) -> &[u8] {
    let mut digit_start = MAX_DIGITS;
    let mut left_value = round_down(float_value);
    let base_value = f64::from(base_number);
    loop {
        digit_start -= 1;
        digit_buffer[digit_start] = DIGIT_BYTES[find_remainder(left_value, base_value) as usize];
        left_value /= base_value;
        if digit_start == 0 || left_value.abs() < 1.0 {
            break;
        }
    }
    &digit_buffer[digit_start..]
}

/// The whole number a string of nothing but digits in a base is, when
/// it has so few that it surely fits: the usual string. `None` for any
/// other, which [`read_digits`] reads.
#[inline(always)]
pub(crate) fn read_plain_digits(digit_text: &[u8], base_number: u8) -> Option<i64> {
    // As many digits as any base up to it can have in 63 bits.
    let most_count = match base_number {
        2 => 63,
        3..=8 => 21,
        9..=16 => 15,
        _ => 12,
    };
    if digit_text.len() > most_count {
        return None;
    }
    if base_number == 2 {
        return read_digit_groups::<1>(digit_text, gather_binary_group);
    }
    if base_number == 16 {
        return read_digit_groups::<4>(digit_text, gather_hex_group);
    }
    let mut whole_number = 0_u64;
    let mut greatest_digit = 0;
    if base_number.is_power_of_two() {
        // A shift takes a third of a multiplication's time.
        let base_shift = base_number.trailing_zeros();
        for &text_byte in digit_text {
            let digit_value = DIGIT_VALUES[usize::from(text_byte)];
            greatest_digit = greatest_digit.max(digit_value);
            whole_number = whole_number << base_shift | u64::from(digit_value);
        }
        return (greatest_digit < base_number).then_some(whole_number as i64);
    }
    for &text_byte in digit_text {
        let digit_value = DIGIT_VALUES[usize::from(text_byte)];
        greatest_digit = greatest_digit.max(digit_value);
        whole_number = whole_number
            .wrapping_mul(u64::from(base_number))
            .wrapping_add(u64::from(digit_value));
    }
    (greatest_digit < base_number).then_some(whole_number as i64)
}

/// The number of at most 63 bits whose digits, of `BASE_SHIFT` bits each,
/// are `digit_text`: eight at a time, after those that make no eight.
/// `gather_group` gives the number eight digits are, and bits other than 0
/// when a byte is none.
#[inline(always)]
fn read_digit_groups<const BASE_SHIFT: usize>(
    digit_text: &[u8],
    gather_group: impl Fn(u64) -> (u64, u64),
) -> Option<i64> {
    let (first_bytes, digit_groups) = digit_text.split_at(digit_text.len() % DIGIT_GROUP_SIZE);
    let mut whole_number = 0;
    let mut other_bits = 0;
    if !first_bytes.is_empty() {
        // The digits, then "0" up to eight, which are shifted out again.
        let first_count = first_bytes.len();
        let group_bytes = load_few_bytes(first_bytes) | ZERO_DIGITS << (8 * first_count);
        let (group_number, group_others) = gather_group(group_bytes);
        whole_number = group_number >> (BASE_SHIFT * (DIGIT_GROUP_SIZE - first_count));
        other_bits = group_others;
    }
    for group_bytes in digit_groups.as_chunks::<DIGIT_GROUP_SIZE>().0 {
        let (group_number, group_others) = gather_group(u64::from_le_bytes(*group_bytes));
        whole_number = whole_number << (BASE_SHIFT * DIGIT_GROUP_SIZE) | group_number;
        other_bits |= group_others;
    }
    (other_bits == 0).then_some(whole_number as i64)
}

/// 1 to 7 bytes, the first one lowest, with no loop: two halves that may
/// share bytes.
#[inline(always)]
fn load_few_bytes(few_bytes: &[u8]) -> u64 {
    let byte_count = few_bytes.len();
    if let (Some(first_half), Some(last_half)) =
        (few_bytes.first_chunk::<4>(), few_bytes.last_chunk::<4>())
    {
        return u64::from(u32::from_le_bytes(*first_half))
            | u64::from(u32::from_le_bytes(*last_half)) << (8 * (byte_count - 4));
    }
    let middle_index = byte_count / 2;
    u64::from(few_bytes[0])
        | u64::from(few_bytes[middle_index]) << (8 * middle_index)
        | u64::from(few_bytes[byte_count - 1]) << (8 * (byte_count - 1))
}

/// Eight digits of one bit: the multiplication puts the bit of each byte
/// next to the others, at the top.
#[inline(always)]
fn gather_binary_group(group_bytes: u64) -> (u64, u64) {
    let group_bits = group_bytes ^ ZERO_DIGITS;
    (
        (group_bits & EACH_BYTE).wrapping_mul(0x8040_2010_0804_0201) >> 56,
        group_bits & !EACH_BYTE,
    )
}

/// Eight digits of four bits, letters in either case.
#[inline(always)]
fn gather_hex_group(group_bytes: u64) -> (u64, u64) {
    const TOP_BITS: u64 = EACH_BYTE << 7;
    // Bytes below 128 from here on: a sum in one never reaches the next.
    // Its top bit says whether the byte is at least so much.
    let seven_bits = group_bytes & !TOP_BITS;
    let lower_bytes = seven_bits | (EACH_BYTE * 0x20);
    let is_at_least = |bytes: u64, low_byte: u8| bytes + EACH_BYTE * u64::from(128 - low_byte);
    let digit_marks = is_at_least(seven_bits, b'0') & !is_at_least(seven_bits, b'9' + 1);
    let letter_marks = is_at_least(lower_bytes, b'a') & !is_at_least(lower_bytes, b'f' + 1);
    let other_bits = (!(digit_marks | letter_marks) | group_bytes) & TOP_BITS;
    // A letter's low four bits are 1 for `a`.
    let digit_values = (group_bytes & (EACH_BYTE * 0x0F)) + ((letter_marks & TOP_BITS) >> 7) * 9;
    // The first digit on top, then pairs, fours and all eight together.
    let digit_values = digit_values.swap_bytes();
    let digit_pairs = (digit_values | digit_values >> 4) & 0x00FF_00FF_00FF_00FF;
    let digit_fours = (digit_pairs | digit_pairs >> 8) & 0x0000_FFFF_0000_FFFF;
    ((digit_fours | digit_fours >> 16) & 0xFFFF_FFFF, other_bits)
}

/// Each byte's value as a digit; one that is no digit has a value past
/// every base's.
static DIGIT_VALUES: [u8; 256] = {
    let mut digit_values = [u8::MAX; 256];
    let mut digit_index = 0;
    while digit_index < DIGIT_BYTES.len() {
        let digit_byte = DIGIT_BYTES[digit_index];
        digit_values[digit_byte as usize] = digit_index as u8;
        digit_values[digit_byte.to_ascii_uppercase() as usize] = digit_index as u8;
        digit_index += 1;
    }
    digit_values
};

/// Reads a call's values, as PHP converts them for its parameters.
pub(crate) struct ArgumentReader<'call, ReadArgument> {
    number_function: &'static NumberFunction,
    pub(crate) argument_count: u32,
    is_strict: bool,
    pub(crate) read_argument: ReadArgument,
    notice_list: &'call NoticeList,
}

impl<'value, ReadArgument: Fn(u32) -> ValueView<'value>> ArgumentReader<'_, ReadArgument> {
    fn find_spot(&self, argument_index: u32) -> ArgumentSpot {
        debug_assert!(argument_index < self.argument_count);
        ArgumentSpot {
            function_name: self.number_function.function_name,
            argument_number: argument_index as u8 + 1,
            parameter_name: self.number_function.parameter_names[argument_index as usize],
        }
    }

    #[cold]
    pub(crate) fn refuse_value(
        &self,
        argument_index: u32,
        rule_text: &'static str,
    ) -> FunctionFailure<'static> {
        FunctionFailure::RefusedValue(self.find_spot(argument_index), rule_text)
    }

    /// PHP's TypeError for a value of another type than `type_name`.
    #[cold]
    fn refuse_type(
        &self,
        argument_index: u32,
        type_name: &'static str,
        value_view: ValueView<'_>,
    ) -> FunctionFailure<'static> {
        FunctionFailure::WrongType(
            self.find_spot(argument_index),
            type_name,
            find_given_name(value_view),
        )
    }

    #[cold]
    fn add_null_notice(&self, argument_index: u32, type_name: &'static str) {
        self.notice_list.add_notice(ValueNotice::NullArgument(
            self.find_spot(argument_index),
            type_name,
        ));
    }

    /// A value for a parameter of type `int|float`.
    fn find_number(&self, argument_index: u32) -> Result<NumberValue, FunctionFailure<'static>> {
        self.convert_number(argument_index, "int|float")
    }

    /// A value for a parameter of type `float`.
    fn find_float(&self, argument_index: u32) -> Result<f64, FunctionFailure<'static>> {
        self.convert_number(argument_index, "float")
            .map(NumberValue::convert_to_float)
    }

    fn convert_number(
        &self,
        argument_index: u32,
        type_name: &'static str,
    ) -> Result<NumberValue, FunctionFailure<'static>> {
        let value_view = (self.read_argument)(argument_index);
        Ok(match value_view {
            ValueView::IntegerNumber(integer_value) => NumberValue::IntegerNumber(integer_value),
            ValueView::FloatNumber(float_value) => NumberValue::FloatNumber(float_value),
            _ if self.is_strict => {
                return Err(self.refuse_type(argument_index, type_name, value_view));
            }
            ValueView::BooleanValue(boolean_value) => {
                NumberValue::IntegerNumber(boolean_value.into())
            }
            ValueView::NullValue => {
                self.add_null_notice(argument_index, type_name);
                NumberValue::IntegerNumber(0)
            }
            ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
                TextNumber::WholeText(number_value) => number_value,
                _ => return Err(self.refuse_type(argument_index, type_name, value_view)),
            },
            ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => {
                return Err(self.refuse_type(argument_index, type_name, value_view));
            }
        })
    }

    /// A value for a parameter of type `int`, or one that takes `int`
    /// beside other types: `type_name`.
    pub(crate) fn find_integer(
        &self,
        argument_index: u32,
        type_name: &'static str,
    ) -> Result<i64, FunctionFailure<'static>> {
        let value_view = (self.read_argument)(argument_index);
        if let ValueView::IntegerNumber(integer_value) = value_view {
            return Ok(integer_value);
        }
        if self.is_strict {
            return Err(self.refuse_type(argument_index, type_name, value_view));
        }
        if value_view == ValueView::NullValue {
            self.add_null_notice(argument_index, type_name);
            return Ok(0);
        }
        let argument_spot = self.find_spot(argument_index);
        convert_to_integer_argument(argument_spot, value_view, self.notice_list)
            .map_err(|_| self.refuse_type(argument_index, type_name, value_view))
    }

    /// A value for a parameter of type `string`.
    pub(crate) fn find_text<'text>(
        &self,
        argument_index: u32,
        value_buffer: &'text mut ValueBuffer,
    ) -> Result<&'text [u8], FunctionFailure<'static>>
    where
        'value: 'text,
    {
        let value_view = (self.read_argument)(argument_index);
        let argument_spot = self.find_spot(argument_index);
        let is_refused = match value_view {
            ValueView::TextBytes(_) => false,
            ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => true,
            _ => self.is_strict,
        };
        if is_refused {
            return Err(self.refuse_type(argument_index, "string", value_view));
        }
        Ok(convert_to_text_argument(
            argument_spot,
            value_view,
            value_buffer,
            self.notice_list,
        ))
    }
}

/// Whether a function may take a number with no seed: a compiled program
/// then keeps the state of `random_source` again.
#[inline(always)]
pub fn takes_random_number(function_number: i64) -> bool {
    matches!(
        function_number,
        RAND_FUNCTION | MERSENNE_RAND_FUNCTION | COMBINED_FRACTION_FUNCTION
    )
}

/// `rand()` and `mt_rand()` with no values: 31 random bits.
pub fn pick_plain_number(random_source: &mut RandomSource) -> i64 {
    if is_seeded()
        && let Some(seeded_word) = use_seeded(|seeded_source| seeded_source.produce_word())
    {
        return i64::from(seeded_word >> 1);
    }
    random_source.pick_from(0, LARGEST_NUMBER as u64 + 1)
}

/// `PHP_ROUND_HALF_UP`, `PHP_ROUND_HALF_DOWN`, `PHP_ROUND_HALF_EVEN`,
/// `PHP_ROUND_HALF_ODD`, then the modes PHP has only in `RoundingMode`,
/// whose numbers `round` takes too.
pub const HALF_UP_MODE: i64 = 1;
const HALF_DOWN_MODE: i64 = 2;
const HALF_EVEN_MODE: i64 = 3;
const HALF_ODD_MODE: i64 = 4;
const CEILING_MODE: i64 = 5;
const FLOOR_MODE: i64 = 6;
const TOWARD_ZERO_MODE: i64 = 7;
const AWAY_FROM_ZERO_MODE: i64 = 8;
const LAST_ROUND_MODE: i64 = 8;
/// The largest float below 0.5.
pub const BELOW_HALF_BITS: u64 = 0x3FDF_FFFF_FFFF_FFFF;

/// `round` of a float to a whole number, halves away from 0, in two steps:
/// the largest float below a half is added, which takes every fraction from
/// a half on to the next whole number and no other, then the fraction is
/// cut. (From 2^52 on the sum rounds back to the number.)
#[inline(always)]
fn round_half_up(float_value: f64) -> f64 {
    round_at_once::<3>(float_value + f64::from_bits(BELOW_HALF_BITS).copysign(float_value))
}

/// `round` of a float (`_php_math_round`).
pub fn round_float(float_value: f64, place_count: i32, round_mode: i64) -> f64 {
    if place_count == 0 && round_mode == HALF_UP_MODE {
        // The usual call: what the steps below do when nothing is shifted,
        // with none of their divisions. A float with a fraction is so
        // small that adding a half to its whole part is exact; from 2^52
        // on there is no fraction (NAN goes that way too).
        if has_fused_path() {
            return round_half_up(float_value);
        }
        let value_size = float_value.abs();
        if !is_below_fractions(value_size) {
            return float_value;
        }
        let whole_size = cut_small_fraction(value_size);
        let rounded_size = pick_float(value_size >= whole_size + 0.5, whole_size + 1.0, whole_size);
        return rounded_size.copysign(float_value);
    }
    if !float_value.is_finite() || float_value == 0.0 {
        return float_value;
    }
    if place_count == 0 && float_value == cut_fraction(float_value) {
        return float_value;
    }
    let place_count = place_count.max(i32::MIN + 1);
    let ten_power = find_ten_power(place_count.unsigned_abs());
    let has_places = place_count > 0;
    let shift_down = |shifted_value: f64| {
        if has_places {
            shifted_value / ten_power
        } else {
            shifted_value * ten_power
        }
    };
    let shifted_value = if has_places {
        float_value * ten_power
    } else {
        float_value / ten_power
    };
    let mut rounded_value = cut_fraction(shifted_value);
    let sign_step = 1.0_f64.copysign(float_value);
    // `0.285 * 10 ** 10` is a little below 2850000000: the next whole
    // number is the right one when it gives the value back.
    let next_value = rounded_value + sign_step;
    if shift_down(next_value) == float_value {
        rounded_value = next_value;
    }
    // Past a float's digits: there is nothing to round.
    if rounded_value.abs() >= 1e16 {
        return float_value;
    }
    rounded_value = round_to_mode(rounded_value, float_value, shift_down, round_mode);
    if place_count.unsigned_abs() < 23 {
        return shift_down(rounded_value);
    }
    // Powers of ten past 10^22 are not exact: PHP writes the number as
    // text, and reads that.
    let mut number_text = TextBuffer::default();
    let exponent_value = -i64::from(place_count);
    let _ = core::fmt::Write::write_fmt(
        &mut number_text,
        format_args!("{}e{exponent_value}", rounded_value as i64),
    );
    match parse_numeric_text(number_text.find_text().as_bytes()) {
        TextNumber::WholeText(number_value) => {
            let read_value = number_value.convert_to_float();
            // (-0.0 is written with no sign there, and gives 0.0.)
            if read_value.is_finite() {
                read_value
            } else {
                float_value
            }
        }
        _ => float_value,
    }
}

/// A shifted value's whole part, or the next one from 0 on
/// (`php_round_helper`): `shift_down` takes a shifted value back.
#[inline(always)]
fn round_to_mode(
    whole_part: f64,
    float_value: f64,
    shift_down: impl Fn(f64) -> f64,
    round_mode: i64,
) -> f64 {
    let size_value = float_value.abs();
    let next_part = whole_part + 1.0_f64.copysign(whole_part);
    let half_edge = || shift_down(whole_part + 0.5_f64.copysign(whole_part)).abs();
    let has_rest = || size_value > shift_down(whole_part).abs();
    let is_even = || find_remainder(whole_part, 2.0) == 0.0;
    let takes_next = match round_mode {
        HALF_UP_MODE => size_value >= half_edge(),
        HALF_DOWN_MODE => size_value > half_edge(),
        HALF_EVEN_MODE | HALF_ODD_MODE => {
            let half_edge = half_edge();
            size_value > half_edge
                || (size_value == half_edge && is_even() == (round_mode == HALF_ODD_MODE))
        }
        CEILING_MODE => float_value > 0.0 && has_rest(),
        FLOOR_MODE => float_value < 0.0 && has_rest(),
        AWAY_FROM_ZERO_MODE => has_rest(),
        TOWARD_ZERO_MODE => false,
        _ => unreachable!("a rounding mode"),
    };
    if takes_next { next_part } else { whole_part }
}

/// `10 ** exponent_size`, as PHP has it for `round`.
#[inline(always)]
fn find_ten_power(exponent_size: u32) -> f64 {
    const TEN_POWER_ITEMS: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    match TEN_POWER_ITEMS.get(exponent_size as usize) {
        Some(&ten_power) => ten_power,
        None => raise_power(10.0, f64::from(exponent_size)),
    }
}

/// The number a string's digits are in a base (`_php_math_basetozval`):
/// a float once it is past the whole numbers. Other characters are left
/// out, with a deprecation.
fn read_digits(digit_text: &[u8], base_number: u8, notice_list: &NoticeList) -> NumberValue {
    let is_space = |text_byte: &u8| matches!(text_byte, b' ' | b'\t'..=b'\r');
    let text_start = digit_text
        .iter()
        .position(|text_byte| !is_space(text_byte))
        .unwrap_or(digit_text.len());
    let text_end = digit_text
        .iter()
        .rposition(|text_byte| !is_space(text_byte))
        .map_or(text_start, |last_index| last_index + 1);
    let mut digit_text = &digit_text[text_start..text_end];
    if let [b'0', prefix_byte, after_prefix @ ..] = digit_text
        && matches!(
            (base_number, prefix_byte),
            (16, b'x' | b'X') | (8, b'o' | b'O') | (2, b'b' | b'B')
        )
    {
        digit_text = after_prefix;
    }
    let mut has_others = false;
    let mut whole_number = 0_i64;
    let mut float_number = None;
    for &text_byte in digit_text {
        let digit_value = DIGIT_VALUES[usize::from(text_byte)];
        if digit_value >= base_number {
            has_others = true;
            continue;
        }
        let next_float =
            |float_value: f64| float_value * f64::from(base_number) + f64::from(digit_value);
        if let Some(float_value) = float_number {
            float_number = Some(next_float(float_value));
            continue;
        }
        match whole_number
            .checked_mul(i64::from(base_number))
            .and_then(|shifted_number| shifted_number.checked_add(i64::from(digit_value)))
        {
            Some(next_number) => whole_number = next_number,
            None => float_number = Some(next_float(whole_number as f64)),
        }
    }
    if has_others {
        notice_list.add_notice(ValueNotice::DeprecatedUse(
            "Invalid characters passed for attempted conversion, these have been ignored",
        ));
    }
    match float_number {
        Some(float_value) => NumberValue::FloatNumber(float_value),
        None => NumberValue::IntegerNumber(whole_number),
    }
}

/// Two numbers that `min` and `max` compare as floats: one may be a whole
/// number, when a float holds it exactly.
fn find_float_pair(left_view: ValueView<'_>, right_view: ValueView<'_>) -> Option<(f64, f64)> {
    let hold_exactly = |integer_value: i64| {
        let float_value = integer_value as f64;
        (is_integer_range(float_value) && float_value as i64 == integer_value)
            .then_some(float_value)
    };
    match (left_view, right_view) {
        (ValueView::FloatNumber(left_float), ValueView::FloatNumber(right_float)) => {
            Some((left_float, right_float))
        }
        (ValueView::IntegerNumber(left_integer), ValueView::FloatNumber(right_float)) => {
            Some((hold_exactly(left_integer)?, right_float))
        }
        (ValueView::FloatNumber(left_float), ValueView::IntegerNumber(right_integer)) => {
            Some((left_float, hold_exactly(right_integer)?))
        }
        _ => None,
    }
}

/// `min(a, b)` or `max(a, b)` that the script names: which of the two
/// (`ZEND_FRAMELESS_FUNCTION(min, 2)`).
fn find_extreme_pair(
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
    is_greatest: bool,
) -> u32 {
    let takes_left = match find_float_pair(left_view, right_view) {
        Some((left_float, right_float)) if is_greatest => left_float >= right_float,
        Some((left_float, right_float)) => left_float < right_float,
        None => {
            let value_order = compare_loosely(left_view, right_view);
            if is_greatest {
                value_order >= 0
            } else {
                value_order < 0
            }
        }
    };
    u32::from(!takes_left)
}

/// `min($list)` or `max($list)`: the place of the element it gives; `None`
/// for an array with none (`zend_hash_minmax`).
fn find_extreme_place(array_view: ArrayView<'_>, is_greatest: bool) -> Option<usize> {
    let mut found_place = array_view.find_next_place(0)?;
    let mut next_index = found_place + 1;
    while let Some(place_index) = array_view.find_next_place(next_index) {
        let [found_view, element_view] = [found_place, place_index].map(|place_index| {
            array_view
                .find_place_value(place_index)
                .map_or(ValueView::NullValue, ItemValue::view_value)
        });
        let value_order = compare_loosely(found_view, element_view);
        if (is_greatest && value_order < 0) || (!is_greatest && value_order > 0) {
            found_place = place_index;
        }
        next_index = place_index + 1;
    }
    Some(found_place)
}

/// `min(...)` or `max(...)` of any number of values: the index of the one
/// it gives (`PHP_FUNCTION(min)`).
fn find_extreme_value<'value>(
    argument_count: u32,
    read_argument: &impl Fn(u32) -> ValueView<'value>,
    is_greatest: bool,
) -> u32 {
    let mut found_index = 0;
    // PHP compares numbers in a way of their own until a value is not one.
    let mut has_numbers = true;
    for argument_index in 1..argument_count {
        let (found_view, argument_view) =
            (read_argument(found_index), read_argument(argument_index));
        let float_pair = find_float_pair(found_view, argument_view);
        let is_whole_pair = matches!(
            (found_view, argument_view),
            (ValueView::IntegerNumber(_), ValueView::IntegerNumber(_))
        );
        has_numbers &= float_pair.is_some() || is_whole_pair;
        let takes_argument = match float_pair {
            Some((found_float, argument_float)) if has_numbers => {
                if is_greatest {
                    found_float < argument_float
                } else {
                    found_float > argument_float
                }
            }
            _ => {
                let value_order = compare_loosely(argument_view, found_view);
                if is_greatest {
                    value_order > 0
                } else {
                    value_order < 0
                }
            }
        };
        if takes_argument {
            found_index = argument_index;
        }
    }
    found_index
}

#[cfg(test)]
mod number_functions_tests {
    use super::*;

    #[test]
    fn write_and_read_digits() {
        let mut digit_number = 1_u64;
        for step_number in 0..20_000_u64 {
            digit_number = digit_number
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(step_number);
            let shown_number = digit_number >> (step_number % 64);
            for base_number in 2..=36_u8 {
                let mut expected_items = Vec::new();
                let mut left_number = shown_number;
                loop {
                    let digit_value = (left_number % u64::from(base_number)) as u32;
                    expected_items.push(char::from_digit(digit_value, 36).expect("a digit") as u8);
                    left_number /= u64::from(base_number);
                    if left_number == 0 {
                        break;
                    }
                }
                expected_items.reverse();
                let shown_value = NumberValue::IntegerNumber(shown_number as i64);
                let written_items = write_digits(shown_value, base_number, <[u8]>::to_vec);
                assert_eq!(written_items, expected_items);
                if let Some(read_number) = read_plain_digits(&written_items, base_number) {
                    assert_eq!(read_number, shown_number as i64);
                }
                // The long way reads the same, or a float past them.
                if let Ok(whole_number) = i64::try_from(shown_number) {
                    assert_eq!(
                        read_digits(&written_items, base_number, &NoticeList::default()),
                        NumberValue::IntegerNumber(whole_number)
                    );
                }
            }
        }
        assert_eq!(read_plain_digits(b"12", 2), None);
        assert_eq!(read_plain_digits(b"f!", 16), None);
        assert_eq!(read_plain_digits(b"", 16), Some(0));
        // Every byte in every place of texts of every length: a digit's
        // value, or nothing.
        for base_number in [2_u8, 16] {
            for text_length in 1..=15_usize {
                for place_index in 0..text_length {
                    for text_byte in 0..=u8::MAX {
                        let mut digit_text = [b'1'; 15];
                        digit_text[place_index] = text_byte;
                        let expected_number = core::str::from_utf8(&digit_text[..text_length])
                            .ok()
                            .filter(|_| text_byte.is_ascii_alphanumeric())
                            .and_then(|digits| {
                                i64::from_str_radix(digits, base_number.into()).ok()
                            });
                        assert_eq!(
                            read_plain_digits(&digit_text[..text_length], base_number),
                            expected_number,
                            "byte {text_byte} at {place_index} of {text_length}, base {base_number}"
                        );
                    }
                }
            }
        }
        assert_eq!(read_plain_digits(&[b'1'; 63], 2), Some(i64::MAX));
        assert_eq!(read_plain_digits(&[b'7'; 21], 8), Some(i64::MAX));
        assert_eq!(read_plain_digits(&[b'1'; 64], 2), None);
    }

    #[test]
    fn number_every_function() {
        for (item_index, number_function) in NUMBER_FUNCTION_ITEMS.iter().enumerate() {
            let function_number = FIRST_NUMBER_FUNCTION - item_index as i64;
            assert!(is_number_function(function_number, 1));
            assert_eq!(
                find_own_name(function_number),
                Some(number_function.function_name)
            );
            assert!(number_function.needed_count <= number_function.most_count);
            assert!(
                number_function.most_count == ANY_COUNT
                    || usize::from(number_function.most_count)
                        == number_function.parameter_names.len()
            );
        }
        // After them, the two of two values.
        let after_last = FIRST_NUMBER_FUNCTION - NUMBER_FUNCTION_ITEMS.len() as i64;
        assert_eq!(after_last, LEAST_PAIR_FUNCTION);
        assert_eq!(find_own_name(LEAST_PAIR_FUNCTION), Some("min"));
        assert_eq!(find_own_name(GREATEST_PAIR_FUNCTION), Some("max"));
        assert_eq!(FIRST_TYPE_FUNCTION, GREATEST_PAIR_FUNCTION - 1);
        assert!(!is_number_function(SET_TYPE_FUNCTION - 1, 2));
        assert!(!is_number_function(DIE_FUNCTION, 1));
        assert!(!is_number_function(RAND_FUNCTION, 2));
        assert!(is_number_function(RAND_FUNCTION, 0));
    }
}
