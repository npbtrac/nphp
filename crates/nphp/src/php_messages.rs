//! PHP's messages, the same in both modes: the levels of an error
//! (`E_WARNING`), the line PHP prints for one, the errors PHP throws
//! (`DivisionByZeroError`), and the text of a value in a stack trace.
//! Interpreter mode and every runtime piece of a compiled program
//! write them with these routines, so they are the same bytes.

use core::cell::Cell;
use core::fmt::Write;

use crate::value_rules::{
    ArgumentSpot, FloatBuffer, IntegerBuffer, LogTarget, ShortText, StepDirection, ValueView,
    format_float, format_integer, write_value_warning,
};

pub const E_ERROR: i64 = 1;
pub const E_WARNING: i64 = 2;
pub const E_PARSE: i64 = 4;
pub const E_NOTICE: i64 = 8;
pub const E_CORE_ERROR: i64 = 16;
pub const E_CORE_WARNING: i64 = 32;
pub const E_COMPILE_ERROR: i64 = 64;
pub const E_COMPILE_WARNING: i64 = 128;
/// The levels PHP never gives to a script's error handler, of those nphp
/// gives while the script goes on.
pub const UNHANDLED_LEVELS: i64 = E_CORE_WARNING | E_COMPILE_WARNING;
pub const E_USER_ERROR: i64 = 256;
pub const E_USER_WARNING: i64 = 512;
pub const E_USER_NOTICE: i64 = 1024;
pub const E_RECOVERABLE_ERROR: i64 = 4096;
pub const E_DEPRECATED: i64 = 8192;
pub const E_USER_DEPRECATED: i64 = 16384;
pub const E_ALL: i64 = 30719;

/// The levels that `@` leaves on: the errors that end a script.
pub const SILENCE_MASK: i64 =
    E_ERROR | E_CORE_ERROR | E_COMPILE_ERROR | E_USER_ERROR | E_RECOVERABLE_ERROR | E_PARSE;

/// The constants of the levels, by name, as a script reads them.
pub const LEVEL_CONSTANT_ITEMS: [(&str, i64); 15] = [
    ("E_ALL", E_ALL),
    ("E_COMPILE_ERROR", E_COMPILE_ERROR),
    ("E_COMPILE_WARNING", E_COMPILE_WARNING),
    ("E_CORE_ERROR", E_CORE_ERROR),
    ("E_CORE_WARNING", E_CORE_WARNING),
    ("E_DEPRECATED", E_DEPRECATED),
    ("E_ERROR", E_ERROR),
    ("E_NOTICE", E_NOTICE),
    ("E_PARSE", E_PARSE),
    ("E_RECOVERABLE_ERROR", E_RECOVERABLE_ERROR),
    ("E_USER_DEPRECATED", E_USER_DEPRECATED),
    ("E_USER_ERROR", E_USER_ERROR),
    ("E_USER_NOTICE", E_USER_NOTICE),
    ("E_USER_WARNING", E_USER_WARNING),
    ("E_WARNING", E_WARNING),
];

/// The value of one of the constants of the levels, by its name (which
/// is written in capitals).
pub fn find_level_constant(constant_name: &[u8]) -> Option<i64> {
    LEVEL_CONSTANT_ITEMS
        .iter()
        .find(|(level_name, _)| level_name.as_bytes() == constant_name)
        .map(|&(_, level_value)| level_value)
}

/// Not a level of PHP's: a message that is an `Error` PHP throws, which
/// stops the script where the messages that wait are given.
pub const THROWN_LEVEL: i64 = 0;

/// The word PHP puts before a message of this level.
pub fn find_level_label(error_level: i64) -> &'static str {
    match error_level {
        E_ERROR | E_CORE_ERROR | E_COMPILE_ERROR | E_USER_ERROR => "Fatal error",
        E_RECOVERABLE_ERROR => "Recoverable fatal error",
        E_WARNING | E_CORE_WARNING | E_COMPILE_WARNING | E_USER_WARNING => "Warning",
        E_PARSE => "Parse error",
        E_NOTICE | E_USER_NOTICE => "Notice",
        E_DEPRECATED | E_USER_DEPRECATED => "Deprecated",
        _ => "Unknown error",
    }
}

/// Where `display_errors` sends PHP's messages (epic 16, story 4):
/// nowhere, the output, or the error output (`stderr`).
pub const DISPLAY_OFF: u8 = 0;
pub const DISPLAY_OUTPUT: u8 = 1;
pub const DISPLAY_ERRORS: u8 = 2;

/// How PHP's messages are shown: where `display_errors` sends them, and
/// whether `log_errors` writes them to the log (the error output, as
/// `error_log` is not set).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowRule {
    pub display_mode: u8,
    pub is_logged: bool,
}

impl ShowRule {
    /// The rule a compiled program keeps in its memory: the mode xor
    /// [`DISPLAY_OUTPUT`] (bits 0 to 7), and whether it is logged (bit
    /// 8), so that the memory's zeros say PHP's on the command line
    /// (shown on the output, not logged). Read by the runtime.
    #[allow(dead_code)]
    pub fn read_field_value(field_value: u64) -> ShowRule {
        ShowRule {
            display_mode: (field_value as u8) ^ DISPLAY_OUTPUT,
            is_logged: field_value & 0x100 != 0,
        }
    }

    pub fn create_field_value(self) -> u64 {
        u64::from(self.display_mode ^ DISPLAY_OUTPUT) | (u64::from(self.is_logged) << 8)
    }

    /// The ways a message is written, in PHP's order: to the log first,
    /// then shown.
    pub fn find_report_heads(self) -> impl Iterator<Item = ReportHead> {
        let displayed_head = match self.display_mode {
            DISPLAY_OFF => None,
            DISPLAY_ERRORS => Some(ReportHead::ErrorStream),
            _ => Some(ReportHead::Output),
        };
        self.is_logged
            .then_some(ReportHead::Logged)
            .into_iter()
            .chain(displayed_head)
    }
}

/// How a message starts, by where it goes: on the output after an empty
/// line (`\nWarning: `), on the error output (`Warning: `), or in the
/// log (`PHP Warning:  `).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportHead {
    Output,
    ErrorStream,
    Logged,
}

impl ReportHead {
    pub fn write_head(self, level_label: &str, head_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            ReportHead::Output => write!(head_writer, "\n{level_label}: "),
            ReportHead::ErrorStream => write!(head_writer, "{level_label}: "),
            ReportHead::Logged => write!(head_writer, "PHP {level_label}:  "),
        }
    }

    /// Whether it goes to the error output, not the script's output.
    pub fn is_error_stream(self) -> bool {
        self != ReportHead::Output
    }
}

/// The errors PHP throws that nphp has: what a script that doesn't catch
/// one prints after `Uncaught`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ThrownClass {
    Error = 0,
    TypeError = 1,
    ValueError = 2,
    ArgumentCountError = 3,
    DivisionByZeroError = 4,
    /// `<<` or `>>` by a negative number (epic 17, story 2).
    ArithmeticError = 5,
    /// No arm of a `match` takes its value (epic 17, story 7).
    UnhandledMatchError = 6,
}

impl ThrownClass {
    pub fn find_class_name(self) -> &'static str {
        match self {
            ThrownClass::Error => "Error",
            ThrownClass::TypeError => "TypeError",
            ThrownClass::ValueError => "ValueError",
            ThrownClass::ArgumentCountError => "ArgumentCountError",
            ThrownClass::DivisionByZeroError => "DivisionByZeroError",
            ThrownClass::ArithmeticError => "ArithmeticError",
            ThrownClass::UnhandledMatchError => "UnhandledMatchError",
        }
    }

    /// The class of a number, as the runtime passes it.
    #[allow(dead_code)]
    pub fn find_class_of(class_number: u8) -> ThrownClass {
        match class_number {
            1 => ThrownClass::TypeError,
            2 => ThrownClass::ValueError,
            3 => ThrownClass::ArgumentCountError,
            4 => ThrownClass::DivisionByZeroError,
            5 => ThrownClass::ArithmeticError,
            6 => ThrownClass::UnhandledMatchError,
            _ => ThrownClass::Error,
        }
    }
}

/// A warning, a notice or a deprecation an operation on values gives
/// while it goes on (the result is worked out as PHP works it out).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueNotice {
    /// A string that only starts with a number, in arithmetic.
    NonNumericValue,
    /// NAN made a string.
    NotNumberText,
    /// `settype` of `NAN` to an array.
    NotNumberArray,
    /// `settype` of `NAN` to `null`.
    NotNumberNull,
    /// NAN used as a condition.
    NotNumberCondition,
    /// A float with a fraction made a whole number.
    LossyFloat(f64),
    /// A numeric string with a fraction made a whole number.
    LossyFloatText(ShortText),
    /// `null` given to a function's parameter that doesn't take it: the
    /// parameter's type.
    NullArgument(ArgumentSpot, &'static str),
    /// A float out of the range of whole numbers (or NAN, INF) made one.
    UnrepresentableFloat(f64),
    /// `++` or `--` on `null` (`--`) or a boolean: the type's name.
    StepNoEffect(StepDirection, &'static str),
    /// `++` on a string that is not a number.
    TextIncrement,
    /// `--` on a string that is not a number.
    TextDecrement,
    /// `--` on the empty string.
    EmptyDecrement,
    /// `0 ** <a number below 0>` (epic 17, story 2).
    ZeroNegativePower,
    /// `$text[9]` past either end of the string.
    UninitializedOffset(i64),
    /// `$text[-9] = 'a'` before the start of the string.
    IllegalOffset(i64),
    /// `$text[1.5]`, `$text[true]`, `$text[null]`.
    OffsetCast,
    /// `$text[0] = 'ab'`.
    FirstByteOnly,
    /// An array made a string.
    ArrayText,
    /// A closure made a string, which stops the script: PHP throws.
    ClosureText,
    /// A closure used as an array, which stops it too.
    ClosureContainer,
    /// A closure made a number: the type's name.
    ClosureNumber(&'static str),

    /// `$list[null]`.
    NullArrayKey,
    /// `unset($name[0])` where `$name` is `false`.
    FalseMadeArray,
    /// `$number[0]`: the value as PHP names it.
    NonTextOffset(&'static str),
    /// A use of a number function that PHP will not have for ever (epic
    /// 20, story 6): PHP's whole message.
    DeprecatedUse(&'static str),
    /// `[$first] = <value>` of what is no array: its type.
    NoArraySource(&'static str),
    /// One of a function on arrays alone.
    #[cfg(not(nphp_lacks_arrays))]
    ArrayCall(ArrayNotice),
    /// One of a function that formats a value.
    #[cfg(not(nphp_lacks_texts))]
    TextCall(TextNotice),
    /// `count($list, COUNT_RECURSIVE)` came to an array it is in: the
    /// function's name.
    FoundRecursion(&'static str),
}

/// What PHP's functions that format a value warn of (`text_functions.rs`),
/// but for what others do too: [`ArrayNotice`]'s way.
#[cfg(not(nphp_lacks_texts))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextNotice {
    /// More digits after the point than PHP works out: the function, and
    /// how many were asked for.
    LongPrecision(&'static str, i64),
    /// `var_export` of an array inside itself.
    CircularValue,
    /// A warning of a function: its name, and what PHP says.
    CallWarning(&'static str, &'static str),
}

/// What PHP's functions on arrays warn of, but for what others do too. The
/// pieces of a compiled program that have none of these functions are built
/// without it.
#[cfg(not(nphp_lacks_arrays))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrayNotice {
    /// A value `array_count_values` leaves out.
    UncountedValue,
    /// A value `array_flip` leaves out.
    UnflippedValue,
    /// A copy of an array given to a function that takes a variable by
    /// reference, by `call_user_func`.
    GivenCopy(ArgumentSpot),
    /// A value `array_sum` or, when so, `array_product` takes as no
    /// number: its type.
    RefusedTotal(bool, &'static str),
    /// An argument of `range` taken in another way than given: what it
    /// must be, and how it is taken.
    RangeText(ArgumentSpot, &'static str),
}

#[cfg(not(nphp_lacks_arrays))]
impl ArrayNotice {
    fn write_text(self, message_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            ArrayNotice::UncountedValue => message_writer.write_str(
                "array_count_values(): Can only count string and integer values, entry skipped",
            ),
            ArrayNotice::UnflippedValue => message_writer
                .write_str("array_flip(): Can only flip string and integer values, entry skipped"),
            ArrayNotice::GivenCopy(argument_spot) => {
                write_value_warning(argument_spot, message_writer)
            }
            ArrayNotice::RefusedTotal(is_product, type_name) => {
                message_writer.write_str(if is_product {
                    "array_product(): Multiplication"
                } else {
                    "array_sum(): Addition"
                })?;
                write!(message_writer, " is not supported on type {type_name}")
            }
            ArrayNotice::RangeText(argument_spot, rule_text) => {
                argument_spot.write_start(message_writer)?;
                write!(message_writer, " must {rule_text}")
            }
        }
    }
}

impl ValueNotice {
    pub fn find_level(self) -> i64 {
        match self {
            ValueNotice::LossyFloat(_)
            | ValueNotice::LossyFloatText(_)
            | ValueNotice::NullArgument(..)
            | ValueNotice::TextIncrement
            | ValueNotice::TextDecrement
            | ValueNotice::EmptyDecrement
            | ValueNotice::FalseMadeArray
            | ValueNotice::DeprecatedUse(_)
            | ValueNotice::NullArrayKey
            | ValueNotice::ZeroNegativePower => E_DEPRECATED,
            ValueNotice::ClosureText | ValueNotice::ClosureContainer => THROWN_LEVEL,
            #[cfg(not(nphp_lacks_texts))]
            ValueNotice::TextCall(TextNotice::LongPrecision(..)) => E_NOTICE,
            _ => E_WARNING,
        }
    }

    /// The message, as PHP gives it.
    #[inline(always)]
    pub fn write_message(self, message_writer: &mut impl Write) -> core::fmt::Result {
        #[cfg(nphp_shares_writers)]
        let message_writer: &mut dyn Write = message_writer;
        self.write_text(message_writer)
    }

    /// [`Self::write_message`]: the piece for `eval`, which writes to a
    /// string too, has one copy for all it is written to.
    fn write_text(self, mut message_writer: &mut (impl Write + ?Sized)) -> core::fmt::Result {
        let message_writer = &mut message_writer;
        match self {
            ValueNotice::NonNumericValue => {
                message_writer.write_str("A non-numeric value encountered")
            }
            ValueNotice::NotNumberText => {
                message_writer.write_str("unexpected NAN value was coerced to string")
            }
            ValueNotice::NotNumberArray => {
                message_writer.write_str("unexpected NAN value was coerced to array")
            }
            ValueNotice::NotNumberNull => {
                message_writer.write_str("unexpected NAN value was coerced to null")
            }
            ValueNotice::NotNumberCondition => {
                message_writer.write_str("unexpected NAN value was coerced to bool")
            }
            ValueNotice::LossyFloat(float_value) => {
                message_writer.write_str("Implicit conversion from float ")?;
                write_exact_float(float_value, message_writer)?;
                message_writer.write_str(" to int loses precision")
            }
            ValueNotice::LossyFloatText(short_text) => {
                message_writer.write_str("Implicit conversion from float-string \"")?;
                write_lossy_path(short_text.find_bytes(), message_writer)?;
                message_writer.write_str("\" to int loses precision")
            }
            ValueNotice::NullArgument(argument_spot, type_name) => write!(
                message_writer,
                "{}(): Passing null to parameter #{} (${}) of type {type_name} is deprecated",
                argument_spot.function_name,
                argument_spot.argument_number,
                argument_spot.parameter_name
            ),
            ValueNotice::UnrepresentableFloat(float_value) => {
                message_writer.write_str("The float ")?;
                write_exact_float(float_value, message_writer)?;
                message_writer.write_str(" is not representable as an int, cast occurred")
            }
            ValueNotice::StepNoEffect(step_direction, type_name) => {
                let step_word = match step_direction {
                    StepDirection::StepUp => "Increment",
                    StepDirection::StepDown => "Decrement",
                };
                write!(
                    message_writer,
                    "{step_word} on type {type_name} has no effect, this will change in the next major version of PHP"
                )
            }
            ValueNotice::TextIncrement => message_writer.write_str(
                "Increment on non-numeric string is deprecated, use str_increment() instead",
            ),
            ValueNotice::TextDecrement => message_writer
                .write_str("Decrement on non-numeric string has no effect and is deprecated"),
            ValueNotice::FoundRecursion(function_name) => {
                write!(message_writer, "{function_name}(): Recursion detected")
            }
            ValueNotice::DeprecatedUse(message_text) => message_writer.write_str(message_text),
            ValueNotice::ZeroNegativePower => {
                message_writer.write_str("Power of base 0 and negative exponent is deprecated")
            }
            ValueNotice::UninitializedOffset(offset_value) => {
                write!(message_writer, "Uninitialized string offset {offset_value}")
            }
            ValueNotice::IllegalOffset(offset_value) => {
                write!(message_writer, "Illegal string offset {offset_value}")
            }
            ValueNotice::OffsetCast => message_writer.write_str("String offset cast occurred"),
            ValueNotice::FirstByteOnly => message_writer
                .write_str("Only the first byte will be assigned to the string offset"),
            ValueNotice::ArrayText => message_writer.write_str("Array to string conversion"),
            ValueNotice::ClosureText => {
                message_writer.write_str("Object of class Closure could not be converted to string")
            }
            ValueNotice::ClosureContainer => {
                message_writer.write_str("Cannot use object of type Closure as array")
            }
            ValueNotice::ClosureNumber(type_name) => write!(
                message_writer,
                "Object of class Closure could not be converted to {type_name}"
            ),
            ValueNotice::NullArrayKey => message_writer.write_str(
                "Using null as an array offset is deprecated, use an empty string instead",
            ),
            ValueNotice::FalseMadeArray => {
                message_writer.write_str("Automatic conversion of false to array is deprecated")
            }
            ValueNotice::NonTextOffset(value_name) => {
                write!(
                    message_writer,
                    "Trying to access array offset on {value_name}"
                )
            }
            ValueNotice::NoArraySource(type_name) => {
                write!(message_writer, "Cannot use {type_name} as array")
            }
            #[cfg(not(nphp_lacks_arrays))]
            ValueNotice::ArrayCall(array_notice) => array_notice.write_text(message_writer),
            #[cfg(not(nphp_lacks_texts))]
            ValueNotice::TextCall(TextNotice::LongPrecision(function_name, given_precision)) => {
                write!(
                    message_writer,
                    "{function_name}(): Requested precision of {given_precision} digits was truncated to PHP maximum of 53 digits"
                )
            }
            #[cfg(not(nphp_lacks_texts))]
            ValueNotice::TextCall(TextNotice::CircularValue) => {
                message_writer.write_str("var_export does not handle circular references")
            }
            #[cfg(not(nphp_lacks_texts))]
            ValueNotice::TextCall(TextNotice::CallWarning(function_name, rule_text)) => {
                write!(message_writer, "{function_name}(): {rule_text}")
            }
            ValueNotice::EmptyDecrement => {
                message_writer.write_str("Decrement on empty string is deprecated as non-numeric")
            }
        }
    }
}

/// How many notices one operation can give: two operands, each a NAN
/// that warns twice.
pub const MAX_NOTICES: usize = 4;

/// The notices an operation gave, which the code that runs it prints
/// with its place before it goes on. Shared (`&`) while the operation
/// reads its values.
#[derive(Default)]
pub struct NoticeList {
    notice_items: Cell<[Option<ValueNotice>; MAX_NOTICES]>,
    notice_count: Cell<u8>,
}

impl NoticeList {
    #[inline(always)]
    pub fn has_notices(&self) -> bool {
        self.notice_count.get() != 0
    }

    #[cold]
    pub fn add_notice(&self, value_notice: ValueNotice) {
        let notice_count = self.notice_count.get() as usize;
        if notice_count < MAX_NOTICES {
            let mut notice_items = self.notice_items.get();
            notice_items[notice_count] = Some(value_notice);
            self.notice_items.set(notice_items);
            self.notice_count.set(notice_count as u8 + 1);
        }
    }

    /// The notices, in the order they came, and an empty list.
    pub fn take_notices(&self) -> impl Iterator<Item = ValueNotice> {
        let notice_items = self.notice_items.replace([None; MAX_NOTICES]);
        self.notice_count.set(0);
        notice_items.into_iter().flatten()
    }
}

/// Whether `digit_items`, of which `decimal_count` come after the point,
/// are half a unit of their last digit above `float_value`, with an odd
/// last digit. The digits just below are as near then, and PHP writes
/// those, which end in an even one.
fn is_upper_half(float_value: f64, digit_items: &[u8], decimal_count: i32) -> bool {
    let digit_number = digit_items.iter().fold(0u64, |whole_number, digit_byte| {
        whole_number
            .wrapping_mul(10)
            .wrapping_add(u64::from(digit_byte - b'0'))
    });
    if digit_number.is_multiple_of(2) || !(0..=27).contains(&decimal_count) {
        return false;
    }
    // The value is `(2 * digits - 1) / (2 * 10^decimals)` then, which is a
    // float only when the powers of 5 cancel out.
    let (half_count, five_power) = (digit_number * 2 - 1, 5u64.pow(decimal_count as u32));
    let binary_count = half_count / five_power;
    half_count.is_multiple_of(five_power)
        && binary_count < 1 << f64::MANTISSA_DIGITS
        && binary_count as f64 / (1u64 << (decimal_count + 1)) as f64 == float_value
}

/// Writes a float with up to three digits after its point and 15 in all,
/// most of those in scripts; whether it is one. No other number of so few
/// digits gives the same float, so these are the fewest.
#[inline(always)]
fn write_short_float(float_value: f64, float_buffer: &mut TextBuffer) -> bool {
    let size_value = float_value.abs();
    for (decimal_count, ten_power) in [(0, 1.0), (1, 10.0), (2, 100.0), (3, 1000.0)] {
        let shifted_value = size_value * ten_power;
        if shifted_value >= 1e15 {
            return false;
        }
        // `4.35 * 100` is a little below 435.
        let whole_number = (shifted_value + 0.5) as u64;
        if whole_number as f64 / ten_power != size_value {
            continue;
        }
        let ten_number = ten_power as u64;
        let sign_text = if float_value < 0.0 { "-" } else { "" };
        let mut integer_buffer = IntegerBuffer::default();
        let whole_bytes = format_integer((whole_number / ten_number) as i64, &mut integer_buffer);
        let _ = float_buffer.write_str(sign_text);
        let _ = float_buffer.write_str(core::str::from_utf8(whole_bytes).unwrap_or("0"));
        if decimal_count > 0 {
            // The digit before them is a 1 that isn't written.
            let mut integer_buffer = IntegerBuffer::default();
            let fraction_number = ten_number + whole_number % ten_number;
            let fraction_bytes = format_integer(fraction_number as i64, &mut integer_buffer);
            let _ = float_buffer.write_char('.');
            let _ =
                float_buffer.write_str(core::str::from_utf8(&fraction_bytes[1..]).unwrap_or("0"));
        }
        return true;
    }
    false
}

/// A float as PHP writes it where it must be exact (`var_dump`, the
/// message of a conversion): the fewest digits that give it back, with
/// `E` when the exponent is below -4 or above 17 (`%.*H` with
/// `serialize_precision` -1).
pub fn write_exact_float(float_value: f64, message_writer: &mut impl Write) -> core::fmt::Result {
    if float_value.is_nan() {
        return message_writer.write_str("NAN");
    }
    if float_value.is_infinite() {
        return message_writer.write_str(if float_value < 0.0 { "-INF" } else { "INF" });
    }
    if float_value == 0.0 {
        return message_writer.write_str(if float_value.is_sign_negative() {
            "-0"
        } else {
            "0"
        });
    }
    let mut short_buffer = TextBuffer::default();
    if cfg!(not(nphp_shares_writers)) && write_short_float(float_value, &mut short_buffer) {
        return message_writer.write_str(short_buffer.find_text());
    }
    // Rust's `{:e}` gives the shortest digits that give the float back:
    // `d.ddde<exponent>`.
    let mut digit_buffer = TextBuffer::default();
    let _ = write!(digit_buffer, "{:e}", float_value.abs());
    let written_text = digit_buffer.find_text();
    let (mantissa_text, exponent_text) =
        written_text.split_once('e').unwrap_or((written_text, "0"));
    let exponent_value: i32 = exponent_text.parse().unwrap_or(0);
    let mut digit_items = [0u8; 24];
    let mut digit_count = 0;
    for mantissa_byte in mantissa_text.bytes().filter(u8::is_ascii_digit) {
        if digit_count < digit_items.len() {
            digit_items[digit_count] = mantissa_byte;
            digit_count += 1;
        }
    }
    if is_upper_half(
        float_value.abs(),
        &digit_items[..digit_count],
        digit_count as i32 - 1 - exponent_value,
    ) {
        // An odd last digit: the even one is just below it.
        digit_items[digit_count - 1] -= 1;
    }
    let digit_text = core::str::from_utf8(&digit_items[..digit_count]).unwrap_or("0");
    if float_value < 0.0 {
        message_writer.write_char('-')?;
    }
    // The place of the point after the first digit, as PHP's `decpt`.
    let point_place = exponent_value + 1;
    if !(-3..=17).contains(&point_place) {
        // A float that is not 0, NAN or INF has at least one digit: no
        // panic.
        message_writer.write_str(&digit_text[..1])?;
        message_writer.write_char('.')?;
        if digit_count > 1 {
            message_writer.write_str(&digit_text[1..])?;
        } else {
            message_writer.write_char('0')?;
        }
        let exponent_sign = if exponent_value < 0 { '-' } else { '+' };
        return write!(
            message_writer,
            "E{exponent_sign}{}",
            exponent_value.unsigned_abs()
        );
    }
    if point_place <= 0 {
        message_writer.write_str("0.")?;
        for _ in 0..-point_place {
            message_writer.write_char('0')?;
        }
        return message_writer.write_str(digit_text);
    }
    let point_place = point_place as usize;
    if digit_count <= point_place {
        message_writer.write_str(digit_text)?;
        for _ in digit_count..point_place {
            message_writer.write_char('0')?;
        }
        Ok(())
    } else {
        message_writer.write_str(&digit_text[..point_place])?;
        message_writer.write_char('.')?;
        message_writer.write_str(&digit_text[point_place..])
    }
}

/// Room for a short text written with `write!`, with no memory taken.
pub struct TextBuffer {
    buffer_bytes: [u8; 64],
    written_length: usize,
}

impl Default for TextBuffer {
    fn default() -> TextBuffer {
        TextBuffer {
            buffer_bytes: [0; 64],
            written_length: 0,
        }
    }
}

impl TextBuffer {
    pub fn find_text(&self) -> &str {
        core::str::from_utf8(&self.buffer_bytes[..self.written_length]).unwrap_or("")
    }
}

impl Write for TextBuffer {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        let end_length = self.written_length + written_text.len();
        if end_length > self.buffer_bytes.len() {
            return Err(core::fmt::Error);
        }
        self.buffer_bytes[self.written_length..end_length].copy_from_slice(written_text.as_bytes());
        self.written_length = end_length;
        Ok(())
    }
}

/// How many bytes of a string a stack trace shows (PHP's
/// `zend.exception_string_param_max_len`).
pub const TRACE_TEXT_LENGTH: usize = 15;

/// A value as a stack trace shows it among a call's arguments: a string
/// in quotes, its first 15 bytes with the ones that are not printable
/// escaped, and `...` when there are more; `NULL`, `true`, `false`; a
/// float with `precision` 14 and `.0` when it has no point. (One copy of it
/// for all it is written to: every program has it.)
pub fn write_trace_value(
    value_view: ValueView<'_>,
    trace_writer: &mut dyn Write,
) -> core::fmt::Result {
    match value_view {
        ValueView::NullValue => trace_writer.write_str("NULL"),
        ValueView::ArrayItems(_) => trace_writer.write_str("Array"),
        ValueView::ClosureItem(_) => trace_writer.write_str("Object(Closure)"),
        ValueView::BooleanValue(true) => trace_writer.write_str("true"),
        ValueView::BooleanValue(false) => trace_writer.write_str("false"),
        ValueView::IntegerNumber(integer_value) => write!(trace_writer, "{integer_value}"),
        ValueView::FloatNumber(float_value) => {
            let mut float_buffer = FloatBuffer::default();
            let float_text = match format_float(float_value, &mut float_buffer) {
                Ok(float_bytes) => core::str::from_utf8(float_bytes).unwrap_or("0"),
                Err(_) => "NAN",
            };
            trace_writer.write_str(float_text)?;
            if float_value.is_finite() && !float_text.contains(['.', 'E', 'e']) {
                trace_writer.write_str(".0")?;
            }
            Ok(())
        }
        ValueView::TextBytes(text_bytes) => {
            trace_writer.write_char('\'')?;
            for &text_byte in text_bytes.iter().take(TRACE_TEXT_LENGTH) {
                match text_byte {
                    b'\n' => trace_writer.write_str("\\n")?,
                    b'\r' => trace_writer.write_str("\\r")?,
                    b'\t' => trace_writer.write_str("\\t")?,
                    0x0C => trace_writer.write_str("\\f")?,
                    0x0B => trace_writer.write_str("\\v")?,
                    b'\\' => trace_writer.write_str("\\\\")?,
                    0x1B => trace_writer.write_str("\\e")?,
                    0x20..=0x7E => trace_writer.write_char(text_byte as char)?,
                    _ => write!(trace_writer, "\\x{text_byte:02X}")?,
                }
            }
            if text_bytes.len() > TRACE_TEXT_LENGTH {
                trace_writer.write_str("...")?;
            }
            trace_writer.write_char('\'')
        }
    }
}

/// The line PHP prints for a warning, a notice or a deprecation shown
/// (`display_errors`): `\nWarning: <message> in <file> on line <n>\n`,
/// or as `report_head` starts it.
pub fn write_message_line(
    error_level: i64,
    message_bytes: &[u8],
    (file_path, line_number): (&[u8], u32),
    report_head: ReportHead,
    line_writer: &mut impl Write,
) -> core::fmt::Result {
    report_head.write_head(find_level_label(error_level), line_writer)?;
    write_lossy_path(message_bytes, line_writer)?;
    line_writer.write_str(" in ")?;
    write_lossy_path(file_path, line_writer)?;
    writeln!(line_writer, " on line {line_number}")
}

/// A frame of a stack trace: the place of the call (none for a call
/// PHP makes itself), and the call (`f(1, 'a')`).
pub type FrameItem<'frame> = (Option<(&'frame [u8], u32)>, &'frame [u8]);

/// What PHP prints for an error that ends the script: one it throws
/// that nothing catches (`thrown_class`), or a fatal error, with its
/// stack trace, innermost call first, started as `report_head` says.
pub fn write_fatal_report<'frame>(
    thrown_class: Option<ThrownClass>,
    message_bytes: &[u8],
    (file_path, line_number): (&[u8], u32),
    frame_items: impl Iterator<Item = FrameItem<'frame>>,
    report_head: ReportHead,
    report_writer: &mut impl Write,
) -> core::fmt::Result {
    report_head.write_head("Fatal error", report_writer)?;
    if let Some(thrown_class) = thrown_class {
        write!(
            report_writer,
            "Uncaught {}: ",
            thrown_class.find_class_name()
        )?;
    }
    write_lossy_path(message_bytes, report_writer)?;
    report_writer.write_str(" in ")?;
    write_lossy_path(file_path, report_writer)?;
    if thrown_class.is_some() {
        writeln!(report_writer, ":{line_number}")?;
    } else {
        writeln!(report_writer, " on line {line_number}")?;
    }
    report_writer.write_str("Stack trace:\n")?;
    let mut frame_count: usize = 0;
    // With no memory left, PHP shows only the call that ran.
    let frame_limit =
        if thrown_class.is_none() && crate::value_rules::check_exhausted_message(message_bytes) {
            1
        } else {
            usize::MAX
        };
    for (call_place, call_text) in frame_items.take(frame_limit) {
        write!(report_writer, "#{frame_count} ")?;
        match call_place {
            Some((call_file, call_line)) => {
                write_lossy_path(call_file, report_writer)?;
                write!(report_writer, "({call_line}): ")?;
            }
            None => report_writer.write_str("[internal function]: ")?,
        }
        write_lossy_path(shorten_first_frame(frame_count, call_text), report_writer)?;
        report_writer.write_char('\n')?;
        frame_count += 1;
    }
    writeln!(report_writer, "#{frame_count} {{main}}")?;
    if thrown_class.is_some() {
        report_writer.write_str("  thrown in ")?;
        write_lossy_path(file_path, report_writer)?;
        writeln!(report_writer, " on line {line_number}")?;
    }
    Ok(())
}

/// The call of a frame as a stack trace shows it at its place: PHP leaves
/// the path out of an include that is the innermost frame, when the
/// file's own code stops the script.
pub fn shorten_first_frame(frame_index: usize, call_text: &[u8]) -> &[u8] {
    if frame_index != 0 {
        return call_text;
    }
    let short_texts: [&[u8]; 4] = [
        b"include()",
        b"include_once()",
        b"require()",
        b"require_once()",
    ];
    // No function has such a name.
    short_texts
        .into_iter()
        .find(|short_text| call_text.starts_with(&short_text[..short_text.len() - 1]))
        .unwrap_or(call_text)
}

/// A call as a stack trace shows it: `name(value, value)`.
pub fn write_call_frame<'value>(
    function_name: &[u8],
    argument_views: impl Iterator<Item = ValueView<'value>>,
    trace_writer: &mut impl Write,
) -> core::fmt::Result {
    write_named_frame(
        function_name,
        argument_views,
        usize::MAX,
        |_| b"",
        trace_writer,
    )
}

/// The same, of a call whose values from `first_named` on have names,
/// which `find_name` gives, counted from 0.
pub fn write_named_frame<'value, 'name>(
    function_name: &[u8],
    argument_views: impl Iterator<Item = ValueView<'value>>,
    first_named: usize,
    find_name: impl Fn(usize) -> &'name [u8],
    trace_writer: &mut impl Write,
) -> core::fmt::Result {
    write_lossy_path(function_name, trace_writer)?;
    trace_writer.write_char('(')?;
    for (argument_index, argument_view) in argument_views.enumerate() {
        if argument_index > 0 {
            trace_writer.write_str(", ")?;
        }
        if let Some(name_index) = argument_index.checked_sub(first_named) {
            write_lossy_path(find_name(name_index), trace_writer)?;
            trace_writer.write_str(": ")?;
        }
        write_trace_value(argument_view, trace_writer)?;
    }
    trace_writer.write_char(')')
}

/// Writes PHP's message for a `match` none of whose arms takes
/// `subject_view`.
pub fn write_unmatched_message(
    subject_view: ValueView<'_>,
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    if let ValueView::ArrayItems(_) = subject_view {
        return message_writer.write_str("Unhandled match case of type array");
    }
    message_writer.write_str("Unhandled match case ")?;
    write_trace_value(subject_view, message_writer)
}

/// Writes a file's path, which may not be UTF-8, as its bytes.
pub fn write_lossy_path(path_bytes: &[u8], path_writer: &mut impl Write) -> core::fmt::Result {
    for text_piece in path_bytes.utf8_chunks() {
        path_writer.write_str(text_piece.valid())?;
        for &invalid_byte in text_piece.invalid() {
            path_writer.write_char(char::from(invalid_byte))?;
        }
    }
    Ok(())
}

/// Why `error_log` wrote nothing, with Linux's error number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFailure {
    /// The file can't be opened: PHP's warning.
    OpenFailed(i32),
    /// Writing failed (a full disk) with this many bytes left: PHP's
    /// notice.
    WriteFailed(usize, i32),
}

impl LogFailure {
    /// PHP's level for it.
    pub fn find_level(self) -> i64 {
        match self {
            LogFailure::OpenFailed(_) => E_WARNING,
            LogFailure::WriteFailed(..) => E_NOTICE,
        }
    }

    /// PHP's message for it; `write_path` writes the file's path.
    pub fn write_message<W: Write>(
        self,
        log_target: LogTarget<'_>,
        message_writer: &mut W,
        write_path: impl FnOnce(&mut W, &[u8]) -> core::fmt::Result,
    ) -> core::fmt::Result {
        match self {
            LogFailure::OpenFailed(error_number) => {
                message_writer.write_str("error_log(")?;
                if let LogTarget::LogFile(path_bytes) = log_target {
                    write_path(message_writer, path_bytes)?;
                }
                write!(
                    message_writer,
                    "): Failed to open stream: {}",
                    find_error_text(error_number)
                )
            }
            LogFailure::WriteFailed(left_count, error_number) => write!(
                message_writer,
                "error_log(): Write of {left_count} bytes failed with errno={error_number} {}",
                find_error_text(error_number)
            ),
        }
    }
}

/// Writes `error_log`'s message where its type says: on the error
/// stream, with a newline, or at the end of a file.
pub fn write_log_message(
    log_target: LogTarget<'_>,
    message_bytes: &[u8],
) -> Result<(), LogFailure> {
    match log_target {
        LogTarget::ErrorStream => {
            write_error_stream(message_bytes);
            write_error_stream(b"\n");
            Ok(())
        }
        LogTarget::LogFile(path_bytes) => append_file_bytes(path_bytes, message_bytes),
    }
}

/// The message PHP gives for a file it can't open, by Linux's error
/// number (C's `strerror`).
pub fn find_error_text(error_number: i32) -> &'static str {
    match error_number {
        1 => "Operation not permitted",
        2 => "No such file or directory",
        5 => "Input/output error",
        13 => "Permission denied",
        17 => "File exists",
        20 => "Not a directory",
        21 => "Is a directory",
        22 => "Invalid argument",
        24 => "Too many open files",
        27 => "File too large",
        28 => "No space left on device",
        30 => "Read-only file system",
        36 => "File name too long",
        40 => "Too many levels of symbolic links",
        122 => "Disk quota exceeded",
        _ => "Unknown error",
    }
}

/// Writes bytes on the error stream; a failure is not reported, as
/// PHP's.
#[cfg(not(nphp_runtime))]
pub fn write_error_stream(written_bytes: &[u8]) {
    use std::io::Write as _;
    let _ = std::io::stderr().write_all(written_bytes);
}

#[cfg(nphp_runtime)]
pub fn write_error_stream(mut written_bytes: &[u8]) {
    while !written_bytes.is_empty() {
        // Safety: `write` only reads the bytes of the slice.
        let written_count = unsafe {
            call_system(
                1,
                2,
                written_bytes.as_ptr() as i64,
                written_bytes.len() as i64,
            )
        };
        if written_count == -4 {
            continue;
        }
        if written_count <= 0 {
            return;
        }
        // `write` never gives more than it was asked to write: no panic.
        written_bytes = &written_bytes[written_count as usize..];
    }
}

#[cfg(not(nphp_runtime))]
fn append_file_bytes(path_bytes: &[u8], mut written_bytes: &[u8]) -> Result<(), LogFailure> {
    use std::io::Write as _;
    use std::os::unix::ffi::OsStrExt as _;
    let mut log_file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(std::ffi::OsStr::from_bytes(path_bytes))
        .map_err(|io_error| LogFailure::OpenFailed(io_error.raw_os_error().unwrap_or(5)))?;
    while !written_bytes.is_empty() {
        match log_file.write(written_bytes) {
            Ok(0) => break,
            Ok(written_count) => written_bytes = &written_bytes[written_count..],
            Err(io_error) if io_error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(io_error) => {
                return Err(LogFailure::WriteFailed(
                    written_bytes.len(),
                    io_error.raw_os_error().unwrap_or(5),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(nphp_runtime)]
fn append_file_bytes(path_bytes: &[u8], mut written_bytes: &[u8]) -> Result<(), LogFailure> {
    const PATH_SIZE: usize = 4096;
    let mut path_buffer = [0u8; PATH_SIZE];
    if path_bytes.len() >= PATH_SIZE {
        return Err(LogFailure::OpenFailed(36));
    }
    if path_bytes.contains(&0) {
        return Err(LogFailure::OpenFailed(2));
    }
    path_buffer[..path_bytes.len()].copy_from_slice(path_bytes);
    // open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644)
    // Safety: the path is copied to a buffer ending in a 0 byte (it is
    // shorter than the buffer, and holds none of its own).
    let file_number = unsafe {
        call_system(
            2,
            path_buffer.as_ptr() as i64,
            0x1 | 0x40 | 0x400 | 0x80000,
            0o644,
        )
    };
    if file_number < 0 {
        return Err(LogFailure::OpenFailed(-file_number as i32));
    }
    let mut write_result = Ok(());
    while !written_bytes.is_empty() {
        // Safety: `write` only reads the bytes of the slice.
        let written_count = unsafe {
            call_system(
                1,
                file_number,
                written_bytes.as_ptr() as i64,
                written_bytes.len() as i64,
            )
        };
        if written_count == -4 {
            continue;
        }
        if written_count < 0 {
            write_result = Err(LogFailure::WriteFailed(
                written_bytes.len(),
                -written_count as i32,
            ));
            break;
        }
        if written_count == 0 {
            break;
        }
        // `write` never gives more than it was asked to write: no panic.
        written_bytes = &written_bytes[written_count as usize..];
    }
    // Safety: `close` of the file this opened touches no memory.
    unsafe { call_system(3, file_number, 0, 0) };
    write_result
}

/// A Linux system call with three arguments.
#[cfg(nphp_runtime)]
unsafe fn call_system(
    call_number: i64,
    first_argument: i64,
    second_argument: i64,
    third_argument: i64,
) -> i64 {
    let call_result: i64;
    // Safety: the callers give system calls that only read the memory
    // their arguments point at.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") call_number => call_result,
            in("rdi") first_argument,
            in("rsi") second_argument,
            in("rdx") third_argument,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    call_result
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn describe_exact(float_value: f64) -> String {
        let mut float_text = String::new();
        write_exact_float(float_value, &mut float_text).unwrap();
        float_text
    }

    #[test]
    fn writes_exact_floats_as_php() {
        for (float_value, php_text) in [
            (1e14, "100000000000000"),
            (1.5e15, "1500000000000000"),
            (123456789012345.5, "123456789012345.5"),
            (1234567890123456.7, "1234567890123456.8"),
            (12345678901234567.0, "12345678901234568"),
            // As near to two of them: the even digit.
            (1_940_449.0 / 65_536.0, "29.608901977539062"),
            (-1_940_449.0 / 65_536.0, "-29.608901977539062"),
            (1e20, "1.0E+20"),
            (-1e19, "-1.0E+19"),
            (0.0001, "0.0001"),
            (0.00001, "1.0E-5"),
            (1.25e-5, "1.25E-5"),
            (1e-7, "1.0E-7"),
            (-0.5, "-0.5"),
            (7.5, "7.5"),
            (0.1 + 0.2, "0.30000000000000004"),
            (2.0, "2"),
            (-0.0, "-0"),
            (f64::NAN, "NAN"),
            (f64::NEG_INFINITY, "-INF"),
        ] {
            assert_eq!(describe_exact(float_value), php_text, "{float_value}");
        }
    }

    #[test]
    fn writes_trace_values_as_php() {
        let describe_trace = |value_view: ValueView<'_>| {
            let mut trace_text = String::new();
            write_trace_value(value_view, &mut trace_text).unwrap();
            trace_text
        };
        assert_eq!(describe_trace(ValueView::FloatNumber(2.0)), "2.0");
        assert_eq!(describe_trace(ValueView::FloatNumber(-0.0)), "-0.0");
        assert_eq!(describe_trace(ValueView::FloatNumber(1e100)), "1.0E+100");
        assert_eq!(describe_trace(ValueView::FloatNumber(0.1 + 0.2)), "0.3");
        assert_eq!(describe_trace(ValueView::FloatNumber(f64::NAN)), "NAN");
        assert_eq!(describe_trace(ValueView::NullValue), "NULL");
        assert_eq!(
            describe_trace(ValueView::TextBytes(
                b"\\x\x1b\x01\x7f\xc3\xa9\t\r\x0b\x0c\"'"
            )),
            "'\\\\x\\e\\x01\\x7F\\xC3\\xA9\\t\\r\\v\\f\"''"
        );
        assert_eq!(
            describe_trace(ValueView::TextBytes(b"abcdefghijklmnopqrstuvwxyz")),
            "'abcdefghijklmno...'"
        );
    }
}
