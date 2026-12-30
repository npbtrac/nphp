//! PHP 8.5's rules on values, written once for both modes: interpreter
//! mode builds this file into nphp, and the runtime every compiled
//! program carries builds it too (`runtime/native_runtime.rs`). It uses
//! only `core`, and works on [`ValueView`]s, so it doesn't care how a
//! mode holds its values.
//!
//! When PHP would stop, or warn and go on, the rule gives an
//! [`OperationFailure`], and the script stops with its message.

use core::fmt::Write;

#[path = "float_power.rs"]
pub mod float_power;

use crate::array_blocks::{ArrayFailure, ArrayKey, ArrayView, WalkStack, WalkedPair};
use crate::closure_blocks::ClosureView;
use crate::name_lists;
use crate::php_messages::{
    E_USER_DEPRECATED, E_USER_ERROR, E_USER_NOTICE, E_USER_WARNING, NoticeList, ThrownClass,
    ValueNotice, find_level_constant,
};

/// A value, as the rules see it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueView<'value> {
    NullValue,
    BooleanValue(bool),
    IntegerNumber(i64),
    FloatNumber(f64),
    TextBytes(&'value [u8]),
    /// An array (epic 18).
    ArrayItems(ArrayView<'value>),
    /// A closure (epic 19, story 5).
    ClosureItem(ClosureView<'value>),
}

/// A number: what arithmetic gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NumberValue {
    IntegerNumber(i64),
    FloatNumber(f64),
}

impl NumberValue {
    pub fn convert_to_float(self) -> f64 {
        convert_to_float(self)
    }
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
    /// `**` (epic 17, story 2).
    PowerOperator = 5,
    /// `&`
    BitAndOperator = 6,
    /// `|`
    BitOrOperator = 7,
    /// `^`
    BitXorOperator = 8,
    /// `<<`
    ShiftLeftOperator = 9,
    /// `>>`
    ShiftRightOperator = 10,
    /// `~` before a value: the value is the left side, and the right
    /// side is not used.
    BitNotOperator = 11,
    /// `<=>`: -1, 0 or 1 (epic 17, story 4).
    OrderOperator = 12,
    /// `xor`: 1 when one side only is true, else 0; the front end makes
    /// it `true` or `false`.
    LogicXorOperator = 13,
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
            ArithmeticOperator::PowerOperator,
            ArithmeticOperator::BitAndOperator,
            ArithmeticOperator::BitOrOperator,
            ArithmeticOperator::BitXorOperator,
            ArithmeticOperator::ShiftLeftOperator,
            ArithmeticOperator::ShiftRightOperator,
            ArithmeticOperator::BitNotOperator,
            ArithmeticOperator::OrderOperator,
            ArithmeticOperator::LogicXorOperator,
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
            ArithmeticOperator::PowerOperator => "**",
            ArithmeticOperator::BitAndOperator => "&",
            ArithmeticOperator::BitOrOperator => "|",
            ArithmeticOperator::BitXorOperator => "^",
            ArithmeticOperator::ShiftLeftOperator => "<<",
            ArithmeticOperator::ShiftRightOperator => ">>",
            ArithmeticOperator::BitNotOperator => "~",
            ArithmeticOperator::OrderOperator => "<=>",
            ArithmeticOperator::LogicXorOperator => "xor",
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
    if let (ValueView::TextBytes(left_bytes), ValueView::TextBytes(right_bytes)) =
        (left_view, right_view)
        && let Some(is_true) = compare_texts(comparison_operator, left_bytes, right_bytes)
    {
        return is_true;
    }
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

/// `left <operator> right` on two whole numbers that strings of digits
/// held, one or both (`5 == '5'`, `'03' < '10'`): equal or not as
/// numbers, and never identical (a string is never identical to a whole
/// number, and two strings are only with the same bytes, which is asked
/// before this).
#[inline(always)]
pub fn compare_number_text(
    comparison_operator: ComparisonOperator,
    left_integer: i64,
    right_integer: i64,
) -> bool {
    match comparison_operator {
        ComparisonOperator::IsEqual => left_integer == right_integer,
        ComparisonOperator::NotEqual => left_integer != right_integer,
        ComparisonOperator::IsIdentical => false,
        ComparisonOperator::NotIdentical => true,
        ComparisonOperator::IsLess => left_integer < right_integer,
        ComparisonOperator::IsLessOrEqual => left_integer <= right_integer,
        ComparisonOperator::IsGreater => left_integer > right_integer,
        ComparisonOperator::IsGreaterOrEqual => left_integer >= right_integer,
    }
}

/// `left <operator> right` on two floats, or a whole number and a float
/// (`is_same_type` false), as PHP compares them: as floats, and NAN equal
/// to nothing. (Interpreter mode has `compare_any_floats` instead.)
#[cfg_attr(not(nphp_runtime), allow(dead_code))]
#[inline(always)]
pub fn compare_float_pair(
    comparison_operator: ComparisonOperator,
    left_float: f64,
    right_float: f64,
    is_same_type: bool,
) -> bool {
    match comparison_operator {
        ComparisonOperator::IsEqual => left_float == right_float,
        ComparisonOperator::NotEqual => left_float != right_float,
        ComparisonOperator::IsIdentical => is_same_type && left_float == right_float,
        ComparisonOperator::NotIdentical => !(is_same_type && left_float == right_float),
        ComparisonOperator::IsLess => left_float < right_float,
        ComparisonOperator::IsLessOrEqual => left_float <= right_float,
        ComparisonOperator::IsGreater => left_float > right_float,
        ComparisonOperator::IsGreaterOrEqual => left_float >= right_float,
    }
}

/// `left <operator> right` on two strings when it asks whether they are
/// equal; `None` for `<` and the others.
#[inline(always)]
pub fn compare_texts(
    comparison_operator: ComparisonOperator,
    left_bytes: &[u8],
    right_bytes: &[u8],
) -> Option<bool> {
    match comparison_operator {
        ComparisonOperator::IsEqual => Some(is_text_equal(left_bytes, right_bytes)),
        ComparisonOperator::NotEqual => Some(!is_text_equal(left_bytes, right_bytes)),
        ComparisonOperator::IsIdentical => Some(is_same_bytes(left_bytes, right_bytes)),
        ComparisonOperator::NotIdentical => Some(!is_same_bytes(left_bytes, right_bytes)),
        _ => None,
    }
}

/// `==` on two strings. The same bytes are always equal; other bytes are
/// only when both strings are numbers, which no string that starts with
/// a byte above `9` is.
#[inline(always)]
fn is_text_equal(left_bytes: &[u8], right_bytes: &[u8]) -> bool {
    if is_same_bytes(left_bytes, right_bytes) {
        return true;
    }
    if is_word_text(left_bytes) || is_word_text(right_bytes) {
        return false;
    }
    compare_text_order(left_bytes, right_bytes) == 0
}

/// Whether a string is no number for sure, from its first byte: no number
/// starts with a byte above `9`, and an empty string is none.
#[inline(always)]
pub fn is_word_text(text_bytes: &[u8]) -> bool {
    text_bytes
        .first()
        .is_none_or(|first_byte| *first_byte > b'9')
}

/// Whether two strings hold the same bytes, eight at a time: short ones,
/// nearly all there are, with no call.
#[inline(always)]
pub fn is_same_bytes(left_bytes: &[u8], right_bytes: &[u8]) -> bool {
    let text_length = left_bytes.len();
    if text_length != right_bytes.len() {
        return false;
    }
    if text_length > 32 {
        return left_bytes == right_bytes;
    }
    if text_length >= 8 {
        let (left_words, _) = left_bytes.as_chunks::<8>();
        let (right_words, _) = right_bytes.as_chunks::<8>();
        return left_words
            .iter()
            .zip(right_words)
            .all(|(left_word, right_word)| {
                u64::from_ne_bytes(*left_word) == u64::from_ne_bytes(*right_word)
            })
            // The last eight, some of them for the second time.
            && left_bytes.last_chunk::<8>().map(|word| u64::from_ne_bytes(*word))
                == right_bytes.last_chunk::<8>().map(|word| u64::from_ne_bytes(*word));
    }
    if let (Some(left_start), Some(right_start), Some(left_end), Some(right_end)) = (
        left_bytes.first_chunk::<4>(),
        right_bytes.first_chunk::<4>(),
        left_bytes.last_chunk::<4>(),
        right_bytes.last_chunk::<4>(),
    ) {
        return u32::from_ne_bytes(*left_start) == u32::from_ne_bytes(*right_start)
            && u32::from_ne_bytes(*left_end) == u32::from_ne_bytes(*right_end);
    }
    // At most three bytes: the first, the middle one and the last are
    // all of them.
    match (left_bytes, right_bytes) {
        ([left_first, .., left_last], [right_first, .., right_last]) => {
            left_first == right_first
                && left_last == right_last
                && left_bytes[text_length / 2] == right_bytes[text_length / 2]
        }
        ([left_byte], [right_byte]) => left_byte == right_byte,
        _ => true,
    }
}

/// The order of two strings' bytes: short ones with no call.
#[inline(always)]
pub fn order_bytes(left_bytes: &[u8], right_bytes: &[u8]) -> core::cmp::Ordering {
    // Nearly always one of the first bytes tells.
    for (left_byte, right_byte) in left_bytes.iter().zip(right_bytes).take(8) {
        if left_byte != right_byte {
            return left_byte.cmp(right_byte);
        }
    }
    left_bytes.cmp(right_bytes)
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
        (ValueView::ArrayItems(left_array), ValueView::ArrayItems(right_array)) => {
            compare_arrays(left_array, right_array, true) == 0
        }
        (ValueView::TextBytes(left_bytes), ValueView::TextBytes(right_bytes)) => {
            is_same_bytes(left_bytes, right_bytes)
        }
        (ValueView::ClosureItem(left_closure), ValueView::ClosureItem(right_closure)) => {
            left_closure.is_same_closure(right_closure)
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

/// How PHP's message for the memory limit starts.
pub const EXHAUSTED_MESSAGE_START: &str = "Allowed memory size of ";

/// Whether a fatal error's message is PHP's for the memory limit, whose
/// stack trace shows only the call that ran (PHP builds no more of it
/// with no memory left).
pub fn check_exhausted_message(message_bytes: &[u8]) -> bool {
    message_bytes.starts_with(EXHAUSTED_MESSAGE_START.as_bytes())
}

/// Why PHP stops: an error it throws, or a limit of nphp's own. (What
/// PHP warns about and goes on is a [`ValueNotice`].)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OperationFailure {
    DivisionByZero,
    ModuloByZero,
    /// `<<` or `>>` by a number below 0 (epic 17, story 2).
    NegativeShift,
    /// `~` on `null`, `true` or `false`: the value as PHP names it.
    UnsupportedBitNot(&'static str),
    /// An operand that is not a number and can't be one, as PHP's
    /// TypeError: the operator and the operands' types.
    UnsupportedOperands(&'static str, &'static str, &'static str),
    /// A function's argument of a type it doesn't take: where it is
    /// given, the type it takes, and the type it got.
    UnsupportedArgument(ArgumentSpot, &'static str, &'static str),
    /// A value written in the script, or worked out, given where a function
    /// takes a variable by reference.
    ValueByReference(ArgumentSpot),
    /// `$text['x']`: a string that isn't a whole number.
    UnsupportedOffset,
    /// `$text[0] = ''`.
    EmptyOffsetText,
    /// What can't be done to a string's character.
    RefusedOffset(OffsetRefusal),
    /// `$number[0] = 'a'`.
    ScalarContainer,
    /// `unset($number[0])`.
    ScalarUnset,
    /// A key that is an array (`$list[[]]`): what it was a key for.
    ArrayAsKey(KeyUse),
    /// [`Self::ArrayAsKey`] of a closure.
    ClosureAsKey(KeyUse),
    /// `$list[] = 1` past the largest key.
    NextKeyTaken,
    /// `$closure[0]`, to read or to change.
    ClosureContainer,
    /// `++` or `--` on an array.
    ArrayStep(StepDirection),
    /// `++` or `--` on a closure.
    ClosureStep(StepDirection),
    /// `...<value>` of what is no array: the value as PHP names it, and
    /// whether it is in a call.
    NotUnpacked(&'static str, bool),
    /// A string that would take all strings past `MAX_TEXT_TOTAL`.
    TextTooLarge,
    /// PHP's fatal error for the memory limit (epic 16, story 5): the
    /// limit, and the bytes the script asked for (nphp's own number).
    MemoryExhausted(u64, u64),
    /// PHP's fatal error for the time limit (epic 16, story 6): the
    /// limit, in seconds.
    TimeExceeded(i64),
}

impl OperationFailure {
    /// What PHP throws for it; `None` for a limit of nphp's own.
    pub fn find_thrown_class(self) -> Option<ThrownClass> {
        match self {
            OperationFailure::DivisionByZero | OperationFailure::ModuloByZero => {
                Some(ThrownClass::DivisionByZeroError)
            }
            OperationFailure::NegativeShift => Some(ThrownClass::ArithmeticError),
            OperationFailure::UnsupportedBitNot(_) => Some(ThrownClass::TypeError),
            OperationFailure::UnsupportedOperands(..)
            | OperationFailure::UnsupportedArgument(..) => Some(ThrownClass::TypeError),
            OperationFailure::UnsupportedOffset
            | OperationFailure::NotUnpacked(_, true)
            | OperationFailure::ArrayAsKey(_)
            | OperationFailure::ClosureAsKey(_)
            | OperationFailure::ClosureStep(_)
            | OperationFailure::ArrayStep(_) => Some(ThrownClass::TypeError),
            OperationFailure::ValueByReference(_)
            | OperationFailure::NotUnpacked(_, false)
            | OperationFailure::EmptyOffsetText
            | OperationFailure::RefusedOffset(_)
            | OperationFailure::ScalarContainer
            | OperationFailure::ClosureContainer
            | OperationFailure::NextKeyTaken
            | OperationFailure::ScalarUnset => Some(ThrownClass::Error),
            OperationFailure::TextTooLarge
            | OperationFailure::MemoryExhausted(..)
            | OperationFailure::TimeExceeded(_) => None,
        }
    }

    /// Whether PHP ends the script with a fatal error it doesn't throw.
    pub fn is_fatal(self) -> bool {
        matches!(
            self,
            OperationFailure::MemoryExhausted(..) | OperationFailure::TimeExceeded(_)
        )
    }

    /// The message, as PHP gives it (nphp's own words for its limits).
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
            OperationFailure::DivisionByZero => message_writer.write_str("Division by zero"),
            OperationFailure::ModuloByZero => message_writer.write_str("Modulo by zero"),
            OperationFailure::NegativeShift => {
                message_writer.write_str("Bit shift by negative number")
            }
            OperationFailure::UnsupportedBitNot(value_name) => {
                write!(message_writer, "Cannot perform bitwise not on {value_name}")
            }
            OperationFailure::UnsupportedOperands(operator_symbol, left_type, right_type) => {
                write!(
                    message_writer,
                    "Unsupported operand types: {left_type} {operator_symbol} {right_type}"
                )
            }
            OperationFailure::UnsupportedArgument(argument_spot, wanted_type, value_type) => {
                argument_spot.write_start(message_writer)?;
                write!(message_writer, " must be of type {wanted_type}")?;
                // PHP says no more of a type like `ini_set`'s value.
                if wanted_type == INI_VALUE_TYPE {
                    return Ok(());
                }
                write!(message_writer, ", {value_type} given")
            }
            OperationFailure::ValueByReference(argument_spot) => {
                argument_spot.write_start(message_writer)?;
                message_writer.write_str(" could not be passed by reference")
            }
            OperationFailure::UnsupportedOffset => {
                message_writer.write_str("Cannot access offset of type string on string")
            }
            OperationFailure::EmptyOffsetText => {
                message_writer.write_str("Cannot assign an empty string to a string offset")
            }
            OperationFailure::RefusedOffset(offset_refusal) => {
                message_writer.write_str(match offset_refusal {
                    OffsetRefusal::AppendText => "[] operator not supported for strings",
                    OffsetRefusal::StepOffset => "Cannot increment/decrement string offsets",
                    OffsetRefusal::CombineOffset => {
                        "Cannot use assign-op operators with string offsets"
                    }
                    OffsetRefusal::InsideOffset => "Cannot use string offset as an array",
                    OffsetRefusal::UnsetOffset => "Cannot unset string offsets",
                    OffsetRefusal::ReferenceOffset => {
                        "Cannot create references to/from string offsets"
                    }
                })
            }
            OperationFailure::ScalarContainer => {
                message_writer.write_str("Cannot use a scalar value as an array")
            }
            OperationFailure::ScalarUnset => {
                message_writer.write_str("Cannot unset offset in a non-array variable")
            }
            OperationFailure::ArrayAsKey(key_use) => message_writer.write_str(match key_use {
                KeyUse::TextOffset => "Cannot access offset of type array on string",
                KeyUse::PresentTest => "Cannot access offset of type array in isset or empty",
                KeyUse::UnsetKey => "Cannot unset offset of type array on array",
                KeyUse::PlainKey => "Cannot access offset of type array on array",
            }),
            OperationFailure::ClosureAsKey(key_use) => message_writer.write_str(match key_use {
                KeyUse::TextOffset => "Cannot access offset of type Closure on string",
                KeyUse::PresentTest => "Cannot access offset of type Closure in isset or empty",
                KeyUse::UnsetKey => "Cannot unset offset of type Closure on array",
                KeyUse::PlainKey => "Cannot access offset of type Closure on array",
            }),
            OperationFailure::ClosureContainer => {
                message_writer.write_str("Cannot use object of type Closure as array")
            }
            OperationFailure::ClosureStep(StepDirection::StepUp) => {
                message_writer.write_str("Cannot increment Closure")
            }
            OperationFailure::ClosureStep(StepDirection::StepDown) => {
                message_writer.write_str("Cannot decrement Closure")
            }
            OperationFailure::NextKeyTaken => message_writer.write_str(
                "Cannot add element to the array as the next element is already occupied",
            ),
            OperationFailure::NotUnpacked(value_name, _) => write!(
                message_writer,
                "Only arrays and Traversables can be unpacked, {value_name} given"
            ),
            OperationFailure::ArrayStep(StepDirection::StepUp) => {
                message_writer.write_str("Cannot increment array")
            }
            OperationFailure::ArrayStep(StepDirection::StepDown) => {
                message_writer.write_str("Cannot decrement array")
            }
            OperationFailure::TextTooLarge => {
                message_writer.write_str("the strings would take more than 1 GiB of memory")
            }
            OperationFailure::MemoryExhausted(limit_bytes, tried_bytes) => write!(
                message_writer,
                "{EXHAUSTED_MESSAGE_START}{limit_bytes} bytes exhausted (tried to allocate {tried_bytes} bytes)"
            ),
            OperationFailure::TimeExceeded(limit_seconds) => write!(
                message_writer,
                "Maximum execution time of {limit_seconds} second{} exceeded",
                if limit_seconds == 1 { "" } else { "s" }
            ),
        }
    }
}

impl From<ArrayFailure> for OperationFailure {
    /// (A memory limit: the one the script just passed.)
    fn from(array_failure: ArrayFailure) -> OperationFailure {
        match array_failure {
            ArrayFailure::MemoryShortage => crate::script_memory::find_text_failure(),
            ArrayFailure::NextKeyTaken => OperationFailure::NextKeyTaken,
        }
    }
}

/// What a key is for: PHP's messages about one tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyUse {
    /// Reading, writing, and making an array.
    PlainKey = 0,
    /// The last key of `isset` and `empty`.
    PresentTest = 1,
    /// `unset`.
    UnsetKey = 2,
    /// An offset of a string.
    TextOffset = 3,
}

/// The key of an array a value gives, by PHP's rules, with its warnings.
#[inline(always)]
pub fn find_array_key<'key>(
    key_view: ValueView<'key>,
    key_use: KeyUse,
    notice_list: &NoticeList,
) -> Result<ArrayKey<'key>, OperationFailure> {
    match key_view {
        ValueView::IntegerNumber(key_number) => Ok(ArrayKey::WholeNumber(key_number)),
        ValueView::TextBytes(key_bytes) => Ok(find_text_key(key_bytes)),
        _ => find_other_key(key_view, key_use, notice_list),
    }
}

/// The key a string is: a whole number when it is written as PHP writes
/// that number (`'8'`, `'-8'`; not `'08'`, `'-0'` or `' 8'`).
#[inline(always)]
pub fn find_text_key(key_bytes: &[u8]) -> ArrayKey<'_> {
    // Nearly every key that is a string starts with a letter.
    match key_bytes.first() {
        Some(b'0'..=b'9' | b'-') => {
            read_key_number(key_bytes).map_or(ArrayKey::TextKey(key_bytes), ArrayKey::WholeNumber)
        }
        _ => ArrayKey::TextKey(key_bytes),
    }
}

fn read_key_number(key_bytes: &[u8]) -> Option<i64> {
    let (is_negative, digit_bytes) = match key_bytes {
        [b'-', digit_bytes @ ..] => (true, digit_bytes),
        digit_bytes => (false, digit_bytes),
    };
    match digit_bytes {
        [] | [b'0', _, ..] => return None,
        [b'0'] if is_negative => return None,
        _ if digit_bytes.len() > 19 => return None,
        _ => {}
    }
    let mut key_number = 0i64;
    for digit_byte in digit_bytes {
        if !digit_byte.is_ascii_digit() {
            return None;
        }
        // Below 0, so that the smallest whole number is one.
        key_number = key_number
            .checked_mul(10)?
            .checked_sub(i64::from(digit_byte - b'0'))?;
    }
    if is_negative {
        Some(key_number)
    } else {
        key_number.checked_neg()
    }
}

#[cold]
#[inline(never)]
fn find_other_key(
    key_view: ValueView<'_>,
    key_use: KeyUse,
    notice_list: &NoticeList,
) -> Result<ArrayKey<'static>, OperationFailure> {
    Ok(match key_view {
        ValueView::NullValue => {
            if key_use != KeyUse::UnsetKey {
                notice_list.add_notice(ValueNotice::NullArrayKey);
            }
            ArrayKey::TextKey(b"")
        }
        ValueView::BooleanValue(boolean_value) => ArrayKey::WholeNumber(boolean_value.into()),
        ValueView::FloatNumber(float_value) => {
            if !is_integer_range(float_value) {
                notice_list.add_notice(ValueNotice::UnrepresentableFloat(float_value));
                if float_value.is_nan() {
                    notice_list.add_notice(ValueNotice::LossyFloat(float_value));
                }
            } else if float_value as i64 as f64 != float_value {
                notice_list.add_notice(ValueNotice::LossyFloat(float_value));
            }
            ArrayKey::WholeNumber(if is_integer_range(float_value) {
                float_value as i64
            } else {
                wrap_float(float_value)
            })
        }
        ValueView::ArrayItems(_) => return Err(OperationFailure::ArrayAsKey(key_use)),
        ValueView::ClosureItem(_) => return Err(OperationFailure::ClosureAsKey(key_use)),
        // The caller looked at these.
        ValueView::IntegerNumber(key_number) => ArrayKey::WholeNumber(key_number),
        ValueView::TextBytes(_) => ArrayKey::TextKey(b""),
    })
}

/// The warning for a key that isn't in an array, as PHP writes it.
pub fn write_missing_key(array_key: ArrayKey<'_>, mut write_bytes: impl FnMut(&[u8])) {
    write_bytes(b"Undefined array key ");
    match array_key {
        ArrayKey::WholeNumber(key_number) => {
            write_bytes(format_integer(key_number, &mut [0; 20]));
        }
        ArrayKey::TextKey(key_bytes) => {
            write_bytes(b"\"");
            write_bytes(key_bytes);
            write_bytes(b"\"");
        }
    }
}

/// What PHP refuses to do to a string's character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OffsetRefusal {
    /// `$text[] = 'a'`
    AppendText = 0,
    /// `$text[0]++`
    StepOffset = 1,
    /// `$text[0] .= 'a'`
    CombineOffset = 2,
    /// `$text[0][0] = 'a'`
    InsideOffset = 3,
    /// `unset($text[0])`
    UnsetOffset = 4,
    /// `next($text[0])`
    ReferenceOffset = 5,
}

impl OffsetRefusal {
    /// The refusal of this number, as compiled code gives it.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_refusal(refusal_number: u8) -> OffsetRefusal {
        match refusal_number {
            0 => OffsetRefusal::AppendText,
            1 => OffsetRefusal::StepOffset,
            2 => OffsetRefusal::CombineOffset,
            4 => OffsetRefusal::UnsetOffset,
            5 => OffsetRefusal::ReferenceOffset,
            _ => OffsetRefusal::InsideOffset,
        }
    }
}

/// The place in a string a key gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextOffset<'key> {
    pub offset_value: i64,
    /// A key that only starts with a whole number (`'1x'`): PHP warns,
    /// with the key's text ([`ILLEGAL_KEY_PARTS`]), before anything else.
    pub illegal_key: Option<&'key [u8]>,
}

impl TextOffset<'_> {
    /// The offset counted from the start, for a string of `text_length`
    /// bytes; `None` before its start. It may be past its end.
    pub fn find_position(self, text_length: usize) -> Option<usize> {
        if self.offset_value < 0 {
            usize::try_from(self.offset_value + text_length as i64).ok()
        } else {
            usize::try_from(self.offset_value).ok()
        }
    }
}

/// How `$text[key]` is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OffsetReadKind {
    /// With PHP's warnings.
    PlainRead = 0,
    /// For `??`: a key that can't be one gives `null`, and a float, a
    /// boolean or `null` gives no warning.
    FallbackCheck = 1,
    /// For the last offset in `isset` and `empty`: as for `??`, but a key
    /// that only starts with a whole number is none (and gives no
    /// warning), and a float with a fraction is deprecated. An array gives
    /// only whether it has elements, which is all they ask: it isn't shared.
    PresentTest = 2,
    /// With PHP's warnings, for a condition: an array gives what
    /// [`OffsetReadKind::PresentTest`] gives.
    ConditionTest = 3,
    /// For `[$first] = <value>`: as [`OffsetReadKind::PlainRead`], but
    /// only an array has elements.
    ListRead = 4,
}

impl OffsetReadKind {
    /// Whether what isn't there is `null`, with no warning.
    pub fn is_quiet(self) -> bool {
        matches!(
            self,
            OffsetReadKind::FallbackCheck | OffsetReadKind::PresentTest
        )
    }

    /// Whether an array only gives whether it has elements.
    pub fn is_test(self) -> bool {
        matches!(
            self,
            OffsetReadKind::PresentTest | OffsetReadKind::ConditionTest
        )
    }

    /// The kind of this number, as compiled code gives it.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_kind(kind_number: u8) -> OffsetReadKind {
        match kind_number {
            0 => OffsetReadKind::PlainRead,
            1 => OffsetReadKind::FallbackCheck,
            2 => OffsetReadKind::PresentTest,
            3 => OffsetReadKind::ConditionTest,
            _ => OffsetReadKind::ListRead,
        }
    }

    /// The kind of the keys before the last one of a path.
    pub fn find_outer_kind(self) -> OffsetReadKind {
        match self {
            OffsetReadKind::PresentTest => OffsetReadKind::FallbackCheck,
            OffsetReadKind::ConditionTest => OffsetReadKind::PlainRead,
            _ => self,
        }
    }
}

/// What `unset` of a variable's offset looks at
/// ([`check_unset_offset`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum UnsetStep {
    /// The variable and its only offset: `unset($text[key])`.
    LastOffset = 0,
    /// The variable, before its first offset of several is worked out.
    OuterValue = 1,
    /// Its first offset of several: `unset($text[key][1])`.
    FirstOffset = 2,
}

impl UnsetStep {
    /// The step of this number, as compiled code gives it.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_step(step_number: u8) -> UnsetStep {
        match step_number {
            0 => UnsetStep::LastOffset,
            1 => UnsetStep::OuterValue,
            _ => UnsetStep::FirstOffset,
        }
    }
}

/// `unset($container[key])` of anything but an array: nothing happens
/// when it is `null` or `false` (which is deprecated); anything else
/// fails.
pub fn check_unset_offset(
    unset_step: UnsetStep,
    container_view: ValueView<'_>,
    key_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<(), OperationFailure> {
    match container_view {
        ValueView::NullValue => Ok(()),
        ValueView::BooleanValue(false) => {
            if unset_step != UnsetStep::FirstOffset {
                notice_list.add_notice(ValueNotice::FalseMadeArray);
            }
            Ok(())
        }
        ValueView::TextBytes(_) => match unset_step {
            UnsetStep::OuterValue => Ok(()),
            UnsetStep::LastOffset => {
                Err(OperationFailure::RefusedOffset(OffsetRefusal::UnsetOffset))
            }
            UnsetStep::FirstOffset => {
                let offset_refusal =
                    match find_text_offset(key_view, OffsetReadKind::PlainRead, notice_list) {
                        Ok(_) => OffsetRefusal::InsideOffset,
                        Err(_) => OffsetRefusal::UnsetOffset,
                    };
                Err(OperationFailure::RefusedOffset(offset_refusal))
            }
        },
        ValueView::ClosureItem(_) => Err(OperationFailure::ClosureContainer),
        _ => Err(OperationFailure::ScalarUnset),
    }
}

/// The place in a string `key_view` gives, as PHP works it out; `None`
/// when it gives none and the read is quiet.
pub fn find_text_offset<'key>(
    key_view: ValueView<'key>,
    read_kind: OffsetReadKind,
    notice_list: &NoticeList,
) -> Result<Option<TextOffset<'key>>, OperationFailure> {
    let (offset_value, illegal_key) = match key_view {
        ValueView::IntegerNumber(integer_value) => (integer_value, None),
        ValueView::TextBytes(key_bytes) => match parse_numeric_text(key_bytes) {
            TextNumber::WholeText(NumberValue::IntegerNumber(integer_value)) => {
                (integer_value, None)
            }
            TextNumber::LeadingNumber(NumberValue::IntegerNumber(integer_value))
                if read_kind != OffsetReadKind::PresentTest =>
            {
                (integer_value, Some(key_bytes))
            }
            _ if read_kind.is_quiet() => return Ok(None),
            _ => return Err(OperationFailure::UnsupportedOffset),
        },
        ValueView::ArrayItems(_) | ValueView::ClosureItem(_)
            if read_kind == OffsetReadKind::PresentTest =>
        {
            return Ok(None);
        }
        ValueView::ClosureItem(_) => {
            return Err(OperationFailure::ClosureAsKey(KeyUse::TextOffset));
        }
        ValueView::ArrayItems(_) => {
            return Err(OperationFailure::ArrayAsKey(KeyUse::TextOffset));
        }
        ValueView::FloatNumber(_) | ValueView::BooleanValue(_) | ValueView::NullValue => {
            match (read_kind, key_view) {
                (
                    OffsetReadKind::PlainRead
                    | OffsetReadKind::ConditionTest
                    | OffsetReadKind::ListRead,
                    _,
                ) => {
                    notice_list.add_notice(ValueNotice::OffsetCast);
                }
                (OffsetReadKind::PresentTest, ValueView::FloatNumber(float_value)) => {
                    let is_in_range = is_integer_range(float_value);
                    if !is_in_range {
                        notice_list.add_notice(ValueNotice::UnrepresentableFloat(float_value));
                    }
                    if !is_in_range || float_value as i64 as f64 != float_value {
                        notice_list.add_notice(ValueNotice::LossyFloat(float_value));
                    }
                }
                _ => {}
            }
            let integer_value = match key_view {
                // In the range of whole numbers, its fraction goes.
                ValueView::FloatNumber(float_value) if float_value.abs() < 9.2e18 => {
                    float_value as i64
                }
                ValueView::FloatNumber(float_value) => wrap_float(float_value),
                ValueView::BooleanValue(boolean_value) => boolean_value.into(),
                _ => 0,
            };
            (integer_value, None)
        }
    };
    Ok(Some(TextOffset {
        offset_value,
        illegal_key,
    }))
}

/// What `[$first] = <value>` takes from a value that is no array: PHP's
/// warning, unless it is `null`; what it gives is `null`.
#[cold]
pub fn warn_other_source(source_view: ValueView<'_>, notice_list: &NoticeList) {
    if let ValueView::ClosureItem(_) = source_view {
        notice_list.add_notice(ValueNotice::ClosureContainer);
    } else if source_view != ValueView::NullValue {
        notice_list.add_notice(ValueNotice::NoArraySource(find_type_name(source_view)));
    }
}

/// What `<container>[<key>]` gives for a container that is not a string:
/// PHP's warning, unless it is read quietly; the value is `null`.
pub fn warn_other_container(
    container_view: ValueView<'_>,
    is_quiet: bool,
    notice_list: &NoticeList,
) {
    if let ValueView::ClosureItem(_) = container_view {
        notice_list.add_notice(ValueNotice::ClosureContainer);
    } else if !is_quiet {
        notice_list.add_notice(ValueNotice::NonTextOffset(match container_view {
            ValueView::BooleanValue(true) => "true",
            ValueView::BooleanValue(false) => "false",
            other_view => find_type_name(other_view),
        }));
    }
}

/// Whether writing to a key of a container that is neither a string nor an
/// array (`None`: a variable with no value) makes an array of it; `false`
/// does with a deprecation.
pub fn check_new_array(
    container_view: Option<ValueView<'_>>,
    notice_list: &NoticeList,
) -> Result<(), OperationFailure> {
    match container_view {
        None | Some(ValueView::NullValue) => Ok(()),
        Some(ValueView::BooleanValue(false)) => {
            notice_list.add_notice(ValueNotice::FalseMadeArray);
            Ok(())
        }
        Some(ValueView::ClosureItem(_)) => Err(OperationFailure::ClosureContainer),
        _ => Err(OperationFailure::ScalarContainer),
    }
}

/// The message for a key that only starts with a whole number: its two
/// parts, around the key's bytes.
pub const ILLEGAL_KEY_PARTS: (&str, &str) = ("Illegal string offset \"", "\"");

/// Where a function is given a value: `rand(): Argument #1 ($min)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgumentSpot {
    pub function_name: &'static str,
    /// Counted from 1.
    pub argument_number: u8,
    pub parameter_name: &'static str,
}

impl ArgumentSpot {
    /// The start of a message about it, in one copy for them all.
    #[inline(never)]
    pub fn write_start(self, message_writer: &mut impl Write) -> core::fmt::Result {
        write!(
            message_writer,
            "{}(): Argument #{}",
            self.function_name, self.argument_number
        )?;
        // One of `...$arrays` has no name of its own.
        if !self.parameter_name.is_empty() {
            write!(message_writer, " (${})", self.parameter_name)?;
        }
        Ok(())
    }
}

/// The name of a value's type where PHP says what it was given: `true` and
/// `false` have their own.
pub fn find_given_name(value_view: ValueView<'_>) -> &'static str {
    match value_view {
        ValueView::BooleanValue(true) => "true",
        ValueView::BooleanValue(false) => "false",
        _ => find_type_name(value_view),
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
        ValueView::ArrayItems(_) => "array",
        ValueView::ClosureItem(_) => "Closure",
    }
}

/// PHP's warning for a `foreach` over a value that is no array.
pub fn write_walk_warning(
    value_view: ValueView<'_>,
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    let type_name = find_given_name(value_view);
    write!(
        message_writer,
        "foreach() argument must be of type array|object, {type_name} given"
    )
}

/// `left <operator> right`. What PHP warns about goes in `notice_list`.
pub fn compute_arithmetic(
    arithmetic_operator: ArithmeticOperator,
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<NumberValue, OperationFailure> {
    if arithmetic_operator == ArithmeticOperator::OrderOperator {
        let value_order = compare_loosely(left_view, right_view);
        return Ok(NumberValue::IntegerNumber(value_order.into()));
    }
    if arithmetic_operator == ArithmeticOperator::LogicXorOperator {
        let is_left_true = test_condition(left_view, notice_list);
        let is_right_true = test_condition(right_view, notice_list);
        return Ok(NumberValue::IntegerNumber(
            (is_left_true != is_right_true).into(),
        ));
    }
    if arithmetic_operator == ArithmeticOperator::BitNotOperator {
        let integer_value = match left_view {
            ValueView::IntegerNumber(integer_value) => integer_value,
            ValueView::FloatNumber(float_value) => {
                convert_for_modulo(NumberValue::FloatNumber(float_value), notice_list)
            }
            // A string is worked out byte by byte (`is_text_operation`).
            ValueView::TextBytes(_) => return Err(OperationFailure::UnsupportedBitNot("string")),
            ValueView::ArrayItems(_) => return Err(OperationFailure::UnsupportedBitNot("array")),
            ValueView::ClosureItem(_) => {
                return Err(OperationFailure::UnsupportedBitNot("Closure"));
            }
            ValueView::NullValue => return Err(OperationFailure::UnsupportedBitNot("null")),
            ValueView::BooleanValue(true) => {
                return Err(OperationFailure::UnsupportedBitNot("true"));
            }
            ValueView::BooleanValue(false) => {
                return Err(OperationFailure::UnsupportedBitNot("false"));
            }
        };
        return Ok(NumberValue::IntegerNumber(!integer_value));
    }
    let unsupported_failure = OperationFailure::UnsupportedOperands(
        arithmetic_operator.find_symbol(),
        find_type_name(left_view),
        find_type_name(right_view),
    );
    // PHP makes the left side a number, with its warnings, before it
    // looks at the right one: `'5 apples' + 'abc'` warns, then fails,
    // and `'abc' + '5 apples'` only fails.
    if matches!(
        arithmetic_operator,
        ArithmeticOperator::ModuloOperator
            | ArithmeticOperator::BitAndOperator
            | ArithmeticOperator::BitOrOperator
            | ArithmeticOperator::BitXorOperator
            | ArithmeticOperator::ShiftLeftOperator
            | ArithmeticOperator::ShiftRightOperator
    ) {
        let left_integer =
            convert_integer_operand(left_view, notice_list).ok_or(unsupported_failure)?;
        let right_integer =
            convert_integer_operand(right_view, notice_list).ok_or(unsupported_failure)?;
        return compute_numbers(
            arithmetic_operator,
            NumberValue::IntegerNumber(left_integer),
            NumberValue::IntegerNumber(right_integer),
            notice_list,
        );
    }
    let mut operand_numbers = [NumberValue::IntegerNumber(0); 2];
    for (operand_number, operand_view) in operand_numbers.iter_mut().zip([left_view, right_view]) {
        let text_number = convert_operand(operand_view).ok_or(unsupported_failure)?;
        if matches!(text_number, TextNumber::LeadingNumber(_)) {
            notice_list.add_notice(ValueNotice::NonNumericValue);
        }
        *operand_number = text_number.find_number();
    }
    compute_numbers(
        arithmetic_operator,
        operand_numbers[0],
        operand_numbers[1],
        notice_list,
    )
}

/// An operand of `%`, `&`, `|`, `^`, `<<` or `>>` as a whole number, as
/// PHP makes it one (`zendi_try_get_long`); `None` when it can't be one.
/// A float in a string is capped to the range of whole numbers (`'1e30'`
/// is PHP_INT_MAX), with the deprecation for a float-string.
fn convert_integer_operand(value_view: ValueView<'_>, notice_list: &NoticeList) -> Option<i64> {
    let ValueView::TextBytes(text_bytes) = value_view else {
        return convert_to_number(value_view)
            .map(|number_value| convert_for_modulo(number_value, notice_list));
    };
    let number_value = match parse_numeric_text(text_bytes) {
        TextNumber::NoNumber => return None,
        TextNumber::WholeText(number_value) => number_value,
        TextNumber::LeadingNumber(number_value) => {
            notice_list.add_notice(ValueNotice::NonNumericValue);
            number_value
        }
    };
    Some(match number_value {
        NumberValue::IntegerNumber(integer_value) => integer_value,
        NumberValue::FloatNumber(float_value) => {
            let capped_value = cap_float(float_value);
            if capped_value as f64 != float_value {
                notice_list.add_notice(ValueNotice::LossyFloatText(ShortText::create_text(
                    text_bytes,
                )));
            }
            capped_value
        }
    })
}

/// The float of a numeric string as a whole number, capped to their
/// range; 0 for INF.
fn cap_float(float_value: f64) -> i64 {
    if float_value.is_finite() {
        // Out of the range, the nearest one.
        float_value as i64
    } else {
        0
    }
}

/// What a cast makes a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CastKind {
    /// `(int)`
    IntegerNumber = 0,
    /// `(float)`
    FloatNumber = 1,
    /// `(string)`
    TextBytes = 2,
    /// `(bool)`
    BooleanValue = 3,
    /// `(array)`
    ArrayItems = 4,
    /// A part of a string that waits to be joined: made a string now when
    /// that gives a warning (an array, NAN), and the same value otherwise.
    JoinedPart = 5,
    /// A key that is the variable being written (`$list[$list] = 1`), which
    /// PHP reads once it is an array: `false` is one by then.
    OwnKey = 6,
    /// `is_null(value)`, and the other functions that say whether a value
    /// is of a type: `true` or `false`.
    NullTest = 7,
    BooleanTest = 8,
    IntegerTest = 9,
    FloatTest = 10,
    TextTest = 11,
    ArrayTest = 12,
    ObjectTest = 13,
    ScalarTest = 14,
    ResourceTest = 15,
    NumericTest = 16,
    /// `is_countable(value)` and `is_iterable(value)`: of nphp's values,
    /// arrays alone. PHP makes a call for them, and none for the others.
    CountableTest = 17,
    /// `true` for any value: what `settype` gives, once it wrote the
    /// variable.
    AnyTest = 18,
    /// The place of a value's type in the names of `gettype` and
    /// `get_debug_type` (`type_functions.rs`).
    TypeNumber = 19,
}

impl CastKind {
    /// The cast PHP gives this name; `None` for one nphp doesn't have.
    pub fn find_kind(cast_name: &str) -> Option<CastKind> {
        match cast_name {
            "int" => Some(CastKind::IntegerNumber),
            "float" => Some(CastKind::FloatNumber),
            "string" => Some(CastKind::TextBytes),
            "bool" => Some(CastKind::BooleanValue),
            "array" => Some(CastKind::ArrayItems),
            _ => None,
        }
    }

    /// The cast of this number, as compiled code gives it.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_cast(cast_number: u8) -> CastKind {
        match cast_number {
            0 => CastKind::IntegerNumber,
            1 => CastKind::FloatNumber,
            2 => CastKind::TextBytes,
            3 => CastKind::BooleanValue,
            4 => CastKind::ArrayItems,
            5 => CastKind::JoinedPart,
            6 => CastKind::OwnKey,
            7 => CastKind::NullTest,
            8 => CastKind::BooleanTest,
            9 => CastKind::IntegerTest,
            10 => CastKind::FloatTest,
            11 => CastKind::TextTest,
            12 => CastKind::ArrayTest,
            13 => CastKind::ObjectTest,
            14 => CastKind::ScalarTest,
            15 => CastKind::ResourceTest,
            16 => CastKind::NumericTest,
            17 => CastKind::CountableTest,
            18 => CastKind::AnyTest,
            _ => CastKind::TypeNumber,
        }
    }

    /// Whether PHP makes a call for it.
    pub fn is_call(self) -> bool {
        matches!(self, CastKind::CountableTest | CastKind::AnyTest)
    }

    /// Whether it says if a value is of a type: it never warns.
    pub const fn is_type_test(self) -> bool {
        self as u8 >= CastKind::NullTest as u8 && self as u8 <= CastKind::AnyTest as u8
    }
}

/// `(int)`, `(float)` or `(bool)` of a value. Of a string, the number it
/// starts with, or 0, with no warning; a float is cut, and one out of the
/// range of whole numbers warns and wraps around 2^64. `None` for a
/// string, which [`format_value`] gives, and for `(array)`
/// ([`crate::array_paths::cast_to_array`]).
pub fn cast_value(
    cast_kind: CastKind,
    value_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Option<ValueView<'static>> {
    let find_number = || match value_view {
        ValueView::TextBytes(text_bytes) => parse_numeric_text(text_bytes).find_number(),
        ValueView::ArrayItems(array_view) => {
            NumberValue::IntegerNumber((array_view.count_elements() != 0).into())
        }
        ValueView::ClosureItem(_) => {
            match cast_kind {
                CastKind::IntegerNumber => {
                    notice_list.add_notice(ValueNotice::ClosureNumber("int"))
                }
                CastKind::FloatNumber => {
                    notice_list.add_notice(ValueNotice::ClosureNumber("float"))
                }
                _ => {}
            }
            NumberValue::IntegerNumber(1)
        }
        _ => convert_to_number(value_view).unwrap_or(NumberValue::IntegerNumber(0)),
    };
    let test_type = ValueView::BooleanValue;
    Some(match cast_kind {
        CastKind::IntegerNumber => ValueView::IntegerNumber(match find_number() {
            NumberValue::IntegerNumber(integer_value) => integer_value,
            NumberValue::FloatNumber(float_value)
                if matches!(value_view, ValueView::TextBytes(_)) =>
            {
                cap_float(float_value)
            }
            NumberValue::FloatNumber(float_value) if is_integer_range(float_value) => {
                float_value as i64
            }
            NumberValue::FloatNumber(float_value) => {
                notice_list.add_notice(ValueNotice::UnrepresentableFloat(float_value));
                wrap_float(float_value)
            }
        }),
        CastKind::FloatNumber => ValueView::FloatNumber(match value_view {
            ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
                TextNumber::NoNumber => 0.0,
                text_number => match text_number.find_number() {
                    // `'-0'` is a float below 0 here.
                    NumberValue::IntegerNumber(0)
                        if text_bytes
                            .iter()
                            .find(|text_byte| !matches!(text_byte, b' ' | 0x09..=0x0D))
                            == Some(&b'-') =>
                    {
                        -0.0
                    }
                    number_value => convert_to_float(number_value),
                },
            },
            _ => convert_to_float(find_number()),
        }),
        CastKind::BooleanValue => ValueView::BooleanValue(test_condition(value_view, notice_list)),
        CastKind::TextBytes | CastKind::ArrayItems | CastKind::OwnKey => return None,
        CastKind::NullTest => test_type(value_view == ValueView::NullValue),
        CastKind::BooleanTest => test_type(matches!(value_view, ValueView::BooleanValue(_))),
        CastKind::IntegerTest => test_type(matches!(value_view, ValueView::IntegerNumber(_))),
        CastKind::FloatTest => test_type(matches!(value_view, ValueView::FloatNumber(_))),
        CastKind::TextTest => test_type(matches!(value_view, ValueView::TextBytes(_))),
        CastKind::AnyTest => test_type(true),
        CastKind::TypeNumber => ValueView::IntegerNumber(value_view.find_type_number()),
        CastKind::ArrayTest | CastKind::CountableTest => {
            test_type(matches!(value_view, ValueView::ArrayItems(_)))
        }
        CastKind::ObjectTest => test_type(matches!(value_view, ValueView::ClosureItem(_))),
        CastKind::ScalarTest => test_type(matches!(
            value_view,
            ValueView::BooleanValue(_)
                | ValueView::IntegerNumber(_)
                | ValueView::FloatNumber(_)
                | ValueView::TextBytes(_)
        )),
        CastKind::ResourceTest => test_type(false),
        CastKind::NumericTest => test_type(match value_view {
            ValueView::IntegerNumber(_) | ValueView::FloatNumber(_) => true,
            ValueView::TextBytes(text_bytes) => {
                matches!(parse_numeric_text(text_bytes), TextNumber::WholeText(_))
            }
            _ => false,
        }),
        CastKind::JoinedPart => match value_view {
            ValueView::IntegerNumber(integer_value) => ValueView::IntegerNumber(integer_value),
            ValueView::BooleanValue(boolean_value) => ValueView::BooleanValue(boolean_value),
            ValueView::FloatNumber(float_value) if !float_value.is_nan() => {
                ValueView::FloatNumber(float_value)
            }
            _ => return None,
        },
    })
}

/// An operand of arithmetic as a number (a string that only starts with
/// one warns); `None` when it can't be one.
fn convert_operand(value_view: ValueView<'_>) -> Option<TextNumber> {
    match value_view {
        ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
            TextNumber::NoNumber => None,
            text_number => Some(text_number),
        },
        _ => convert_to_number(value_view).map(TextNumber::WholeText),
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

impl TextNumber {
    /// The number at the start; 0 for none.
    pub fn find_number(self) -> NumberValue {
        match self {
            TextNumber::WholeText(number_value) | TextNumber::LeadingNumber(number_value) => {
                number_value
            }
            TextNumber::NoNumber => NumberValue::IntegerNumber(0),
        }
    }
}

/// Reads a string as PHP 8 does when it needs a number: white space,
/// a sign, digits with a `.` and an exponent, white space. A whole number
/// that doesn't fit 64 bits is a float.
pub fn parse_numeric_text(text_bytes: &[u8]) -> TextNumber {
    if let Some(number_value) = read_short_number(text_bytes) {
        return TextNumber::WholeText(number_value);
    }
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
    let number_bytes = &text_bytes[number_start..byte_offset];
    let number_value = read_short_number(number_bytes).unwrap_or_else(|| {
        // Only ASCII so far, so this is text.
        let number_text = core::str::from_utf8(number_bytes).unwrap_or("0");
        match number_text.parse::<i64>() {
            Ok(integer_value) if !is_float => NumberValue::IntegerNumber(integer_value),
            _ => NumberValue::FloatNumber(number_text.parse::<f64>().unwrap_or(0.0)),
        }
    });
    while byte_offset < text_bytes.len() && is_space(text_bytes[byte_offset]) {
        byte_offset += 1;
    }
    if byte_offset == text_bytes.len() {
        TextNumber::WholeText(number_value)
    } else {
        TextNumber::LeadingNumber(number_value)
    }
}

/// The powers of ten [`read_short_number`] divides by.
static SHORT_POWERS: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// The number of a string of digits only, or of up to 15 digits with a `.`
/// before, between or after them: most of the numbers in strings. `None` for
/// any other string. Both the
/// digits as a whole number and the power of ten are floats with nothing
/// rounded, so their quotient is the float nearest to the number.
#[inline(always)]
fn read_short_number(text_bytes: &[u8]) -> Option<NumberValue> {
    if text_bytes.is_empty() || text_bytes.len() > 18 {
        return None;
    }
    let mut whole_digits: i64 = 0;
    let mut point_index = None;
    for (byte_index, &text_byte) in text_bytes.iter().enumerate() {
        let digit_value = text_byte.wrapping_sub(b'0');
        if digit_value > 9 {
            if text_byte != b'.' || point_index.is_some() {
                return None;
            }
            point_index = Some(byte_index);
            continue;
        }
        whole_digits = whole_digits * 10 + i64::from(digit_value);
    }
    let Some(point_index) = point_index else {
        return Some(NumberValue::IntegerNumber(whole_digits));
    };
    let fraction_count = text_bytes.len() - point_index - 1;
    // A `.` alone is no number.
    if !(2..=16).contains(&text_bytes.len()) {
        return None;
    }
    let power_value = SHORT_POWERS.get(fraction_count)?;
    Some(NumberValue::FloatNumber(whole_digits as f64 / power_value))
}

/// The whole number of a string of digits only, too few to pass 64 bits:
/// most of the numbers in strings.
#[inline(always)]
pub fn read_digit_text(text_bytes: &[u8]) -> Option<i64> {
    if text_bytes.is_empty() || text_bytes.len() > 18 {
        return None;
    }
    let mut integer_value = 0;
    for text_byte in text_bytes {
        let digit_value = text_byte.wrapping_sub(b'0');
        if digit_value > 9 {
            return None;
        }
        integer_value = integer_value * 10 + i64::from(digit_value);
    }
    Some(integer_value)
}

/// The whole number a string starts with, when it starts with 1 to 18
/// digits, a minus before them or not, and nothing that would make it a
/// float.
#[inline(always)]
pub fn read_first_digits(text_bytes: &[u8]) -> Option<i64> {
    let is_negative = text_bytes.first() == Some(&b'-');
    let digit_bytes = &text_bytes[usize::from(is_negative)..];
    let whole_number = match read_digit_group(digit_bytes) {
        Some(whole_number) => whole_number,
        None => read_plain_digits(digit_bytes)?,
    };
    Some(if is_negative {
        -whole_number
    } else {
        whole_number
    })
}

/// The whole number 4 to 8 digits are, worked out for all of them at once;
/// `None` for fewer or more bytes, or when one is no digit.
#[inline(always)]
fn read_digit_group(text_bytes: &[u8]) -> Option<i64> {
    const EACH_BYTE: u64 = 0x0101_0101_0101_0101;
    let byte_count = text_bytes.len();
    if byte_count > 8 {
        return None;
    }
    let first_half = u64::from(u32::from_le_bytes(*text_bytes.first_chunk()?));
    let last_half = u64::from(u32::from_le_bytes(*text_bytes.last_chunk()?));
    let digit_word = first_half | last_half << (8 * (byte_count - 4));
    // The last digit is the highest byte, with zeros before the first one.
    let digit_values = (digit_word ^ (EACH_BYTE * u64::from(b'0'))) << (8 * (8 - byte_count));
    if (digit_values.wrapping_add(EACH_BYTE * (0x80 - 10)) | digit_values) & (EACH_BYTE << 7) != 0 {
        return None;
    }
    // Two digits to a number below 100, two of those to one below 10,000.
    let digit_pairs = (digit_values * 10 + (digit_values >> 8)) & 0x00FF_00FF_00FF_00FF;
    let digit_fours = (digit_pairs * 100 + (digit_pairs >> 16)) & 0x0000_FFFF_0000_FFFF;
    Some(((digit_fours * 10_000 + (digit_fours >> 32)) & 0xFFFF_FFFF) as i64)
}

/// [`read_first_digits`] of what is after the sign.
#[inline(always)]
fn read_plain_digits(text_bytes: &[u8]) -> Option<i64> {
    let mut whole_number = 0;
    for (byte_index, &text_byte) in text_bytes.iter().enumerate() {
        if !text_byte.is_ascii_digit() {
            // A point with no digit and no exponent after it adds nothing.
            let is_float = match text_byte {
                b'.' => text_bytes
                    .get(byte_index + 1)
                    .is_some_and(|next_byte| matches!(next_byte, b'0'..=b'9' | b'e' | b'E')),
                _ => matches!(text_byte, b'e' | b'E'),
            };
            return (byte_index > 0 && !is_float).then_some(whole_number);
        }
        if byte_index == 18 {
            return None;
        }
        whole_number = whole_number * 10 + i64::from(text_byte - b'0');
    }
    (!text_bytes.is_empty()).then_some(whole_number)
}

/// Whether PHP works `left <operator> right` out byte by byte, giving a
/// string: `&`, `|` and `^` on two strings, `~` on a string (epic 17,
/// story 2). [`combine_text_bytes`] does it.
pub fn is_text_operation(
    arithmetic_operator: ArithmeticOperator,
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
) -> bool {
    match arithmetic_operator {
        ArithmeticOperator::BitNotOperator => matches!(left_view, ValueView::TextBytes(_)),
        ArithmeticOperator::BitAndOperator
        | ArithmeticOperator::BitOrOperator
        | ArithmeticOperator::BitXorOperator => matches!(
            (left_view, right_view),
            (ValueView::TextBytes(_), ValueView::TextBytes(_))
        ),
        _ => false,
    }
}

/// The length of the string an operation of [`is_text_operation`] gives:
/// `|` the longer side's, `~` its value's, `&` and `^` the shorter side's.
pub fn measure_text_operation(
    arithmetic_operator: ArithmeticOperator,
    left_length: usize,
    right_length: usize,
) -> usize {
    match arithmetic_operator {
        ArithmeticOperator::BitNotOperator => left_length,
        ArithmeticOperator::BitOrOperator => left_length.max(right_length),
        _ => left_length.min(right_length),
    }
}

/// Writes the string of an operation of [`is_text_operation`] into
/// `result_bytes`, which is [`measure_text_operation`] long: `|` keeps
/// the longer side's last bytes as they are.
pub fn combine_text_bytes(
    arithmetic_operator: ArithmeticOperator,
    left_bytes: &[u8],
    right_bytes: &[u8],
    result_bytes: &mut [u8],
) {
    for (byte_index, result_byte) in result_bytes.iter_mut().enumerate() {
        let left_byte = left_bytes.get(byte_index).copied().unwrap_or(0);
        let right_byte = right_bytes.get(byte_index).copied().unwrap_or(0);
        *result_byte = match arithmetic_operator {
            ArithmeticOperator::BitNotOperator => !left_byte,
            ArithmeticOperator::BitAndOperator => left_byte & right_byte,
            ArithmeticOperator::BitXorOperator => left_byte ^ right_byte,
            _ => left_byte | right_byte,
        };
    }
}

/// PHP's constants of mathematics (`M_PI`), as the bits of their floats.
const MATH_CONSTANT_ITEMS: [(&[u8], u64); 17] = [
    (b"M_E", 0x4005_bf0a_8b14_5769),
    (b"M_LOG2E", 0x3ff7_1547_652b_82fe),
    (b"M_LOG10E", 0x3fdb_cb7b_1526_e50e),
    (b"M_LN2", 0x3fe6_2e42_fefa_39ef),
    (b"M_LN10", 0x4002_6bb1_bbb5_5516),
    (b"M_PI", 0x4009_21fb_5444_2d18),
    (b"M_PI_2", 0x3ff9_21fb_5444_2d18),
    (b"M_PI_4", 0x3fe9_21fb_5444_2d18),
    (b"M_1_PI", 0x3fd4_5f30_6dc9_c883),
    (b"M_2_PI", 0x3fe4_5f30_6dc9_c883),
    (b"M_SQRTPI", 0x3ffc_5bf8_91b4_ef6b),
    (b"M_2_SQRTPI", 0x3ff2_0dd7_5042_9b6d),
    (b"M_LNPI", 0x3ff2_50d0_48e7_a1bd),
    (b"M_EULER", 0x3fe2_788c_fc6f_b619),
    (b"M_SQRT2", 0x3ff6_a09e_667f_3bcd),
    (b"M_SQRT1_2", 0x3fe6_a09e_667f_3bcd),
    (b"M_SQRT3", 0x3ffb_b67a_e858_4caa),
];

/// PHP's own constants that nphp has, but for those of
/// [`MATH_CONSTANT_ITEMS`]. A table takes a tenth of the code that comparing
/// with each name in turn does.
const NUMBER_CONSTANT_ITEMS: &[(&[u8], ValueView<'static>)] = &[
    (b"PHP_INT_MAX", ValueView::IntegerNumber(i64::MAX)),
    (b"PHP_INT_MIN", ValueView::IntegerNumber(i64::MIN)),
    (b"PHP_FLOAT_EPSILON", ValueView::FloatNumber(f64::EPSILON)),
    (b"PHP_FLOAT_MAX", ValueView::FloatNumber(f64::MAX)),
    (b"PHP_FLOAT_MIN", ValueView::FloatNumber(f64::MIN_POSITIVE)),
    (b"PHP_FLOAT_DIG", ValueView::IntegerNumber(15)),
    (b"NAN", ValueView::FloatNumber(f64::NAN)),
    (b"INF", ValueView::FloatNumber(f64::INFINITY)),
    (b"PHP_EOL", ValueView::TextBytes(b"\n")),
    (b"PHP_ROUND_HALF_UP", ValueView::IntegerNumber(1)),
    (b"PHP_ROUND_HALF_DOWN", ValueView::IntegerNumber(2)),
    (b"PHP_ROUND_HALF_EVEN", ValueView::IntegerNumber(3)),
    (b"PHP_ROUND_HALF_ODD", ValueView::IntegerNumber(4)),
    (b"MT_RAND_MT19937", ValueView::IntegerNumber(0)),
    (b"STR_PAD_LEFT", ValueView::IntegerNumber(0)),
    (b"STR_PAD_RIGHT", ValueView::IntegerNumber(1)),
    (b"STR_PAD_BOTH", ValueView::IntegerNumber(2)),
    (b"COUNT_NORMAL", ValueView::IntegerNumber(0)),
    (b"COUNT_RECURSIVE", ValueView::IntegerNumber(1)),
    (b"EXTR_OVERWRITE", ValueView::IntegerNumber(0)),
    (b"EXTR_SKIP", ValueView::IntegerNumber(1)),
    (b"EXTR_PREFIX_SAME", ValueView::IntegerNumber(2)),
    (b"EXTR_PREFIX_ALL", ValueView::IntegerNumber(3)),
    (b"EXTR_PREFIX_INVALID", ValueView::IntegerNumber(4)),
    (b"EXTR_PREFIX_IF_EXISTS", ValueView::IntegerNumber(5)),
    (b"EXTR_IF_EXISTS", ValueView::IntegerNumber(6)),
    (b"EXTR_REFS", ValueView::IntegerNumber(256)),
    (b"CASE_LOWER", ValueView::IntegerNumber(0)),
    (b"CASE_UPPER", ValueView::IntegerNumber(1)),
    (b"SORT_REGULAR", ValueView::IntegerNumber(0)),
    (b"SORT_NUMERIC", ValueView::IntegerNumber(1)),
    (b"SORT_STRING", ValueView::IntegerNumber(2)),
    (b"SORT_LOCALE_STRING", ValueView::IntegerNumber(5)),
    (b"SORT_NATURAL", ValueView::IntegerNumber(6)),
    (b"SORT_FLAG_CASE", ValueView::IntegerNumber(8)),
];

/// One of PHP's own constants of numbers that nphp has (epic 17, story 2;
/// `M_...` and those of `round` and `mt_srand` with epic 20, story 6), by
/// its name, which is written as PHP writes it.
pub fn find_number_constant(constant_name: &[u8]) -> Option<ValueView<'static>> {
    if constant_name.starts_with(b"M_") {
        let (_, float_bits) = MATH_CONSTANT_ITEMS
            .iter()
            .find(|(math_name, _)| *math_name == constant_name)?;
        return Some(ValueView::FloatNumber(f64::from_bits(*float_bits)));
    }
    NUMBER_CONSTANT_ITEMS
        .iter()
        .find(|(listed_name, _)| *listed_name == constant_name)
        .map(|(_, constant_value)| *constant_value)
}

/// `left ** right` on two whole numbers, as PHP works it out
/// (`pow_function_base`): by squaring, until a product doesn't fit 64
/// bits, then as a float from there.
fn raise_integer(base_value: i64, exponent_value: i64, notice_list: &NoticeList) -> NumberValue {
    use NumberValue::{FloatNumber, IntegerNumber};
    if exponent_value < 0 {
        if base_value == 0 {
            notice_list.add_notice(ValueNotice::ZeroNegativePower);
        }
        return FloatNumber(float_power::raise_power(
            base_value as f64,
            exponent_value as f64,
        ));
    }
    if exponent_value == 0 {
        return IntegerNumber(1);
    }
    if base_value == 0 {
        return IntegerNumber(0);
    }
    let (mut result_value, mut square_value, mut left_count) = (1_i64, base_value, exponent_value);
    while left_count >= 1 {
        if left_count % 2 != 0 {
            left_count -= 1;
            match result_value.checked_mul(square_value) {
                Some(product_value) => result_value = product_value,
                None => {
                    let product_float = result_value as f64 * square_value as f64;
                    return FloatNumber(
                        product_float
                            * float_power::raise_power(square_value as f64, left_count as f64),
                    );
                }
            }
        } else {
            left_count /= 2;
            match square_value.checked_mul(square_value) {
                Some(product_value) => square_value = product_value,
                None => {
                    let product_float = square_value as f64 * square_value as f64;
                    return FloatNumber(
                        result_value as f64
                            * float_power::raise_power(product_float, left_count as f64),
                    );
                }
            }
        }
    }
    IntegerNumber(result_value)
}

/// `left << right` or `left >> right`, as PHP works it out: a shift by
/// 64 or more gives 0 (or -1, for `>>` of a number below 0), and a shift
/// by a number below 0 stops the script.
fn shift_integer(
    arithmetic_operator: ArithmeticOperator,
    left_integer: i64,
    shift_count: i64,
) -> Result<i64, OperationFailure> {
    if shift_count < 0 {
        return Err(OperationFailure::NegativeShift);
    }
    let is_left = arithmetic_operator == ArithmeticOperator::ShiftLeftOperator;
    Ok(match (is_left, shift_count >= 64) {
        (true, true) => 0,
        (true, false) => left_integer << shift_count,
        (false, true) => {
            if left_integer < 0 {
                -1
            } else {
                0
            }
        }
        (false, false) => left_integer >> shift_count,
    })
}

/// `left ** right` when it is a whole number of 64 bits; `None` for a
/// power below 0, and for a product past them, which is a float.
#[inline(never)]
pub fn raise_whole_number(left_number: i64, right_number: i64) -> Option<i64> {
    let mut left_power = u32::try_from(right_number).ok()?;
    // The powers scripts write most: of 2, squares and cubes.
    if left_number == 2 {
        return (left_power < 63).then(|| 1 << left_power);
    }
    if left_power == 2 || left_power == 3 {
        let square_number = left_number.checked_mul(left_number)?;
        return if left_power == 2 {
            Some(square_number)
        } else {
            square_number.checked_mul(left_number)
        };
    }
    let (mut base_number, mut power_product) = (left_number, 1i64);
    while left_power > 0 {
        if left_power & 1 == 1 {
            power_product = power_product.checked_mul(base_number)?;
        }
        left_power >>= 1;
        if left_power > 0 {
            base_number = base_number.checked_mul(base_number)?;
        }
    }
    Some(power_product)
}

/// `left <operator> right` on two numbers.
pub fn compute_numbers(
    arithmetic_operator: ArithmeticOperator,
    left_number: NumberValue,
    right_number: NumberValue,
    notice_list: &NoticeList,
) -> Result<NumberValue, OperationFailure> {
    use NumberValue::{FloatNumber, IntegerNumber};
    match arithmetic_operator {
        ArithmeticOperator::PowerOperator => Ok(match (left_number, right_number) {
            (IntegerNumber(base_value), IntegerNumber(exponent_value)) => {
                raise_integer(base_value, exponent_value, notice_list)
            }
            _ => {
                let (base_float, exponent_float) = (
                    convert_to_float(left_number),
                    convert_to_float(right_number),
                );
                if base_float == 0.0 && exponent_float < 0.0 {
                    notice_list.add_notice(ValueNotice::ZeroNegativePower);
                }
                FloatNumber(float_power::raise_power(base_float, exponent_float))
            }
        }),
        ArithmeticOperator::BitAndOperator
        | ArithmeticOperator::BitOrOperator
        | ArithmeticOperator::BitXorOperator
        | ArithmeticOperator::ShiftLeftOperator
        | ArithmeticOperator::ShiftRightOperator => {
            let left_integer = convert_for_modulo(left_number, notice_list);
            let right_integer = convert_for_modulo(right_number, notice_list);
            Ok(IntegerNumber(match arithmetic_operator {
                ArithmeticOperator::BitAndOperator => left_integer & right_integer,
                ArithmeticOperator::BitOrOperator => left_integer | right_integer,
                ArithmeticOperator::BitXorOperator => left_integer ^ right_integer,
                _ => shift_integer(arithmetic_operator, left_integer, right_integer)?,
            }))
        }
        ArithmeticOperator::OrderOperator | ArithmeticOperator::LogicXorOperator => {
            compute_arithmetic(
                arithmetic_operator,
                view_number(left_number),
                view_number(right_number),
                notice_list,
            )
        }
        ArithmeticOperator::BitNotOperator => {
            Ok(IntegerNumber(!convert_for_modulo(left_number, notice_list)))
        }
        ArithmeticOperator::ModuloOperator => {
            let left_integer = convert_for_modulo(left_number, notice_list);
            let right_integer = convert_for_modulo(right_number, notice_list);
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

/// What `++` or `--` makes of a value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepOutcome {
    /// A number.
    SteppedNumber(NumberValue),
    /// The value stays as it is (`null--`, a boolean, `'abc'--`).
    KeptValue,
    /// A string that is not a number, `++`: the next string, as
    /// [`increment_text`] makes it.
    IncrementedText,
    /// A closure, which PHP refuses ([`OperationFailure::ClosureStep`]).
    RefusedClosure,
    /// An array, which PHP refuses ([`OperationFailure::ArrayStep`]).
    RefusedArray,
}

/// `$name++` or `$name--`, as PHP 8.5 does it, with its warnings in
/// `notice_list`.
pub fn step_value(
    step_direction: StepDirection,
    value_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> StepOutcome {
    let step_amount = match step_direction {
        StepDirection::StepUp => 1,
        StepDirection::StepDown => -1,
    };
    match value_view {
        ValueView::IntegerNumber(integer_value) => {
            StepOutcome::SteppedNumber(match integer_value.checked_add(step_amount) {
                Some(stepped_value) => NumberValue::IntegerNumber(stepped_value),
                None => NumberValue::FloatNumber(integer_value as f64 + step_amount as f64),
            })
        }
        ValueView::FloatNumber(float_value) => {
            StepOutcome::SteppedNumber(NumberValue::FloatNumber(float_value + step_amount as f64))
        }
        // A numeric string steps as its number (`'5'++` is 6).
        ValueView::TextBytes(text_bytes)
            if let TextNumber::WholeText(number_value) = parse_numeric_text(text_bytes) =>
        {
            step_value(step_direction, view_number(number_value), notice_list)
        }
        ValueView::TextBytes(b"") if step_direction == StepDirection::StepDown => {
            notice_list.add_notice(ValueNotice::EmptyDecrement);
            StepOutcome::SteppedNumber(NumberValue::IntegerNumber(-1))
        }
        ValueView::TextBytes(_) if step_direction == StepDirection::StepDown => {
            notice_list.add_notice(ValueNotice::TextDecrement);
            StepOutcome::KeptValue
        }
        ValueView::TextBytes(_) => {
            notice_list.add_notice(ValueNotice::TextIncrement);
            StepOutcome::IncrementedText
        }
        ValueView::ArrayItems(_) => StepOutcome::RefusedArray,
        ValueView::ClosureItem(_) => StepOutcome::RefusedClosure,
        // PHP makes `null` 1 on `++`; `null--` only warns, and stays null.
        ValueView::NullValue if step_direction == StepDirection::StepUp => {
            StepOutcome::SteppedNumber(NumberValue::IntegerNumber(1))
        }
        ValueView::NullValue | ValueView::BooleanValue(_) => {
            notice_list.add_notice(ValueNotice::StepNoEffect(
                step_direction,
                find_type_name(value_view),
            ));
            StepOutcome::KeptValue
        }
    }
}

/// `++` on a string that is not a number, as Perl does it (PHP's
/// `increment_string`): the last letter or digit goes up, `z`, `Z` and
/// `9` carry to the one before, and a carry past the first adds `a`,
/// `A` or `1` before it; anything else stops the carry. The empty
/// string gives `1`. Writes the new string in `next_bytes`, which has
/// room for one byte more than `text_bytes`, and gives its length.
pub fn increment_text(text_bytes: &[u8], next_bytes: &mut [u8]) -> usize {
    if text_bytes.is_empty() {
        next_bytes[0] = b'1';
        return 1;
    }
    let text_length = text_bytes.len();
    next_bytes[1..=text_length].copy_from_slice(text_bytes);
    let mut byte_offset = text_length;
    loop {
        let text_byte = next_bytes[byte_offset];
        let (wrapped_byte, carry_byte) = match text_byte {
            b'z' => (b'a', b'a'),
            b'Z' => (b'A', b'A'),
            b'9' => (b'0', b'1'),
            b'a'..=b'y' | b'A'..=b'Y' | b'0'..=b'8' => {
                next_bytes[byte_offset] = text_byte + 1;
                break;
            }
            _ => break,
        };
        next_bytes[byte_offset] = wrapped_byte;
        if byte_offset == 1 {
            // A carry past the first byte: one more before it.
            next_bytes[0] = carry_byte;
            return text_length + 1;
        }
        byte_offset -= 1;
    }
    next_bytes.copy_within(1..=text_length, 0);
    text_length
}

/// A value given to a function's parameter of type `int` (`rand()`), by
/// PHP's rules for a script that doesn't declare `strict_types`: a whole
/// number, a float or numeric string that fits (one with a fraction is
/// cut, with a deprecation), `true` or `false`, or `null` (0, with a
/// deprecation). Anything else is a TypeError.
pub fn convert_to_integer_argument(
    argument_spot: ArgumentSpot,
    value_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<i64, OperationFailure> {
    if let ValueView::IntegerNumber(integer_value) = value_view {
        return Ok(integer_value);
    }
    match value_view {
        ValueView::NullValue => {
            notice_list.add_notice(ValueNotice::NullArgument(argument_spot, "int"));
            Ok(0)
        }
        ValueView::BooleanValue(boolean_value) => Ok(i64::from(boolean_value)),
        ValueView::IntegerNumber(integer_value) => Ok(integer_value),
        ValueView::FloatNumber(float_value) => {
            if !is_integer_range(float_value) {
                return Err(refuse_argument(argument_spot, value_view));
            }
            if float_value as i64 as f64 != float_value {
                notice_list.add_notice(ValueNotice::LossyFloat(float_value));
            }
            Ok(float_value as i64)
        }
        ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
            TextNumber::WholeText(NumberValue::IntegerNumber(integer_value)) => Ok(integer_value),
            TextNumber::WholeText(NumberValue::FloatNumber(float_value))
                if is_integer_range(float_value) =>
            {
                if float_value as i64 as f64 != float_value {
                    notice_list.add_notice(ValueNotice::LossyFloatText(ShortText::create_text(
                        text_bytes,
                    )));
                }
                Ok(float_value as i64)
            }
            _ => Err(refuse_argument(argument_spot, value_view)),
        },
        ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => {
            Err(refuse_argument(argument_spot, value_view))
        }
    }
}

/// The TypeError for a value that a parameter of type `int` doesn't take.
#[cold]
#[inline(never)]
fn refuse_argument(argument_spot: ArgumentSpot, value_view: ValueView<'_>) -> OperationFailure {
    OperationFailure::UnsupportedArgument(
        argument_spot,
        // `error_reporting` takes `null` too.
        if argument_spot.function_name == "error_reporting" {
            "?int"
        } else {
            "int"
        },
        find_type_name(value_view),
    )
}

/// Whether a float is in the range of whole numbers: -2^63 <= value <
/// 2^63 (so not NAN or INF either).
pub fn is_integer_range(float_value: f64) -> bool {
    (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&float_value)
}

/// The first bytes of a string, kept in a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortText {
    text_bytes: [u8; SHORT_TEXT_SIZE],
    text_length: u8,
}

/// How many bytes of a string a [`ShortText`] keeps.
pub const SHORT_TEXT_SIZE: usize = 48;

impl ShortText {
    pub fn create_text(text_bytes: &[u8]) -> ShortText {
        let text_length = text_bytes.len().min(SHORT_TEXT_SIZE);
        let mut short_text = ShortText {
            text_bytes: [0; SHORT_TEXT_SIZE],
            text_length: text_length as u8,
        };
        short_text.text_bytes[..text_length].copy_from_slice(&text_bytes[..text_length]);
        short_text
    }

    pub fn find_bytes(&self) -> &[u8] {
        &self.text_bytes[..usize::from(self.text_length)]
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
        ValueView::ArrayItems(array_view) => array_view.count_elements() != 0,
        ValueView::ClosureItem(_) => true,
    }
}

/// A value used as a condition, or with `!`, `&&` or `||`: as
/// [`convert_to_boolean`], but NAN warns (and is true).
pub fn test_condition(value_view: ValueView<'_>, notice_list: &NoticeList) -> bool {
    if let ValueView::FloatNumber(float_value) = value_view
        && float_value.is_nan()
    {
        notice_list.add_notice(ValueNotice::NotNumberCondition);
    }
    convert_to_boolean(value_view)
}

/// `<=>` on two strings: as numbers when both are numbers, byte by byte
/// when not.
#[inline(always)]
pub fn compare_text_order(left_bytes: &[u8], right_bytes: &[u8]) -> i8 {
    if is_word_text(left_bytes) || is_word_text(right_bytes) {
        return order_bytes(left_bytes, right_bytes) as i8;
    }
    if let (Some(left_integer), Some(right_integer)) =
        (read_digit_text(left_bytes), read_digit_text(right_bytes))
    {
        return compare_ordered(left_integer, right_integer);
    }
    match (
        parse_numeric_text(left_bytes),
        parse_numeric_text(right_bytes),
    ) {
        (TextNumber::WholeText(left_number), TextNumber::WholeText(right_number)) => {
            compare_number_texts((left_bytes, left_number), (right_bytes, right_number))
        }
        _ => left_bytes.cmp(right_bytes) as i8,
    }
}

/// PHP 8's comparison of two values (`zend_compare`): below 0 when
/// `left < right`, 0 when they are equal (`==`), above 0 otherwise, and
/// also when a float is NAN (so `<`, `==` and `>` are all false).
pub fn compare_loosely(left_view: ValueView<'_>, right_view: ValueView<'_>) -> i8 {
    use ValueView::{
        ArrayItems, BooleanValue, ClosureItem, FloatNumber, IntegerNumber, NullValue, TextBytes,
    };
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
        // A whole number against a string of digits, as `5 == '5'`: two
        // whole numbers, with no step through the general rules below.
        (IntegerNumber(left_integer), TextBytes(right_bytes))
            if let Some(right_integer) = read_digit_text(right_bytes) =>
        {
            compare_ordered(left_integer, right_integer)
        }
        (TextBytes(left_bytes), IntegerNumber(right_integer))
            if let Some(left_integer) = read_digit_text(left_bytes) =>
        {
            compare_ordered(left_integer, right_integer)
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
            compare_text_order(left_bytes, right_bytes)
        }
        (ArrayItems(left_array), ArrayItems(right_array)) => {
            compare_arrays(left_array, right_array, false)
        }
        // Two closures have no order; a closure is above an array and a
        // string, and 1 beside a number.
        (ClosureItem(left_closure), ClosureItem(right_closure)) => {
            i8::from(!left_closure.is_equal_closure(right_closure))
        }
        (ClosureItem(_), IntegerNumber(_) | FloatNumber(_)) => {
            compare_loosely(IntegerNumber(1), right_view)
        }
        (IntegerNumber(_) | FloatNumber(_), ClosureItem(_)) => {
            compare_loosely(left_view, IntegerNumber(1))
        }
        (ClosureItem(_), _) => 1,
        (_, ClosureItem(_)) => -1,
        // An array is above anything that is none.
        (ArrayItems(_), _) => 1,
        (_, ArrayItems(_)) => -1,
        // A number against a string: as numbers when the string is one,
        // as the number's text against the string when not.
        // NAN is not comparable to a string either way.
        (TextBytes(_), FloatNumber(right_float)) if right_float.is_nan() => 1,
        (FloatNumber(left_float), TextBytes(_)) if left_float.is_nan() => 1,
        (TextBytes(left_bytes), _) => -compare_number_to_text(right_view, left_bytes),
        (_, TextBytes(right_bytes)) => compare_number_to_text(left_view, right_bytes),
    }
}

/// Two arrays as PHP compares them. In order (`===`): 0 when they have the
/// same keys in the same order, with identical values. If not: the one
/// with fewer elements is below; then the first element of the left one
/// that differs from the right one's of its key tells, and a key the right
/// one doesn't have makes it above. Never deeper on the stack for arrays
/// inside arrays, however many.
#[inline(never)]
fn compare_arrays(left_array: ArrayView<'_>, right_array: ArrayView<'_>, in_order: bool) -> i8 {
    let compare_counts = |left_view: ArrayView<'_>, right_view: ArrayView<'_>| {
        compare_ordered(left_view.count_elements(), right_view.count_elements())
    };
    if left_array == right_array {
        return 0;
    }
    let count_order = compare_counts(left_array, right_array);
    if count_order != 0 {
        return count_order;
    }
    if let Some(list_order) = compare_whole_lists(left_array, right_array, in_order) {
        return list_order;
    }
    let mut walk_stack = WalkStack::create_stack(WalkedPair::create_pair(left_array, right_array));
    while let Some(walked_pair) = walk_stack.find_last() {
        let (left_view, right_view) = (walked_pair.left_view, walked_pair.right_view);
        let Some(left_place) = left_view.find_next_place(walked_pair.place_index) else {
            walk_stack.leave_pair();
            continue;
        };
        walked_pair.place_index = left_place + 1;
        let left_key = left_view.find_place_key(left_place);
        let right_place = if in_order {
            // As many elements in both: there is one.
            let right_place = right_view.find_next_place(walked_pair.right_place);
            walked_pair.right_place = right_place.map_or(0, |right_place| right_place + 1);
            right_place.filter(|&right_place| right_view.find_place_key(right_place) == left_key)
        } else {
            right_view.find_key_place(left_key)
        };
        let (Some(left_item), Some(right_item)) = (
            left_view.find_place_value(left_place),
            right_place.and_then(|right_place| right_view.find_place_value(right_place)),
        ) else {
            return 1;
        };
        let value_order = match (left_item.view_value(), right_item.view_value()) {
            (ValueView::ArrayItems(left_inner), ValueView::ArrayItems(right_inner)) => {
                if left_inner == right_inner {
                    continue;
                }
                let count_order = compare_counts(left_inner, right_inner);
                // PHP stops with an error at an array it is in already.
                if count_order == 0
                    && !walk_stack.is_inside(left_inner)
                    && walk_stack.push_pair(WalkedPair::create_pair(left_inner, right_inner))
                {
                    continue;
                }
                if count_order == 0 { 1 } else { count_order }
            }
            (left_item, right_item) if in_order => i8::from(!is_identical(left_item, right_item)),
            (left_item, right_item) => compare_loosely(left_item, right_item),
        };
        if value_order != 0 {
            return value_order;
        }
    }
    0
}

/// How many places of two lists [`compare_whole_lists`] looks at before
/// it asks whether one of them differs.
const COMPARED_RUN_LENGTH: usize = 8;

/// [`compare_arrays`] for two lists of as many elements with none taken
/// out, so that each has the keys of the other in its order: place by
/// place, with no key looked for. `None`, with nothing told, where both
/// have an array at a place: the caller walks those.
///
/// Whole numbers are compared [`COMPARED_RUN_LENGTH`] places at a time,
/// with no jump on what they are: where two lists first differ is for
/// the data to say, and a processor that guesses it wrong loses more
/// than the few places it would not have read.
#[inline(always)]
fn compare_whole_lists(
    left_array: ArrayView<'_>,
    right_array: ArrayView<'_>,
    in_order: bool,
) -> Option<i8> {
    let (left_items, right_items) = (
        left_array.read_list_items()?,
        right_array.read_list_items()?,
    );
    if left_items.len() != left_array.count_elements()
        || right_items.len() != right_array.count_elements()
        || left_items.len() != right_items.len()
    {
        return None;
    }
    let mut first_place = 0;
    for (left_run, right_run) in left_items
        .chunks(COMPARED_RUN_LENGTH)
        .zip(right_items.chunks(COMPARED_RUN_LENGTH))
    {
        // From the last place of the run to its first, so that the first
        // place that differs is the one kept.
        let mut unequal_place = usize::MAX;
        let mut is_whole_run = true;
        for (place_index, (left_item, right_item)) in
            left_run.iter().zip(right_run).enumerate().rev()
        {
            let (Some(left_number), Some(right_number)) =
                (left_item.read_whole(), right_item.read_whole())
            else {
                is_whole_run = false;
                break;
            };
            unequal_place = core::hint::select_unpredictable(
                left_number != right_number,
                place_index,
                unequal_place,
            );
        }
        if !is_whole_run {
            break;
        }
        if let (Some(left_number), Some(right_number)) = (
            left_run
                .get(unequal_place)
                .and_then(|left_item| left_item.read_whole()),
            right_run
                .get(unequal_place)
                .and_then(|right_item| right_item.read_whole()),
        ) {
            return Some(if in_order {
                1
            } else {
                i8::from(left_number > right_number) - i8::from(left_number < right_number)
            });
        }
        first_place += left_run.len();
    }
    // From the first run that has something else than whole numbers.
    for (left_item, right_item) in left_items[first_place..]
        .iter()
        .zip(&right_items[first_place..])
    {
        let value_order = match (left_item.view_value(), right_item.view_value()) {
            (ValueView::ArrayItems(_), ValueView::ArrayItems(_)) => return None,
            (left_view, right_view) if in_order => i8::from(!is_identical(left_view, right_view)),
            (left_view, right_view) => compare_loosely(left_view, right_view),
        };
        if value_order != 0 {
            return Some(value_order);
        }
    }
    Some(0)
}

/// Two strings that are numbers, as numbers; byte by byte when they are
/// the same float only because both are too large for what it can tell
/// apart.
fn compare_number_texts(
    (left_bytes, left_number): (&[u8], NumberValue),
    (right_bytes, right_number): (&[u8], NumberValue),
) -> i8 {
    let left_side = find_overflow_side(left_bytes, left_number);
    let right_side = find_overflow_side(right_bytes, right_number);
    match (left_number, right_number) {
        (NumberValue::FloatNumber(left_float), NumberValue::FloatNumber(right_float))
            if left_float == right_float
                && (left_float.is_infinite() || (left_side != 0 && left_side == right_side)) =>
        {
            left_bytes.cmp(right_bytes) as i8
        }
        (NumberValue::IntegerNumber(_), NumberValue::FloatNumber(_)) if right_side != 0 => {
            -right_side
        }
        (NumberValue::FloatNumber(_), NumberValue::IntegerNumber(_)) if left_side != 0 => left_side,
        _ => compare_loosely(view_number(left_number), view_number(right_number)),
    }
}

/// For a string that is a float because it has more digits than a whole
/// number: 1 when it is above them, -1 when below; else 0. With 20 digits
/// or more before its `.` or its `e`, it is one of these whatever comes
/// after them; with 19, only when nothing does.
fn find_overflow_side(text_bytes: &[u8], text_number: NumberValue) -> i8 {
    let NumberValue::FloatNumber(float_value) = text_number else {
        return 0;
    };
    let mut is_whole = true;
    let mut digit_count = 0;
    for text_byte in text_bytes {
        match text_byte {
            b'.' | b'e' | b'E' => {
                is_whole = false;
                break;
            }
            b'0' if digit_count == 0 => {}
            b'0'..=b'9' => digit_count += 1,
            _ => {}
        }
    }
    if !is_whole && digit_count < 20 {
        0
    } else if float_value < 0.0 {
        -1
    } else {
        1
    }
}

/// A whole number or a float against a string.
fn compare_number_to_text(number_view: ValueView<'_>, text_bytes: &[u8]) -> i8 {
    if let TextNumber::WholeText(text_number) = parse_numeric_text(text_bytes) {
        return compare_loosely(number_view, view_number(text_number));
    }
    let mut value_buffer = ValueBuffer::default();
    // Not NAN, so it has a text, and no notice.
    let number_text = format_value(number_view, &mut value_buffer, &NoticeList::default());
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
        ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => None,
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
/// `null`. NAN is `NAN`, and warns.
pub fn format_value<'value>(
    value_view: ValueView<'value>,
    value_buffer: &'value mut ValueBuffer,
    notice_list: &NoticeList,
) -> &'value [u8] {
    match value_view {
        ValueView::IntegerNumber(integer_value) => {
            let integer_buffer: &mut IntegerBuffer =
                (&mut value_buffer[..20]).try_into().expect("20 bytes");
            format_integer(integer_value, integer_buffer)
        }
        ValueView::FloatNumber(float_value) => match format_float(float_value, value_buffer) {
            Ok(float_text) => float_text,
            Err(()) => {
                notice_list.add_notice(ValueNotice::NotNumberText);
                b"NAN"
            }
        },
        ValueView::BooleanValue(true) => b"1",
        ValueView::NullValue | ValueView::BooleanValue(false) => b"",
        ValueView::TextBytes(text_bytes) => text_bytes,
        ValueView::ArrayItems(_) => {
            notice_list.add_notice(ValueNotice::ArrayText);
            b"Array"
        }
        ValueView::ClosureItem(_) => {
            notice_list.add_notice(ValueNotice::ClosureText);
            b""
        }
    }
}

fn convert_to_float(number_value: NumberValue) -> f64 {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => float_power::convert_whole(integer_value),
        NumberValue::FloatNumber(float_value) => float_value,
    }
}

impl ValueView<'_> {
    /// [`CastKind::TypeNumber`]: compiler mode's tag of the value.
    #[inline(always)]
    pub fn find_type_number(self) -> i64 {
        match self {
            ValueView::NullValue => 1,
            ValueView::BooleanValue(is_true) => 2 + i64::from(is_true),
            ValueView::IntegerNumber(_) => 4,
            ValueView::FloatNumber(_) => 5,
            ValueView::TextBytes(_) => 6,
            ValueView::ArrayItems(_) => 7,
            ValueView::ClosureItem(_) => 9,
        }
    }
}

impl From<NumberValue> for ValueView<'_> {
    fn from(number_value: NumberValue) -> Self {
        match number_value {
            NumberValue::IntegerNumber(whole_number) => ValueView::IntegerNumber(whole_number),
            NumberValue::FloatNumber(float_value) => ValueView::FloatNumber(float_value),
        }
    }
}

/// A number used with `%`, as a whole number: a float is cut (one with a
/// fraction is deprecated), and one out of the range of whole numbers
/// warns and wraps around 2^64, as PHP's `zend_dval_to_lval` (NAN and
/// INF give 0, and NAN is deprecated too).
fn convert_for_modulo(number_value: NumberValue, notice_list: &NoticeList) -> i64 {
    match number_value {
        NumberValue::IntegerNumber(integer_value) => integer_value,
        NumberValue::FloatNumber(float_value) if is_integer_range(float_value) => {
            if float_value as i64 as f64 != float_value {
                notice_list.add_notice(ValueNotice::LossyFloat(float_value));
            }
            float_value as i64
        }
        NumberValue::FloatNumber(float_value) => {
            notice_list.add_notice(ValueNotice::UnrepresentableFloat(float_value));
            if float_value.is_nan() {
                notice_list.add_notice(ValueNotice::LossyFloat(float_value));
            }
            wrap_float(float_value)
        }
    }
}

/// A float out of the range of whole numbers, modulo 2^64, as a whole
/// number; 0 for NAN and INF. Such a float is whole: `mantissa * 2^shift`
/// with `shift` at least 11.
fn wrap_float(float_value: f64) -> i64 {
    if !float_value.is_finite() {
        return 0;
    }
    let float_bits = float_value.to_bits();
    let exponent_bits = ((float_bits >> 52) & 0x7FF) as i64;
    let mantissa_value = (float_bits & ((1 << 52) - 1)) | (1 << 52);
    let shift_count = exponent_bits - 1075;
    let wrapped_value = if shift_count >= 64 {
        0
    } else {
        mantissa_value << shift_count
    };
    if float_value < 0.0 {
        wrapped_value.wrapping_neg() as i64
    } else {
        wrapped_value as i64
    }
}

/// A value as a number when PHP takes it as one with no message: a
/// number, `true`, `false`, `null`, or a string that is a number with
/// white space around it at most.
#[inline(always)]
pub fn read_plain_number(value_view: ValueView) -> Option<NumberValue> {
    match value_view {
        ValueView::IntegerNumber(integer_value) => Some(NumberValue::IntegerNumber(integer_value)),
        ValueView::FloatNumber(float_value) => Some(NumberValue::FloatNumber(float_value)),
        ValueView::BooleanValue(boolean_value) => {
            Some(NumberValue::IntegerNumber(i64::from(boolean_value)))
        }
        ValueView::NullValue => Some(NumberValue::IntegerNumber(0)),
        ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
            TextNumber::WholeText(number_value) => Some(number_value),
            _ => None,
        },
        ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => None,
    }
}

/// `left <operator> right` for `+`, `-`, `*` and `/` on two values that
/// are numbers with no message ([`read_plain_number`]), when it gives a
/// value; `None` sends it to [`compute_arithmetic`] (a failure, or a
/// message to give). Both modes take this way first.
#[inline(never)]
pub fn compute_plain_numbers(
    arithmetic_operator: ArithmeticOperator,
    left_view: ValueView,
    right_view: ValueView,
) -> Option<NumberValue> {
    if !matches!(
        arithmetic_operator,
        ArithmeticOperator::AddOperator
            | ArithmeticOperator::SubtractOperator
            | ArithmeticOperator::MultiplyOperator
            | ArithmeticOperator::DivideOperator
    ) {
        return None;
    }
    compute_number_pair(
        arithmetic_operator,
        read_plain_number(left_view)?,
        read_plain_number(right_view)?,
    )
}

/// `left <operator> right` for `+`, `-`, `*` and `/` (any other operator
/// gives `None`) on two numbers, when it gives a value with no message:
/// `None` for a whole number past 64 bits or a division by 0.
#[inline(always)]
pub fn compute_number_pair(
    arithmetic_operator: ArithmeticOperator,
    left_number: NumberValue,
    right_number: NumberValue,
) -> Option<NumberValue> {
    let as_float = |number_value| match number_value {
        NumberValue::IntegerNumber(integer_value) => integer_value as f64,
        NumberValue::FloatNumber(float_value) => float_value,
    };
    if let (NumberValue::IntegerNumber(left_integer), NumberValue::IntegerNumber(right_integer)) =
        (left_number, right_number)
    {
        let integer_result = match arithmetic_operator {
            ArithmeticOperator::AddOperator => left_integer.checked_add(right_integer),
            ArithmeticOperator::SubtractOperator => left_integer.checked_sub(right_integer),
            ArithmeticOperator::MultiplyOperator => left_integer.checked_mul(right_integer),
            ArithmeticOperator::DivideOperator => match left_integer.checked_rem(right_integer)? {
                0 => left_integer.checked_div(right_integer),
                _ => {
                    return Some(NumberValue::FloatNumber(
                        left_integer as f64 / right_integer as f64,
                    ));
                }
            },
            _ => None,
        };
        // A whole number that doesn't fit 64 bits: the long way.
        return integer_result.map(NumberValue::IntegerNumber);
    }
    let (left_float, right_float) = (as_float(left_number), as_float(right_number));
    let float_result = match arithmetic_operator {
        ArithmeticOperator::AddOperator => left_float + right_float,
        ArithmeticOperator::SubtractOperator => left_float - right_float,
        ArithmeticOperator::MultiplyOperator => left_float * right_float,
        ArithmeticOperator::DivideOperator if right_float != 0.0 => left_float / right_float,
        _ => return None,
    };
    Some(NumberValue::FloatNumber(float_result))
}

/// Room for a float's text: the longest is `-1.7976931348623E+308`.
pub type FloatBuffer = [u8; 32];

/// A float as PHP prints it with `precision` 14 (`php -n`): 14
/// significant digits at most, no zeros at the end, and the form with
/// `E` when the exponent is below -4 or above 14 (PHP's `zend_gcvt`).
/// `INF` and `-INF` as they are; NAN can't be printed.
pub fn format_float(float_value: f64, float_buffer: &mut FloatBuffer) -> Result<&[u8], ()> {
    if float_value.is_nan() {
        return Err(());
    }
    if let Some(text_range) = write_short_float(float_value, float_buffer) {
        return Ok(&float_buffer[text_range]);
    }
    Ok(write_long_float(float_value, float_buffer))
}

/// A float that is not NAN as [`format_float`] prints it, by working out
/// its 14 digits. Kept apart, so that the short way doesn't pay for what
/// this one keeps.
#[inline(never)]
fn write_long_float(float_value: f64, float_buffer: &mut FloatBuffer) -> &[u8] {
    let mut written_length = 0;
    // The text is at most 21 bytes (`-1.7976931348623E+308`): it fits.
    let mut push_bytes = |pushed_bytes: &[u8]| {
        float_buffer[written_length..written_length + pushed_bytes.len()]
            .copy_from_slice(pushed_bytes);
        written_length += pushed_bytes.len();
    };
    if float_value.is_sign_negative() {
        push_bytes(b"-");
    }
    if float_value.is_infinite() {
        push_bytes(b"INF");
        return &float_buffer[..written_length];
    }
    if float_value == 0.0 {
        push_bytes(b"0");
        return &float_buffer[..written_length];
    }
    // 14 significant digits, correctly rounded, as PHP rounds them.
    let mut digit_bytes = [b'0'; 14];
    let (digit_count, exponent_value) = match find_float_digits(float_value.abs()) {
        Some((digit_number, exponent_value, keeps_zeros)) => {
            write_fourteen_digits(digit_number, &mut digit_bytes);
            let mut digit_count = digit_bytes.len();
            while !keeps_zeros && digit_count > 1 && digit_bytes[digit_count - 1] == b'0' {
                digit_count -= 1;
            }
            (digit_count, exponent_value)
        }
        None => find_slow_digits(float_value.abs(), &mut digit_bytes),
    };
    let digit_text = &digit_bytes[..digit_count];
    // Where the point goes, counted from the first digit.
    let point_position = exponent_value + 1;
    if !(-3..=14).contains(&point_position) {
        push_bytes(&digit_text[..1]);
        push_bytes(b".");
        push_bytes(if digit_count == 1 {
            b"0"
        } else {
            &digit_text[1..]
        });
        push_bytes(if exponent_value < 0 { b"E-" } else { b"E+" });
        let exponent_size = exponent_value.unsigned_abs() as usize;
        if exponent_size >= 100 {
            push_bytes(&[b'0' + (exponent_size / 100) as u8]);
        }
        if exponent_size >= 10 {
            let pair_index = exponent_size % 100 * 2;
            push_bytes(&DIGIT_PAIRS[pair_index..pair_index + 2]);
        } else {
            push_bytes(&[b'0' + exponent_size as u8]);
        }
    } else if point_position <= 0 {
        push_bytes(b"0.");
        push_bytes(&b"000"[..(-point_position) as usize]);
        push_bytes(digit_text);
    } else {
        let whole_length = point_position as usize;
        if digit_count <= whole_length {
            push_bytes(digit_text);
            push_bytes(&b"00000000000000"[..whole_length - digit_count]);
        } else {
            push_bytes(&digit_text[..whole_length]);
            push_bytes(b".");
            push_bytes(&digit_text[whole_length..]);
        }
    }
    &float_buffer[..written_length]
}

/// The powers of ten [`write_short_float`] tries, for 0 to 4 digits
/// after the point.
const SHORT_SCALE_ITEMS: [f64; 5] = [1.0, 10.0, 100.0, 1000.0, 10000.0];

/// A float from 10^-4 up to below 10^14 that is a whole number, or has at
/// most four digits after the point (`3`, `-123.375`, `0.1`), and a whole
/// number from 10^14 up to below 2^64, as [`format_float`] prints them,
/// without working out 14 digits: this is where the text is in
/// `float_buffer`. `None` for any other, which takes the long way. When `float_value * 10^k` is a
/// whole number `m` below 10^14, the float is within one part in 2^53 of
/// `m / 10^k`, a number of at most 14 digits, so rounding to 14 digits
/// gives it: half a step of the 14th digit is 5 parts in 10^15.
fn write_short_float(
    float_value: f64,
    float_buffer: &mut FloatBuffer,
) -> Option<core::ops::Range<usize>> {
    let size_value = float_value.abs();
    if (1e14..18446744073709551616.0).contains(&size_value) {
        let start_offset = write_large_whole_float(float_value, float_buffer)?;
        return Some(start_offset..float_buffer.len());
    }
    if !(1e-4..1e14).contains(&size_value) {
        return None;
    }
    let find_scaled = |point_count: usize| {
        let scaled_value = size_value * SHORT_SCALE_ITEMS[point_count];
        // Below 10^14: it fits 63 bits.
        let whole_number = scaled_value as i64;
        (scaled_value < 1e14 && whole_number as f64 == scaled_value)
            .then_some((whole_number as u64, point_count))
    };
    // Four digits after the point first: most such floats (`3`, `0.5`,
    // `-123.375`) are whole numbers then, and the zeros go below. Those
    // that are not exactly so (`0.1`), or too large for it, try fewer.
    let (mut scaled_number, point_count) = match find_scaled(SHORT_SCALE_ITEMS.len() - 1) {
        Some(scaled_pair) => scaled_pair,
        None => (0..SHORT_SCALE_ITEMS.len() - 1).find_map(find_scaled)?,
    };
    if point_count == 4 {
        return Some(write_scaled_float(
            scaled_number,
            float_value < 0.0,
            float_buffer,
        ));
    }
    // No zeros at the end after the point.
    // Each power written out, so that each division is a multiplication.
    let whole_number = match point_count {
        0 => scaled_number,
        1 => scaled_number / 10,
        2 => scaled_number / 100,
        _ => scaled_number / 1_000,
    };
    let (fraction_number, fraction_count) = strip_end_zeros(
        scaled_number - whole_number * TEN_POWERS[point_count] as u64,
        point_count,
    );
    scaled_number = whole_number;
    let mut start_offset = float_buffer.len();
    if fraction_count > 0 {
        start_offset =
            write_fixed_digits(fraction_number, fraction_count, float_buffer, start_offset);
        start_offset -= 1;
        float_buffer[start_offset] = b'.';
    }
    start_offset = write_digits_backward(scaled_number, float_buffer, start_offset);
    if float_value < 0.0 {
        start_offset -= 1;
        float_buffer[start_offset] = b'-';
    }
    Some(start_offset..float_buffer.len())
}

/// `scaled_number / 10^4`, below 10^10, as [`format_float`] prints it:
/// where the text is in `float_buffer`. How many digits come before and
/// after the point, and the sign, differ from one float to the next, and
/// the processor can't guess them: the four digits after the point are
/// written whole, and where the text starts and ends is worked out with
/// no branch on any of them.
fn write_scaled_float(
    scaled_number: u64,
    is_negative: bool,
    float_buffer: &mut FloatBuffer,
) -> core::ops::Range<usize> {
    let whole_number = scaled_number / 10_000;
    let fraction_number = (scaled_number - whole_number * 10_000) as u32;
    // Without the zeros at its end, and no point before no digits.
    let end_zeros = usize::from(fraction_number.is_multiple_of(10))
        + usize::from(fraction_number.is_multiple_of(100))
        + usize::from(fraction_number.is_multiple_of(1000))
        + 2 * usize::from(fraction_number == 0);
    let text_end = float_buffer.len() - end_zeros;
    write_four_digits(fraction_number, float_buffer, size_of::<FloatBuffer>());
    let mut end_offset = float_buffer.len() - 5;
    float_buffer[end_offset] = b'.';
    let mut left_number = whole_number;
    while left_number >= 10_000 {
        write_four_digits((left_number % 10_000) as u32, float_buffer, end_offset);
        left_number /= 10_000;
        end_offset -= 4;
    }
    let first_group = left_number as u32;
    write_four_digits(first_group, float_buffer, end_offset);
    let start_offset = find_group_start(first_group, end_offset);
    float_buffer[start_offset - 1] = b'-';
    start_offset - usize::from(is_negative)..text_end
}

/// `digit_number`, of `digit_count` digits counted with the zeros in
/// front, without the zeros at its end: what is left, and how many
/// digits that is (none for 0).
#[inline(always)]
fn strip_end_zeros(digit_number: u64, digit_count: usize) -> (u64, usize) {
    if digit_number == 0 {
        return (0, 0);
    }
    let (mut left_number, mut left_count) = (digit_number, digit_count);
    for (ten_power, power_count) in [(10_000, 4), (100, 2), (10, 1)] {
        while left_number % ten_power == 0 {
            left_number /= ten_power;
            left_count -= power_count;
        }
    }
    (left_number, left_count)
}

/// `digit_number` as exactly `digit_count` digits, with zeros in front,
/// written backwards to end at `end_offset`: where they start.
#[inline(always)]
fn write_fixed_digits(
    digit_number: u64,
    digit_count: usize,
    digit_buffer: &mut [u8],
    end_offset: usize,
) -> usize {
    let start_offset = end_offset - digit_count;
    let mut write_offset = end_offset;
    let mut left_number = digit_number;
    // More than 8 digits: the last 8 apart, with numbers of 32 bits, so
    // that the two halves are not one long chain of steps.
    if digit_count > 8 {
        let mut low_number = (digit_number % 100_000_000) as u32;
        left_number = digit_number / 100_000_000;
        for _ in 0..4 {
            let pair_index = (low_number % 100) as usize * 2;
            low_number /= 100;
            write_offset -= 2;
            digit_buffer[write_offset] = DIGIT_PAIRS[pair_index];
            digit_buffer[write_offset + 1] = DIGIT_PAIRS[pair_index + 1];
        }
    }
    while write_offset >= start_offset + 2 {
        let pair_index = (left_number % 100) as usize * 2;
        left_number /= 100;
        write_offset -= 2;
        digit_buffer[write_offset] = DIGIT_PAIRS[pair_index];
        digit_buffer[write_offset + 1] = DIGIT_PAIRS[pair_index + 1];
    }
    if write_offset > start_offset {
        digit_buffer[start_offset] = b'0' + (left_number % 10) as u8;
    }
    start_offset
}

/// A whole number's digits, at least one, written backwards to end at
/// `end_offset`: where they start.
#[inline(always)]
fn write_digits_backward(digit_number: u64, digit_buffer: &mut [u8], end_offset: usize) -> usize {
    let mut left_number = digit_number;
    let mut start_offset = end_offset;
    while left_number >= 10 {
        let pair_index = (left_number % 100) as usize * 2;
        left_number /= 100;
        start_offset -= 2;
        digit_buffer[start_offset] = DIGIT_PAIRS[pair_index];
        digit_buffer[start_offset + 1] = DIGIT_PAIRS[pair_index + 1];
    }
    if left_number > 0 || start_offset == end_offset {
        start_offset -= 1;
        digit_buffer[start_offset] = b'0' + left_number as u8;
    }
    start_offset
}

/// A float from 10^14 up to below 2^64 that is a whole number, in the
/// form with `E` as [`format_float`] prints it, written backwards to end
/// at the end of `float_buffer`: its 14 first digits rounded with whole
/// numbers of 64 bits (a half to the even digit, and the zeros kept for
/// 15 digits that end in a 5 rounded down, as [`find_float_digits`]
/// does). `None` for a float with a fraction.
fn write_large_whole_float(float_value: f64, float_buffer: &mut FloatBuffer) -> Option<usize> {
    let whole_number = float_value.abs() as u64;
    if whole_number as f64 != float_value.abs() {
        return None;
    }
    let mut decimal_exponent = 14;
    while decimal_exponent < 19 && whole_number >= TEN_POWERS[decimal_exponent + 1] as u64 {
        decimal_exponent += 1;
    }
    let divisor_number = TEN_POWERS[decimal_exponent - 13] as u64;
    // Each divisor written out, so that each division is a multiplication.
    let mut digit_number = match decimal_exponent {
        14 => whole_number / 10,
        15 => whole_number / 100,
        16 => whole_number / 1_000,
        17 => whole_number / 10_000,
        18 => whole_number / 100_000,
        _ => whole_number / 1_000_000,
    };
    let left_number = whole_number - digit_number * divisor_number;
    let mut keeps_zeros = false;
    match (left_number * 2).cmp(&divisor_number) {
        core::cmp::Ordering::Greater => digit_number += 1,
        core::cmp::Ordering::Equal if digit_number & 1 == 1 => digit_number += 1,
        core::cmp::Ordering::Equal => keeps_zeros = decimal_exponent == 14,
        core::cmp::Ordering::Less => {}
    }
    if digit_number == 100_000_000_000_000 {
        digit_number = 10_000_000_000_000;
        decimal_exponent += 1;
    }
    let mut start_offset = float_buffer.len() - 2;
    let pair_index = decimal_exponent * 2;
    float_buffer[start_offset..].copy_from_slice(&DIGIT_PAIRS[pair_index..pair_index + 2]);
    start_offset -= 2;
    float_buffer[start_offset..start_offset + 2].copy_from_slice(b"E+");
    // The 13 digits after the first, with no zeros at the end.
    let mut after_number = digit_number % 10_000_000_000_000;
    let mut after_count = 13;
    if !keeps_zeros {
        (after_number, after_count) = strip_end_zeros(after_number, after_count);
    }
    if after_count == 0 {
        start_offset -= 1;
        float_buffer[start_offset] = b'0';
    }
    start_offset = write_fixed_digits(after_number, after_count, float_buffer, start_offset);
    start_offset -= 2;
    float_buffer[start_offset] = b'0' + (digit_number / 10_000_000_000_000) as u8;
    float_buffer[start_offset + 1] = b'.';
    if float_value < 0.0 {
        start_offset -= 1;
        float_buffer[start_offset] = b'-';
    }
    Some(start_offset)
}

/// The powers of ten that fit 128 bits, from 10^0 to 10^38.
const TEN_POWERS: [u128; 39] = {
    let mut power_items = [1u128; 39];
    let mut power_index = 1;
    while power_index < 39 {
        power_items[power_index] = power_items[power_index - 1] * 10;
        power_index += 1;
    }
    power_items
};

/// The 14 significant digits of a positive float, worked out exactly
/// with whole numbers: the digits as one number from 10^13 to 10^14 - 1,
/// the exponent of the first digit, and whether the zeros at the end
/// stay. A half rounds to the even digit, as PHP's `zend_dtoa` does. PHP
/// keeps the zeros when a whole number of 15 digits ends in 5 and rounds
/// down (`120000000000005.0` prints `1.2000000000000E+14`). `None` for
/// floats below 10^-9 or from 2^127, which take the slower way.
fn find_float_digits(float_value: f64) -> Option<(u64, i32, bool)> {
    let float_bits = float_value.to_bits();
    let exponent_bits = ((float_bits >> 52) & 0x7FF) as i32;
    if exponent_bits == 0 || exponent_bits == 0x7FF {
        return None;
    }
    let mantissa_value = (float_bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    // The float is mantissa_value * 2^binary_shift.
    let binary_shift = exponent_bits - 1075;
    // floor(log10) of the float is this or one more.
    let mut decimal_exponent = ((exponent_bits - 1023) * 78913) >> 18;
    loop {
        let (whole_part, half_order) =
            scale_float(mantissa_value, binary_shift, 13 - decimal_exponent)?;
        if whole_part >= 100_000_000_000_000 {
            decimal_exponent += 1;
            continue;
        }
        let mut digit_number = whole_part as u64;
        let mut keeps_zeros = false;
        match half_order {
            core::cmp::Ordering::Greater => digit_number += 1,
            core::cmp::Ordering::Equal if digit_number & 1 == 1 => digit_number += 1,
            core::cmp::Ordering::Equal => keeps_zeros = decimal_exponent == 14,
            core::cmp::Ordering::Less => {}
        }
        if digit_number == 100_000_000_000_000 {
            digit_number = 10_000_000_000_000;
            decimal_exponent += 1;
        }
        return Some((digit_number, decimal_exponent, keeps_zeros));
    }
}

/// `mantissa_value * 2^binary_shift * 10^decimal_scale`: its whole part,
/// and how what is left compares with a half. `None` when the numbers
/// don't fit 128 bits.
fn scale_float(
    mantissa_value: u64,
    binary_shift: i32,
    decimal_scale: i32,
) -> Option<(u128, core::cmp::Ordering)> {
    if decimal_scale >= 0 {
        if decimal_scale > 22 {
            return None;
        }
        let scaled_number = u128::from(mantissa_value) * TEN_POWERS[decimal_scale as usize];
        if binary_shift >= 0 {
            if scaled_number.leading_zeros() <= binary_shift as u32 {
                return None;
            }
            return Some((scaled_number << binary_shift, core::cmp::Ordering::Less));
        }
        let shift_count = (-binary_shift) as u32;
        if shift_count >= 128 {
            return None;
        }
        let left_part = scaled_number & ((1u128 << shift_count) - 1);
        let half_part = 1u128 << (shift_count - 1);
        return Some((scaled_number >> shift_count, left_part.cmp(&half_part)));
    }
    if -decimal_scale > 38 {
        return None;
    }
    let ten_power = TEN_POWERS[(-decimal_scale) as usize];
    let (whole_number, divisor_number) = if binary_shift >= 0 {
        if u128::from(mantissa_value).leading_zeros() <= binary_shift as u32 {
            return None;
        }
        (u128::from(mantissa_value) << binary_shift, ten_power)
    } else {
        let shift_count = (-binary_shift) as u32;
        if ten_power.leading_zeros() <= shift_count {
            return None;
        }
        (u128::from(mantissa_value), ten_power << shift_count)
    };
    let (whole_part, left_part) = if whole_number >> 64 == 0 && divisor_number >> 64 == 0 {
        let (small_number, small_divisor) = (whole_number as u64, divisor_number as u64);
        (
            u128::from(small_number / small_divisor),
            u128::from(small_number % small_divisor),
        )
    } else {
        (whole_number / divisor_number, whole_number % divisor_number)
    };
    Some((whole_part, (left_part * 2).cmp(&divisor_number)))
}

/// A number from 10^13 to 10^14 - 1 as its 14 digits.
fn write_fourteen_digits(digit_number: u64, digit_bytes: &mut [u8; 14]) {
    let mut left_number = digit_number;
    let mut write_offset = digit_bytes.len();
    while write_offset > 0 {
        let pair_index = (left_number % 100) as usize * 2;
        left_number /= 100;
        write_offset -= 2;
        digit_bytes[write_offset] = DIGIT_PAIRS[pair_index];
        digit_bytes[write_offset + 1] = DIGIT_PAIRS[pair_index + 1];
    }
}

/// The 14 significant digits of a positive float that
/// [`find_float_digits`] can't work out, by Rust's formatting: how many
/// there are without the zeros at the end, and the exponent of the first.
fn find_slow_digits(float_value: f64, digit_bytes: &mut [u8; 14]) -> (usize, i32) {
    let mut scientific_buffer = [0u8; 40];
    let mut scientific_writer = BufferWriter {
        buffer_bytes: &mut scientific_buffer,
        written_length: 0,
    };
    let _ = write!(scientific_writer, "{:.13e}", float_value);
    let scientific_length = scientific_writer.written_length;
    let scientific_text = &scientific_buffer[..scientific_length];
    let exponent_offset = scientific_text
        .iter()
        .position(|&text_byte| text_byte == b'e')
        .unwrap_or(scientific_length);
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
    let exponent_value = if exponent_offset < scientific_length {
        parse_exponent(&scientific_text[exponent_offset + 1..])
    } else {
        0
    };
    (digit_count, exponent_value)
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

/// `00`, `01` and on to `99`: the two digits of each number below 100.
pub const DIGIT_PAIRS: [u8; 200] = {
    let mut digit_bytes = [0; 200];
    let mut pair_number = 0;
    while pair_number < 100 {
        digit_bytes[pair_number * 2] = b'0' + (pair_number / 10) as u8;
        digit_bytes[pair_number * 2 + 1] = b'0' + (pair_number % 10) as u8;
        pair_number += 1;
    }
    digit_bytes
};

/// A whole number in decimal, at the end of `integer_buffer`.
pub fn format_integer(integer_value: i64, integer_buffer: &mut IntegerBuffer) -> &[u8] {
    // One digit and two, the most common, at places known beforehand.
    if let Ok(short_number @ 0..=99) = u8::try_from(integer_value) {
        let pair_offset = usize::from(short_number) * 2;
        integer_buffer[18..].copy_from_slice(&DIGIT_PAIRS[pair_offset..pair_offset + 2]);
        return &integer_buffer[19 - usize::from(short_number >= 10)..];
    }
    let mut remaining_value = integer_value.unsigned_abs();
    // Up to eight digits in one write: whoever copies them next reads
    // several at once, and waits for no write of a few of them.
    if remaining_value < 100_000_000 {
        let (digit_bytes, digit_count) = pack_long_number(remaining_value as u32);
        let digit_start = integer_buffer.len() - digit_count;
        integer_buffer[12..]
            .copy_from_slice(&(digit_bytes << (64 - 8 * digit_count)).to_le_bytes());
        integer_buffer[digit_start - 1] = b'-';
        return &integer_buffer[digit_start - usize::from(integer_value < 0)..];
    }
    let mut end_offset = integer_buffer.len();
    // Four digits at a time: each division of the whole number waits for
    // the one before it, so the fewer the better.
    while remaining_value >= 10_000 {
        write_four_digits(
            (remaining_value % 10_000) as u32,
            integer_buffer,
            end_offset,
        );
        remaining_value /= 10_000;
        end_offset -= 4;
    }
    // The first group whole, zeros included, and where its digits start
    // worked out with no branch: how many a number has is hard for the
    // processor to guess.
    let first_group = remaining_value as u32;
    write_four_digits(first_group, integer_buffer, end_offset);
    let mut start_offset = find_group_start(first_group, end_offset);
    // The sign is as hard to guess: written before the digits (19 at
    // most, so there is room), and taken when there is one.
    integer_buffer[start_offset - 1] = b'-';
    start_offset -= usize::from(integer_value < 0);
    &integer_buffer[start_offset..]
}

/// A number below 10,000 in decimal, then bytes of 0, and how many digits
/// it has: with no branch, as numbers of any length come one after the
/// other.
#[inline(always)]
pub fn pack_short_number(short_number: u32) -> ([u8; 4], usize) {
    // Two digits in each half, then one in each byte, the first of them the
    // lowest: as [`pack_long_number`], in half the bits.
    let hundred_count = (short_number * 5243) >> 19;
    let half_items = hundred_count | (short_number - 100 * hundred_count) << 16;
    let ten_items = ((half_items * 103) >> 10) & 0x000F_000F;
    let digit_items = ten_items | (half_items - 10 * ten_items) << 8;
    // The zeros before the first digit; the last digit is always shown.
    let zero_bits = (digit_items | 1 << 24).trailing_zeros() & 24;
    let shown_digits = digit_items | 0x3030_3030;
    (
        (shown_digits >> zero_bits).to_le_bytes(),
        4 - (zero_bits / 8) as usize,
    )
}

/// A number below 100,000,000 in decimal as one number of 8 bytes, its
/// first digit the lowest byte and 0 past its last, and how many digits
/// it has: with no branch and no table.
#[inline(always)]
pub fn pack_long_number(long_number: u32) -> (u64, usize) {
    // Four digits in each half, then two in each quarter, then one in
    // each byte, the first of them the lowest.
    let half_items = u64::from(long_number / 10_000) | u64::from(long_number % 10_000) << 32;
    let hundred_items = ((half_items * 5243) >> 19) & 0x0000_007F_0000_007F;
    let quarter_items = hundred_items | (half_items - 100 * hundred_items) << 16;
    let ten_items = ((quarter_items * 103) >> 10) & 0x000F_000F_000F_000F;
    let digit_items = ten_items | (quarter_items - 10 * ten_items) << 8;
    // The zeros before the first digit; the last digit is always shown.
    let zero_count = (digit_items | 1 << 56).trailing_zeros() as usize / 8;
    let shown_digits = digit_items | 0x3030_3030_3030_3030;
    (shown_digits >> (8 * zero_count), 8 - zero_count)
}

/// Where the first digit of a number below 10,000 is, when its four
/// digits end at `end_offset` (the last one for 0).
#[inline(always)]
fn find_group_start(group_number: u32, end_offset: usize) -> usize {
    end_offset
        - 1
        - usize::from(group_number >= 10)
        - usize::from(group_number >= 100)
        - usize::from(group_number >= 1000)
}

/// A number below 10,000 as four digits, in the bytes before
/// `end_offset`.
#[inline(always)]
fn write_four_digits(group_number: u32, digit_buffer: &mut [u8], end_offset: usize) {
    let high_offset = (group_number / 100) as usize * 2;
    let low_offset = (group_number % 100) as usize * 2;
    let group_bytes = &mut digit_buffer[end_offset - 4..end_offset];
    group_bytes[..2].copy_from_slice(&DIGIT_PAIRS[high_offset..high_offset + 2]);
    group_bytes[2..].copy_from_slice(&DIGIT_PAIRS[low_offset..low_offset + 2]);
}

/// Writes into a byte buffer; what doesn't fit is dropped.
pub struct BufferWriter<'buffer> {
    pub buffer_bytes: &'buffer mut [u8],
    pub written_length: usize,
}

impl BufferWriter<'_> {
    /// Writes bytes that may not be text.
    #[allow(dead_code)]
    pub fn write_bytes(&mut self, written_bytes: &[u8]) -> core::fmt::Result {
        let end_offset = self.written_length + written_bytes.len();
        if end_offset > self.buffer_bytes.len() {
            return Err(core::fmt::Error);
        }
        self.buffer_bytes[self.written_length..end_offset].copy_from_slice(written_bytes);
        self.written_length = end_offset;
        Ok(())
    }
}

impl Write for BufferWriter<'_> {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        self.write_bytes(written_text.as_bytes())
    }
}

/// How deep calls may nest, in both modes: a function that calls itself
/// without end stops there with an error, never with a crash. The memory
/// limit (epic 16, story 5) stops it first, as in PHP, unless the limit
/// is high or there is none: PHP's built-in 128 MiB holds fewer frames
/// than this in either mode.
pub const MAX_CALL_DEPTH: u32 = 4_000_000;

/// How many calls of error handlers may run inside each other, in both
/// modes: a handler that sets itself again and gives an error of its own
/// calls itself without end, which PHP runs on its C stack and stops with
/// [`STACK_LIMIT_MESSAGE`] (after about 9,600 calls with `php -n`); nphp
/// stops at this depth with PHP's error, before its own stack runs out.
pub const MAX_HANDLER_DEPTH: u32 = 10_000;

/// How many calls of the script's functions by those of extensions may
/// run inside each other, in both modes: PHP runs them on its C stack too,
/// and stops with [`STACK_LIMIT_MESSAGE`].
pub const MAX_CALLBACK_DEPTH: u32 = 10_000;

/// The message of the `Error` PHP 8.5.13 throws when its C stack runs out
/// (`php -n`, with Linux's 8 MiB stack): what nphp throws past
/// [`MAX_HANDLER_DEPTH`].
pub const STACK_LIMIT_MESSAGE: &str = "Maximum call stack size of 8339456 bytes (zend.max_allowed_stack_size - zend.reserved_stack_size) reached. Infinite recursion?";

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
    /// Fewer values than the function needs, when it has parameters with
    /// default values too.
    FewerThanRequired = 5,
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
            CallFailure::FewerThanRequired,
        ]
        .get(usize::from(failure_number))
        .copied()
    }

    /// How PHP stops for it: the error it throws, a fatal error that is
    /// not thrown (`None` inside), or `None` for a limit of nphp's own.
    pub fn find_stop_kind(self) -> Option<Option<ThrownClass>> {
        match self {
            CallFailure::UndefinedFunction => Some(Some(ThrownClass::Error)),
            CallFailure::TooFewArguments | CallFailure::FewerThanRequired => {
                Some(Some(ThrownClass::ArgumentCountError))
            }
            CallFailure::FunctionRedeclared => Some(None),
            CallFailure::CallsTooDeep | CallFailure::FramesTooLarge => None,
        }
    }

    /// The failure of a call with too few values for a function that needs
    /// `required_count` of its `parameter_count`.
    pub fn find_few_failure(required_count: u32, parameter_count: u32) -> CallFailure {
        if required_count == parameter_count {
            CallFailure::TooFewArguments
        } else {
            CallFailure::FewerThanRequired
        }
    }

    /// The words before how many values a function with too few needs.
    pub fn find_count_words(self) -> &'static str {
        match self {
            CallFailure::FewerThanRequired => " and at least ",
            _ => " and exactly ",
        }
    }

    /// The message, the same in both modes, as PHP gives it (nphp's own
    /// words for its limits). `parameter_count` is how many values the
    /// function needs, for too few. `other_place` is the file and the line of
    /// the call, for too few arguments (none when `call_user_func` made
    /// it), or of the first declaration, for a function declared again.
    pub fn write_message(
        self,
        function_name: &[u8],
        (argument_count, parameter_count): (u32, u32),
        other_place: Option<(&[u8], u32)>,
        message_writer: &mut impl Write,
    ) -> core::fmt::Result {
        match self {
            CallFailure::UndefinedFunction => {
                message_writer.write_str("Call to undefined function ")?;
                write_function_name(function_name, message_writer)?;
                message_writer.write_str("()")
            }
            CallFailure::TooFewArguments | CallFailure::FewerThanRequired => {
                message_writer.write_str("Too few arguments to function ")?;
                write_lossy_text(function_name, message_writer)?;
                write!(message_writer, "(), {argument_count} passed")?;
                if let Some((call_file, call_line)) = other_place {
                    message_writer.write_str(" in ")?;
                    write_lossy_text(call_file, message_writer)?;
                    write!(message_writer, " on line {call_line}")?;
                }
                message_writer.write_str(self.find_count_words())?;
                write!(message_writer, "{parameter_count} expected")
            }
            CallFailure::FunctionRedeclared => {
                message_writer.write_str("Cannot redeclare function ")?;
                write_lossy_text(function_name, message_writer)?;
                message_writer.write_str("()")?;
                if let Some((declared_file, declared_line)) = other_place {
                    message_writer.write_str(" (previously declared in ")?;
                    write_lossy_text(declared_file, message_writer)?;
                    write!(message_writer, ":{declared_line})")?;
                }
                Ok(())
            }
            CallFailure::CallsTooDeep | CallFailure::FramesTooLarge => {
                self.write_limit(function_name, message_writer)
            }
        }
    }

    /// The message of a limit of nphp's own, the only ones the code of a
    /// function that starts can come to.
    pub fn write_limit(
        self,
        function_name: &[u8],
        message_writer: &mut impl Write,
    ) -> core::fmt::Result {
        if self == CallFailure::FramesTooLarge {
            write!(
                message_writer,
                "calls nested so deep that their variables take more than {} MiB, in ",
                FRAME_MEMORY_SIZE / (1024 * 1024)
            )?;
        } else {
            write!(
                message_writer,
                "calls nested deeper than {MAX_CALL_DEPTH} levels, in "
            )?;
        }
        write_lossy_text(function_name, message_writer)?;
        message_writer.write_str("()")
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
pub const ERROR_REPORTING_FUNCTION: i64 = -12;
pub const TRIGGER_ERROR_FUNCTION: i64 = -13;
pub const USER_ERROR_FUNCTION: i64 = -14;
pub const ERROR_LOG_FUNCTION: i64 = -15;
pub const SET_HANDLER_FUNCTION: i64 = -16;
pub const RESTORE_HANDLER_FUNCTION: i64 = -17;
pub const GET_HANDLER_FUNCTION: i64 = -18;
pub const REGISTER_SHUTDOWN_FUNCTION: i64 = -19;
pub const INI_GET_FUNCTION: i64 = -20;
pub const INI_SET_FUNCTION: i64 = -21;
pub const INI_ALTER_FUNCTION: i64 = -22;
pub const INI_RESTORE_FUNCTION: i64 = -23;
pub const CONFIG_VALUE_FUNCTION: i64 = -24;
pub const LOADED_FILE_FUNCTION: i64 = -25;
pub const SCANNED_FILES_FUNCTION: i64 = -26;
pub const PARSE_QUANTITY_FUNCTION: i64 = -27;
pub const MEMORY_USAGE_FUNCTION: i64 = -28;
pub const PEAK_USAGE_FUNCTION: i64 = -29;
pub const RESET_PEAK_FUNCTION: i64 = -30;
pub const TIME_LIMIT_FUNCTION: i64 = -31;
pub const EXIT_FUNCTION: i64 = -32;
pub const DIE_FUNCTION: i64 = -33;
pub const COUNT_FUNCTION: i64 = -34;
/// `sizeof`, the same as `count`.
pub const SIZE_FUNCTION: i64 = -35;

/// The first of the number functions (`number_functions.rs`, epic 20,
/// story 6): their numbers go down from it, in the order of its table.
pub const FIRST_NUMBER_FUNCTION: i64 = -64;
pub const ABSOLUTE_FUNCTION: i64 = -64;
pub const ROUND_UP_FUNCTION: i64 = -65;
pub const ROUND_DOWN_FUNCTION: i64 = -66;
pub const ROUND_FUNCTION: i64 = -67;
pub const SQUARE_ROOT_FUNCTION: i64 = -68;
pub const RAISE_FUNCTION: i64 = -69;
pub const RAISE_FLOAT_FUNCTION: i64 = -70;
pub const DIVIDE_WHOLE_FUNCTION: i64 = -71;
pub const REMAINDER_FUNCTION: i64 = -72;
pub const DIVIDE_FLOAT_FUNCTION: i64 = -73;
pub const EXPONENTIAL_FUNCTION: i64 = -74;
pub const NATURAL_LOG_FUNCTION: i64 = -75;
pub const COMMON_LOG_FUNCTION: i64 = -76;
pub const PI_VALUE_FUNCTION: i64 = -77;
pub const HYPOTENUSE_FUNCTION: i64 = -78;
pub const TO_RADIANS_FUNCTION: i64 = -79;
pub const TO_DEGREES_FUNCTION: i64 = -80;
pub const LEAST_FUNCTION: i64 = -81;
pub const GREATEST_FUNCTION: i64 = -82;
pub const IS_FINITE_FUNCTION: i64 = -83;
pub const IS_INFINITE_FUNCTION: i64 = -84;
pub const IS_NAN_FUNCTION: i64 = -85;
pub const READ_BINARY_FUNCTION: i64 = -86;
pub const WRITE_BINARY_FUNCTION: i64 = -87;
pub const READ_HEX_FUNCTION: i64 = -88;
pub const WRITE_HEX_FUNCTION: i64 = -89;
pub const READ_OCTAL_FUNCTION: i64 = -90;
pub const WRITE_OCTAL_FUNCTION: i64 = -91;
pub const CONVERT_BASE_FUNCTION: i64 = -92;
pub const MERSENNE_RAND_FUNCTION: i64 = -93;
pub const MERSENNE_SEED_FUNCTION: i64 = -94;
pub const SEED_FUNCTION: i64 = -95;
pub const SECURE_INTEGER_FUNCTION: i64 = -96;
pub const SECURE_BYTES_FUNCTION: i64 = -97;
pub const LARGEST_RAND_FUNCTION: i64 = -98;
pub const LARGEST_MERSENNE_FUNCTION: i64 = -99;
pub const COMBINED_FRACTION_FUNCTION: i64 = -100;
/// PHP's warning for each call of `lcg_value`.
pub const COMBINED_FRACTION_NOTICE: &str =
    "Function lcg_value() is deprecated since 8.4, use \\Random\\Randomizer::getFloat() instead";
/// `min(a, b)` and `max(a, b)` with exactly two values, where the script
/// names the function itself: PHP has another way for them, which differs
/// when one is NAN, and when both compare the same. No name finds them.
pub const LEAST_PAIR_FUNCTION: i64 = -101;
pub const GREATEST_PAIR_FUNCTION: i64 = -102;
/// The first of the functions on types (`type_functions.rs`, epic 20, story
/// 1), which are called as those on numbers: their numbers go down from it,
/// in the order of its table.
pub const FIRST_TYPE_FUNCTION: i64 = IS_ARRAY_FUNCTION;
pub const IS_ARRAY_FUNCTION: i64 = -103;
pub const IS_BOOL_FUNCTION: i64 = -104;
pub const IS_DOUBLE_FUNCTION: i64 = -105;
pub const IS_FLOAT_FUNCTION: i64 = -106;
pub const IS_INT_FUNCTION: i64 = -107;
pub const IS_INTEGER_FUNCTION: i64 = -108;
pub const IS_LONG_FUNCTION: i64 = -109;
pub const IS_NULL_FUNCTION: i64 = -110;
pub const IS_NUMERIC_FUNCTION: i64 = -111;
pub const IS_OBJECT_FUNCTION: i64 = -112;
pub const IS_RESOURCE_FUNCTION: i64 = -113;
pub const IS_SCALAR_FUNCTION: i64 = -114;
pub const IS_STRING_FUNCTION: i64 = -115;
pub const IS_COUNTABLE_FUNCTION: i64 = -116;
pub const IS_ITERABLE_FUNCTION: i64 = -117;
pub const GET_TYPE_FUNCTION: i64 = -118;
pub const GET_DEBUG_TYPE_FUNCTION: i64 = -119;
pub const INTEGER_VALUE_FUNCTION: i64 = -120;
pub const FLOAT_VALUE_FUNCTION: i64 = -121;
pub const DOUBLE_VALUE_FUNCTION: i64 = -122;
pub const BOOLEAN_VALUE_FUNCTION: i64 = -123;
pub const TEXT_VALUE_FUNCTION: i64 = -124;
/// `settype`, which gives here what the variable becomes: only a call that
/// writes the variable itself finds it.
pub const SET_TYPE_FUNCTION: i64 = -125;
const LAST_NUMBER_FUNCTION: i64 = SET_TYPE_FUNCTION;
/// The most elements an array of PHP's has room for (`HT_MAX_SIZE`).
pub const MOST_RANGE_COUNT: u64 = 1 << 30;
/// PHP's functions on arrays (epic 21), from this number down: all are in
/// `array_functions.rs`.
pub const FIRST_ARRAY_FUNCTION: i64 = IN_ARRAY_FUNCTION;
pub const IN_ARRAY_FUNCTION: i64 = -128;
pub const SEARCH_FUNCTION: i64 = -129;
pub const HAS_KEY_FUNCTION: i64 = -130;
/// `key_exists`, the same as `array_key_exists`.
pub const KEY_EXISTS_FUNCTION: i64 = -131;
pub const LIST_KEYS_FUNCTION: i64 = -132;
pub const LIST_VALUES_FUNCTION: i64 = -133;
pub const FIRST_KEY_FUNCTION: i64 = -134;
pub const LAST_KEY_FUNCTION: i64 = -135;
pub const FIRST_VALUE_FUNCTION: i64 = -136;
pub const LAST_VALUE_FUNCTION: i64 = -137;
pub const IS_LIST_FUNCTION: i64 = -138;
pub const COUNT_VALUES_FUNCTION: i64 = -139;
pub const SUM_FUNCTION: i64 = -140;
pub const PRODUCT_FUNCTION: i64 = -141;
pub const COLUMN_FUNCTION: i64 = -142;
pub const PICK_KEYS_FUNCTION: i64 = -143;
pub const RANGE_FUNCTION: i64 = -144;
/// Those that build an array of others (story 2).
pub const MERGE_FUNCTION: i64 = -145;
pub const MERGE_DEEP_FUNCTION: i64 = -146;
pub const REPLACE_ITEMS_FUNCTION: i64 = -147;
pub const REPLACE_DEEP_FUNCTION: i64 = -148;
pub const COMBINE_FUNCTION: i64 = -149;
pub const FILL_LIST_FUNCTION: i64 = -150;
pub const FILL_KEYS_FUNCTION: i64 = -151;
pub const PAD_ARRAY_FUNCTION: i64 = -152;
pub const FLIP_ARRAY_FUNCTION: i64 = -153;
pub const SLICE_ARRAY_FUNCTION: i64 = -154;
pub const CHUNK_ARRAY_FUNCTION: i64 = -155;
pub const REVERSE_ARRAY_FUNCTION: i64 = -156;
pub const UNIQUE_VALUES_FUNCTION: i64 = -157;
pub const CHANGE_CASE_FUNCTION: i64 = -158;
/// Those that change the array a variable has ([`is_changing_function`]).
pub const PUSH_VALUES_FUNCTION: i64 = -159;
pub const POP_VALUE_FUNCTION: i64 = -160;
pub const SHIFT_VALUE_FUNCTION: i64 = -161;
pub const UNSHIFT_VALUES_FUNCTION: i64 = -162;
pub const SPLICE_ARRAY_FUNCTION: i64 = -163;
/// `array_key_exists(key, array)` where the script names the function
/// itself: PHP has an instruction for it, which words an error in its own
/// way. No name finds it.
pub const NAMED_KEY_FUNCTION: i64 = -164;
/// `in_array` where the script names the function itself, with its values
/// in order: PHP calls it with an instruction of its own, as an operator.
/// No name finds it.
pub const NAMED_SEARCH_FUNCTION: i64 = -165;
/// The same call when a variable given to it has no value: PHP's stack
/// traces then don't show the call.
pub const UNSET_SEARCH_FUNCTION: i64 = -166;
/// [`NAMED_KEY_FUNCTION`] when the variable given as the key has no value:
/// PHP warns of that, and not that the key is `null` too.
pub const UNSET_KEY_FUNCTION: i64 = -167;
/// The looks (`array_looks.rs`): what the script asks of an array a
/// function would make is worked out from what the function was given, and
/// the array is not made. Each gives `null` when it can't tell; the
/// function is then called. No name finds them. These make the result: a
/// number that stands for the array.
pub const PLAN_KEYS_LOOK: i64 = -168;
pub const PLAN_VALUES_LOOK: i64 = -169;
pub const PLAN_COUNTS_LOOK: i64 = -170;
pub const PLAN_MATCHES_LOOK: i64 = -171;
pub const PLAN_COLUMN_LOOK: i64 = -172;
pub const PLAN_ROWS_LOOK: i64 = -173;
pub const PLAN_RANGE_LOOK: i64 = -174;
pub const PLAN_FLOATS_LOOK: i64 = -175;
/// These read an element of a result.
pub const READ_KEYS_LOOK: i64 = -176;
pub const READ_VALUES_LOOK: i64 = -177;
pub const READ_COUNTS_LOOK: i64 = -178;
pub const READ_COLUMN_LOOK: i64 = -179;
pub const READ_ROWS_LOOK: i64 = -180;
pub const READ_RANGE_LOOK: i64 = -181;
pub const READ_FLOATS_LOOK: i64 = -182;
/// `count` of a result, of one of [`PLAN_RANGE_LOOK`] or
/// [`PLAN_FLOATS_LOOK`], and `array_sum` of one of [`PLAN_COUNTS_LOOK`].
pub const COUNT_RESULT_LOOK: i64 = -183;
pub const COUNT_RANGE_LOOK: i64 = -184;
pub const SUM_COUNTS_LOOK: i64 = -185;
/// The result itself, when it is the array.
pub const KEEP_ARRAY_LOOK: i64 = -186;
/// `array_key_exists('<text>' . $number, $array)`, from the text, the
/// number and the array, with no string made; `null` when the number is
/// none.
pub const JOINED_KEY_LOOK: i64 = -187;
/// `array_merge($array, [...])` and `array_replace($array, [...])`, where
/// the elements of the arrays after the first are written in the call, as
/// changes of what the result takes the place of
/// (`quick_builds.rs`: `join_written_items`): the array and the elements are given one after
/// the other, and no array is made of those. Each gives `true`, or `null`,
/// with nothing done, when it can't tell; the function is then called. No
/// name finds them. The first is for values with no key; the others have a
/// key before each value.
pub const MERGE_LISTED_JOIN: i64 = -188;
pub const MERGE_KEYED_JOIN: i64 = -189;
pub const REPLACE_KEYED_JOIN: i64 = -190;
/// Takes the array out of one place of another one, for an array written
/// in the script inside the one that is written over
/// (`ArrayValue::take_inner_array`): as the joins above, but that the
/// value it reads is a variable's, which keeps the rest. No name finds it.
pub const TAKE_INNER_FUNCTION: i64 = -191;
const LAST_ARRAY_FUNCTION: i64 = TAKE_INNER_FUNCTION;
/// PHP's functions that print a value or make a string from a format
/// (epic 20, story 2), from this number down: all are in
/// `text_functions.rs`. A call has them as it has those on arrays.
pub const FIRST_TEXT_FUNCTION: i64 = DUMP_VALUE_FUNCTION;
pub const DUMP_VALUE_FUNCTION: i64 = -192;
pub const PRINT_VALUE_FUNCTION: i64 = -193;
pub const EXPORT_VALUE_FUNCTION: i64 = -194;
pub const PRINT_FORMAT_FUNCTION: i64 = -195;
pub const FORMAT_TEXT_FUNCTION: i64 = -196;
pub const PRINT_LIST_FUNCTION: i64 = -197;
pub const FORMAT_LIST_FUNCTION: i64 = -198;
pub const FORMAT_NUMBER_FUNCTION: i64 = -199;
pub const SCAN_TEXT_FUNCTION: i64 = -200;
/// `sscanf` with variables: it gets the string, the format and how many
/// they are, and gives an array of what `sscanf` gives and of what each
/// variable gets. No name finds it.
pub const SCAN_VARIABLES_FUNCTION: i64 = -201;
/// PHP's functions that measure, compare, search and cut a string (epic 20,
/// story 3), from this number down: all are in `text_parts.rs`.
pub const FIRST_PART_FUNCTION: i64 = TEXT_LENGTH_FUNCTION;
pub const TEXT_LENGTH_FUNCTION: i64 = -202;
pub const CUT_TEXT_FUNCTION: i64 = -203;
pub const FIND_TEXT_FUNCTION: i64 = -204;
pub const HOLDS_TEXT_FUNCTION: i64 = -205;
pub const STARTS_TEXT_FUNCTION: i64 = -206;
pub const CUT_FOUND_FUNCTION: i64 = -207;
pub const ENDS_TEXT_FUNCTION: i64 = -208;
pub const FIND_ANY_CASE_FUNCTION: i64 = -209;
pub const FIND_LAST_FUNCTION: i64 = -210;
pub const FIND_LAST_ANY_CASE_FUNCTION: i64 = -211;
pub const CUT_FOUND_ALIAS_FUNCTION: i64 = -212;
pub const CUT_ANY_CASE_FUNCTION: i64 = -213;
pub const CUT_LAST_FUNCTION: i64 = -214;
pub const COMPARE_TEXTS_FUNCTION: i64 = -215;
pub const COMPARE_STARTS_FUNCTION: i64 = -216;
pub const COMPARE_ANY_CASE_FUNCTION: i64 = -217;
pub const COMPARE_STARTS_ANY_CASE_FUNCTION: i64 = -218;
pub const COLLATE_FUNCTION: i64 = -219;
pub const COMPARE_NATURALLY_FUNCTION: i64 = -220;
pub const COMPARE_NATURALLY_ANY_CASE_FUNCTION: i64 = -221;
pub const COMPARE_PART_FUNCTION: i64 = -222;
pub const COUNT_FOUND_FUNCTION: i64 = -223;
pub const REPLACE_PART_FUNCTION: i64 = -224;
pub const COUNT_START_IN_FUNCTION: i64 = -225;
pub const COUNT_START_OUT_FUNCTION: i64 = -226;
pub const CUT_AT_ANY_FUNCTION: i64 = -227;
pub const READ_TOKEN_FUNCTION: i64 = -228;
pub const COUNT_WORDS_FUNCTION: i64 = -229;
pub const COUNT_BYTES_FUNCTION: i64 = -230;
pub const READ_BYTE_FUNCTION: i64 = -231;
pub const CREATE_BYTE_FUNCTION: i64 = -232;
pub const COMPARE_VERSIONS_FUNCTION: i64 = -233;
/// PHP's functions that change a string (epic 20, story 4): `text_changes.rs`
/// has them.
pub const FIRST_CHANGE_FUNCTION: i64 = TRIM_BOTH_FUNCTION;
pub const TRIM_BOTH_FUNCTION: i64 = -234;
pub const JOIN_ITEMS_FUNCTION: i64 = -235;
pub const TRANSLATE_TEXT_FUNCTION: i64 = -236;
pub const REPLACE_TEXTS_FUNCTION: i64 = -237;
pub const TRIM_START_FUNCTION: i64 = -238;
pub const TRIM_END_FUNCTION: i64 = -239;
pub const TRIM_END_ALIAS_FUNCTION: i64 = -240;
pub const REPLACE_ANY_CASE_FUNCTION: i64 = -241;
pub const PAD_TEXT_FUNCTION: i64 = -242;
pub const REPEAT_TEXT_FUNCTION: i64 = -243;
pub const REVERSE_TEXT_FUNCTION: i64 = -244;
pub const LOWER_TEXT_FUNCTION: i64 = -245;
pub const UPPER_TEXT_FUNCTION: i64 = -246;
pub const UPPER_FIRST_FUNCTION: i64 = -247;
pub const LOWER_FIRST_FUNCTION: i64 = -248;
pub const UPPER_WORDS_FUNCTION: i64 = -249;
pub const WRAP_WORDS_FUNCTION: i64 = -250;
pub const BREAK_LINES_FUNCTION: i64 = -251;
pub const SPLIT_CHUNKS_FUNCTION: i64 = -252;
pub const JOIN_ITEMS_ALIAS_FUNCTION: i64 = -253;
pub const SPLIT_TEXT_FUNCTION: i64 = -254;
pub const LIST_PIECES_FUNCTION: i64 = -255;
pub const SHUFFLE_TEXT_FUNCTION: i64 = -256;
pub const INCREMENT_TEXT_FUNCTION: i64 = -257;
pub const DECREMENT_TEXT_FUNCTION: i64 = -258;
pub const COUNT_ALIKE_FUNCTION: i64 = -259;
pub const MEASURE_DISTANCE_FUNCTION: i64 = -260;
pub const SOUND_CODE_FUNCTION: i64 = -261;
pub const PHONE_CODE_FUNCTION: i64 = -262;
pub const ROTATE_LETTERS_FUNCTION: i64 = -263;
pub const REORDER_HEBREW_FUNCTION: i64 = -264;
pub const STRIP_TAGS_FUNCTION: i64 = -265;
pub const READ_FIELDS_FUNCTION: i64 = -266;
/// `str_replace` and `str_ireplace` with a variable for how many they
/// replaced, and `similar_text` with one for the percentage. They get that
/// variable's value as the last one, for a stack trace, and give an array of
/// what the function gives and of what the variable gets. No name finds them.
pub const COUNT_REPLACED_FUNCTION: i64 = -267;
pub const COUNT_REPLACED_ANY_CASE_FUNCTION: i64 = -268;
pub const MEASURE_ALIKE_FUNCTION: i64 = -269;
const LAST_CHANGE_FUNCTION: i64 = MEASURE_ALIKE_FUNCTION;
/// The first six of story 3 and the first four of story 4 where the script
/// names the function itself, in the same order: PHP has instructions for
/// these calls. They read a variable only once all the values are worked
/// out, and show the values in an error as they were given; that of `strlen`
/// shows no call. No name finds them.
pub const NAMED_TEXT_LENGTH_FUNCTION: i64 = -270;
pub const NAMED_CUT_TEXT_FUNCTION: i64 = -271;
pub const NAMED_FIND_TEXT_FUNCTION: i64 = -272;
pub const NAMED_HOLDS_TEXT_FUNCTION: i64 = -273;
pub const NAMED_STARTS_TEXT_FUNCTION: i64 = -274;
pub const NAMED_CUT_FOUND_FUNCTION: i64 = -275;
pub const NAMED_TRIM_BOTH_FUNCTION: i64 = -276;
pub const NAMED_JOIN_ITEMS_FUNCTION: i64 = -277;
pub const NAMED_TRANSLATE_TEXT_FUNCTION: i64 = -278;
pub const NAMED_REPLACE_TEXTS_FUNCTION: i64 = -279;
/// How many those are. After them they are once more, for a call with a
/// variable that has no value: PHP shows no call in an error then.
const NAMED_PART_COUNT: i64 = NAMED_TEXT_LENGTH_FUNCTION - NAMED_REPLACE_TEXTS_FUNCTION + 1;
/// How many of them are of story 3.
const NAMED_LOOK_COUNT: i64 = NAMED_TEXT_LENGTH_FUNCTION - NAMED_CUT_FOUND_FUNCTION + 1;
const LAST_PART_FUNCTION: i64 = NAMED_REPLACE_TEXTS_FUNCTION - NAMED_PART_COUNT;
#[cfg(not(nphp_lacks_numbers))]
const LAST_NAMED_FUNCTION: i64 = LAST_PART_FUNCTION;
/// The runtime every program carries calls no function on numbers, nor one
/// after those: their pieces have their names.
#[cfg(nphp_lacks_numbers)]
const LAST_NAMED_FUNCTION: i64 = FIRST_NUMBER_FUNCTION + 1;
pub const CURRENT_FUNCTION: i64 = -36;
/// `pos`, the same as `current`.
pub const POSITION_FUNCTION: i64 = -37;
pub const KEY_FUNCTION: i64 = -38;
pub const NEXT_FUNCTION: i64 = -39;
pub const PREVIOUS_FUNCTION: i64 = -40;
pub const RESET_FUNCTION: i64 = -41;
pub const END_FUNCTION: i64 = -42;
pub const ARRAY_CALL_FUNCTION: i64 = -43;
pub const LIST_ARGUMENTS_FUNCTION: i64 = -44;
/// Not a function of PHP: `name(...$values)`, a call of the function whose
/// number is the first value, with the elements of the second.
pub const SPREAD_CALL: i64 = -45;
/// `call_user_func_array(name, $values)`, as [`SPREAD_CALL`].
pub const SPREAD_ARRAY_CALL: i64 = -46;
pub const COMPACT_FUNCTION: i64 = -47;
pub const EXTRACT_FUNCTION: i64 = -48;
pub const DEFINED_VARIABLES_FUNCTION: i64 = -49;
pub const INCLUDED_FILES_FUNCTION: i64 = -50;
/// `get_required_files`, the same as `get_included_files`.
pub const REQUIRED_FILES_FUNCTION: i64 = -51;
pub const DEFINED_FUNCTIONS_FUNCTION: i64 = -52;
pub const DEFINED_CONSTANTS_FUNCTION: i64 = -53;

/// What a function that works on the variables of the scope that calls it
/// does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ScopeUse {
    /// `compact`.
    CollectNames = 0,
    /// `extract`.
    ExtractArray = 1,
    /// `get_defined_vars`.
    ListVariables = 2,
}

impl ScopeUse {
    /// What the function of a number does; `None` for the others.
    pub fn find_use(function_number: i64) -> Option<ScopeUse> {
        Some(match function_number {
            COMPACT_FUNCTION => ScopeUse::CollectNames,
            EXTRACT_FUNCTION => ScopeUse::ExtractArray,
            DEFINED_VARIABLES_FUNCTION => ScopeUse::ListVariables,
            _ => return None,
        })
    }

    /// The use of a number, as compiled code gives it.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_number(use_number: u64) -> Option<ScopeUse> {
        ScopeUse::find_use(COMPACT_FUNCTION.wrapping_sub_unsigned(use_number))
    }

    /// The function's number: the uses are in the order of theirs.
    pub fn find_function(self) -> i64 {
        COMPACT_FUNCTION - self as i64
    }
}

/// What a function does with an array's own pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PointerUse {
    /// `current`.
    ReadValue = 0,
    /// `pos`.
    ReadPosition = 1,
    /// `key`.
    ReadKey = 2,
    /// `next`.
    MoveNext = 3,
    /// `prev`.
    MovePrevious = 4,
    /// `reset`.
    MoveFirst = 5,
    /// `end`.
    MoveLast = 6,
}

impl PointerUse {
    /// What the function of a number does; `None` for the others.
    pub fn find_use(function_number: i64) -> Option<PointerUse> {
        Some(match function_number {
            CURRENT_FUNCTION => PointerUse::ReadValue,
            POSITION_FUNCTION => PointerUse::ReadPosition,
            KEY_FUNCTION => PointerUse::ReadKey,
            NEXT_FUNCTION => PointerUse::MoveNext,
            PREVIOUS_FUNCTION => PointerUse::MovePrevious,
            RESET_FUNCTION => PointerUse::MoveFirst,
            END_FUNCTION => PointerUse::MoveLast,
            _ => return None,
        })
    }

    /// The use of a number, as compiled code gives it.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_number(use_number: u8) -> Option<PointerUse> {
        PointerUse::find_use(CURRENT_FUNCTION - i64::from(use_number))
    }

    /// The function's number: the uses are in the order of theirs.
    pub fn find_function(self) -> i64 {
        CURRENT_FUNCTION - self as i64
    }

    /// Whether the pointer goes to another element: PHP takes the array by
    /// reference then.
    pub fn is_moving(self) -> bool {
        self as u8 >= PointerUse::MoveNext as u8
    }

    /// Where PHP says something is wrong with what it is given.
    pub fn find_spot(self) -> ArgumentSpot {
        ArgumentSpot {
            function_name: find_own_name(self.find_function()).unwrap_or("?"),
            argument_number: 1,
            parameter_name: "array",
        }
    }

    /// PHP's TypeError for a value that is no array.
    pub fn refuse_value(self, value_view: ValueView<'_>) -> OperationFailure {
        OperationFailure::UnsupportedArgument(
            self.find_spot(),
            "array",
            find_given_name(value_view),
        )
    }

    /// PHP's warning when `call_user_func` gives an array to a function
    /// that takes it by reference.
    pub fn write_value_warning(self, message_writer: &mut impl Write) -> core::fmt::Result {
        write_value_warning(self.find_spot(), message_writer)
    }

    /// A call of one that moves the pointer by a name in a variable: PHP
    /// gives it the variable itself there too, which nphp can't yet.
    pub fn refuse_dynamic_call(self) -> FunctionFailure<'static> {
        FunctionFailure::MissingForm(match self {
            PointerUse::MovePrevious => "prev() called by a name in a variable",
            PointerUse::MoveFirst => "reset() called by a name in a variable",
            PointerUse::MoveLast => "end() called by a name in a variable",
            _ => "next() called by a name in a variable",
        })
    }
}

/// PHP's warning when `call_user_func` gives a value to a function that
/// takes a variable by reference.
pub fn write_value_warning(
    argument_spot: ArgumentSpot,
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    argument_spot.write_start(message_writer)?;
    message_writer.write_str(" must be passed by reference, value given")
}

/// PHP's error for a call of a function that changes an array by a name in
/// a variable: it gives it the variable itself there too, which nphp can't
/// yet.
#[cold]
fn refuse_change_name(function_number: i64) -> FunctionFailure<'static> {
    FunctionFailure::MissingForm(match function_number {
        PUSH_VALUES_FUNCTION => "array_push() called by a name in a variable",
        POP_VALUE_FUNCTION => "array_pop() called by a name in a variable",
        SHIFT_VALUE_FUNCTION => "array_shift() called by a name in a variable",
        UNSHIFT_VALUES_FUNCTION => "array_unshift() called by a name in a variable",
        _ => "array_splice() called by a name in a variable",
    })
}

/// The error of a function that changes a variable it is given, called by a
/// name that is found while the script runs: PHP gives it the variable
/// itself there too, which nphp can't yet.
pub fn find_dynamic_refusal(
    function_number: i64,
    find_kind: FindKind,
) -> Option<FunctionFailure<'static>> {
    if function_number == SET_TYPE_FUNCTION {
        let is_check = matches!(find_kind, FindKind::ExistsCheck | FindKind::CallableCheck);
        return (!is_check).then_some(FunctionFailure::MissingForm(
            "settype() called by a name in a variable, or by another function",
        ));
    }
    if is_changing_function(function_number) && find_kind == FindKind::VariableCall {
        return Some(refuse_change_name(function_number));
    }
    PointerUse::find_use(function_number)
        .filter(|pointer_use| find_kind == FindKind::VariableCall && pointer_use.is_moving())
        .map(PointerUse::refuse_dynamic_call)
}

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
pub const OWN_FUNCTION_ITEMS: [(&str, i64); 219] = [
    ("rand", RAND_FUNCTION),
    ("function_exists", EXISTS_FUNCTION),
    ("is_callable", CALLABLE_FUNCTION),
    ("call_user_func", USER_CALL_FUNCTION),
    ("func_num_args", COUNT_ARGUMENTS_FUNCTION),
    ("func_get_arg", READ_ARGUMENT_FUNCTION),
    ("define", DEFINE_FUNCTION),
    ("defined", DEFINED_FUNCTION),
    ("constant", CONSTANT_FUNCTION),
    ("error_reporting", ERROR_REPORTING_FUNCTION),
    ("trigger_error", TRIGGER_ERROR_FUNCTION),
    ("user_error", USER_ERROR_FUNCTION),
    ("error_log", ERROR_LOG_FUNCTION),
    ("set_error_handler", SET_HANDLER_FUNCTION),
    ("restore_error_handler", RESTORE_HANDLER_FUNCTION),
    ("get_error_handler", GET_HANDLER_FUNCTION),
    ("register_shutdown_function", REGISTER_SHUTDOWN_FUNCTION),
    ("ini_get", INI_GET_FUNCTION),
    ("ini_set", INI_SET_FUNCTION),
    ("ini_alter", INI_ALTER_FUNCTION),
    ("ini_restore", INI_RESTORE_FUNCTION),
    ("get_cfg_var", CONFIG_VALUE_FUNCTION),
    ("php_ini_loaded_file", LOADED_FILE_FUNCTION),
    ("php_ini_scanned_files", SCANNED_FILES_FUNCTION),
    ("ini_parse_quantity", PARSE_QUANTITY_FUNCTION),
    ("memory_get_usage", MEMORY_USAGE_FUNCTION),
    ("memory_get_peak_usage", PEAK_USAGE_FUNCTION),
    ("memory_reset_peak_usage", RESET_PEAK_FUNCTION),
    ("set_time_limit", TIME_LIMIT_FUNCTION),
    ("exit", EXIT_FUNCTION),
    ("die", DIE_FUNCTION),
    ("count", COUNT_FUNCTION),
    ("sizeof", SIZE_FUNCTION),
    ("current", CURRENT_FUNCTION),
    ("pos", POSITION_FUNCTION),
    ("key", KEY_FUNCTION),
    ("next", NEXT_FUNCTION),
    ("prev", PREVIOUS_FUNCTION),
    ("reset", RESET_FUNCTION),
    ("end", END_FUNCTION),
    ("call_user_func_array", ARRAY_CALL_FUNCTION),
    ("func_get_args", LIST_ARGUMENTS_FUNCTION),
    ("compact", COMPACT_FUNCTION),
    ("extract", EXTRACT_FUNCTION),
    ("get_defined_vars", DEFINED_VARIABLES_FUNCTION),
    ("get_included_files", INCLUDED_FILES_FUNCTION),
    ("get_required_files", REQUIRED_FILES_FUNCTION),
    ("get_defined_functions", DEFINED_FUNCTIONS_FUNCTION),
    ("get_defined_constants", DEFINED_CONSTANTS_FUNCTION),
    ("abs", ABSOLUTE_FUNCTION),
    ("ceil", ROUND_UP_FUNCTION),
    ("floor", ROUND_DOWN_FUNCTION),
    ("round", ROUND_FUNCTION),
    ("sqrt", SQUARE_ROOT_FUNCTION),
    ("pow", RAISE_FUNCTION),
    ("fpow", RAISE_FLOAT_FUNCTION),
    ("intdiv", DIVIDE_WHOLE_FUNCTION),
    ("fmod", REMAINDER_FUNCTION),
    ("fdiv", DIVIDE_FLOAT_FUNCTION),
    ("exp", EXPONENTIAL_FUNCTION),
    ("log", NATURAL_LOG_FUNCTION),
    ("log10", COMMON_LOG_FUNCTION),
    ("pi", PI_VALUE_FUNCTION),
    ("hypot", HYPOTENUSE_FUNCTION),
    ("deg2rad", TO_RADIANS_FUNCTION),
    ("rad2deg", TO_DEGREES_FUNCTION),
    ("min", LEAST_FUNCTION),
    ("max", GREATEST_FUNCTION),
    ("is_finite", IS_FINITE_FUNCTION),
    ("is_infinite", IS_INFINITE_FUNCTION),
    ("is_nan", IS_NAN_FUNCTION),
    ("bindec", READ_BINARY_FUNCTION),
    ("decbin", WRITE_BINARY_FUNCTION),
    ("hexdec", READ_HEX_FUNCTION),
    ("dechex", WRITE_HEX_FUNCTION),
    ("octdec", READ_OCTAL_FUNCTION),
    ("decoct", WRITE_OCTAL_FUNCTION),
    ("base_convert", CONVERT_BASE_FUNCTION),
    ("mt_rand", MERSENNE_RAND_FUNCTION),
    ("mt_srand", MERSENNE_SEED_FUNCTION),
    ("srand", SEED_FUNCTION),
    ("random_int", SECURE_INTEGER_FUNCTION),
    ("random_bytes", SECURE_BYTES_FUNCTION),
    ("getrandmax", LARGEST_RAND_FUNCTION),
    ("mt_getrandmax", LARGEST_MERSENNE_FUNCTION),
    ("lcg_value", COMBINED_FRACTION_FUNCTION),
    ("is_array", IS_ARRAY_FUNCTION),
    ("is_bool", IS_BOOL_FUNCTION),
    ("is_double", IS_DOUBLE_FUNCTION),
    ("is_float", IS_FLOAT_FUNCTION),
    ("is_int", IS_INT_FUNCTION),
    ("is_integer", IS_INTEGER_FUNCTION),
    ("is_long", IS_LONG_FUNCTION),
    ("is_null", IS_NULL_FUNCTION),
    ("is_numeric", IS_NUMERIC_FUNCTION),
    ("is_object", IS_OBJECT_FUNCTION),
    ("is_resource", IS_RESOURCE_FUNCTION),
    ("is_scalar", IS_SCALAR_FUNCTION),
    ("is_string", IS_STRING_FUNCTION),
    ("is_countable", IS_COUNTABLE_FUNCTION),
    ("is_iterable", IS_ITERABLE_FUNCTION),
    ("gettype", GET_TYPE_FUNCTION),
    ("get_debug_type", GET_DEBUG_TYPE_FUNCTION),
    ("intval", INTEGER_VALUE_FUNCTION),
    ("floatval", FLOAT_VALUE_FUNCTION),
    ("doubleval", DOUBLE_VALUE_FUNCTION),
    ("boolval", BOOLEAN_VALUE_FUNCTION),
    ("strval", TEXT_VALUE_FUNCTION),
    ("settype", SET_TYPE_FUNCTION),
    ("var_dump", DUMP_VALUE_FUNCTION),
    ("print_r", PRINT_VALUE_FUNCTION),
    ("var_export", EXPORT_VALUE_FUNCTION),
    ("printf", PRINT_FORMAT_FUNCTION),
    ("sprintf", FORMAT_TEXT_FUNCTION),
    ("vprintf", PRINT_LIST_FUNCTION),
    ("vsprintf", FORMAT_LIST_FUNCTION),
    ("number_format", FORMAT_NUMBER_FUNCTION),
    ("sscanf", SCAN_TEXT_FUNCTION),
    ("strlen", TEXT_LENGTH_FUNCTION),
    ("substr", CUT_TEXT_FUNCTION),
    ("strpos", FIND_TEXT_FUNCTION),
    ("str_contains", HOLDS_TEXT_FUNCTION),
    ("str_starts_with", STARTS_TEXT_FUNCTION),
    ("strstr", CUT_FOUND_FUNCTION),
    ("str_ends_with", ENDS_TEXT_FUNCTION),
    ("stripos", FIND_ANY_CASE_FUNCTION),
    ("strrpos", FIND_LAST_FUNCTION),
    ("strripos", FIND_LAST_ANY_CASE_FUNCTION),
    ("strchr", CUT_FOUND_ALIAS_FUNCTION),
    ("stristr", CUT_ANY_CASE_FUNCTION),
    ("strrchr", CUT_LAST_FUNCTION),
    ("strcmp", COMPARE_TEXTS_FUNCTION),
    ("strncmp", COMPARE_STARTS_FUNCTION),
    ("strcasecmp", COMPARE_ANY_CASE_FUNCTION),
    ("strncasecmp", COMPARE_STARTS_ANY_CASE_FUNCTION),
    ("strcoll", COLLATE_FUNCTION),
    ("strnatcmp", COMPARE_NATURALLY_FUNCTION),
    ("strnatcasecmp", COMPARE_NATURALLY_ANY_CASE_FUNCTION),
    ("substr_compare", COMPARE_PART_FUNCTION),
    ("substr_count", COUNT_FOUND_FUNCTION),
    ("substr_replace", REPLACE_PART_FUNCTION),
    ("strspn", COUNT_START_IN_FUNCTION),
    ("strcspn", COUNT_START_OUT_FUNCTION),
    ("strpbrk", CUT_AT_ANY_FUNCTION),
    ("strtok", READ_TOKEN_FUNCTION),
    ("str_word_count", COUNT_WORDS_FUNCTION),
    ("count_chars", COUNT_BYTES_FUNCTION),
    ("ord", READ_BYTE_FUNCTION),
    ("chr", CREATE_BYTE_FUNCTION),
    ("version_compare", COMPARE_VERSIONS_FUNCTION),
    ("trim", TRIM_BOTH_FUNCTION),
    ("implode", JOIN_ITEMS_FUNCTION),
    ("strtr", TRANSLATE_TEXT_FUNCTION),
    ("str_replace", REPLACE_TEXTS_FUNCTION),
    ("ltrim", TRIM_START_FUNCTION),
    ("rtrim", TRIM_END_FUNCTION),
    ("chop", TRIM_END_ALIAS_FUNCTION),
    ("str_ireplace", REPLACE_ANY_CASE_FUNCTION),
    ("str_pad", PAD_TEXT_FUNCTION),
    ("str_repeat", REPEAT_TEXT_FUNCTION),
    ("strrev", REVERSE_TEXT_FUNCTION),
    ("strtolower", LOWER_TEXT_FUNCTION),
    ("strtoupper", UPPER_TEXT_FUNCTION),
    ("ucfirst", UPPER_FIRST_FUNCTION),
    ("lcfirst", LOWER_FIRST_FUNCTION),
    ("ucwords", UPPER_WORDS_FUNCTION),
    ("wordwrap", WRAP_WORDS_FUNCTION),
    ("nl2br", BREAK_LINES_FUNCTION),
    ("chunk_split", SPLIT_CHUNKS_FUNCTION),
    ("join", JOIN_ITEMS_ALIAS_FUNCTION),
    ("explode", SPLIT_TEXT_FUNCTION),
    ("str_split", LIST_PIECES_FUNCTION),
    ("str_shuffle", SHUFFLE_TEXT_FUNCTION),
    ("str_increment", INCREMENT_TEXT_FUNCTION),
    ("str_decrement", DECREMENT_TEXT_FUNCTION),
    ("similar_text", COUNT_ALIKE_FUNCTION),
    ("levenshtein", MEASURE_DISTANCE_FUNCTION),
    ("soundex", SOUND_CODE_FUNCTION),
    ("metaphone", PHONE_CODE_FUNCTION),
    ("str_rot13", ROTATE_LETTERS_FUNCTION),
    ("hebrev", REORDER_HEBREW_FUNCTION),
    ("strip_tags", STRIP_TAGS_FUNCTION),
    ("str_getcsv", READ_FIELDS_FUNCTION),
    ("in_array", IN_ARRAY_FUNCTION),
    ("array_search", SEARCH_FUNCTION),
    ("array_key_exists", HAS_KEY_FUNCTION),
    ("key_exists", KEY_EXISTS_FUNCTION),
    ("array_keys", LIST_KEYS_FUNCTION),
    ("array_values", LIST_VALUES_FUNCTION),
    ("array_key_first", FIRST_KEY_FUNCTION),
    ("array_key_last", LAST_KEY_FUNCTION),
    ("array_first", FIRST_VALUE_FUNCTION),
    ("array_last", LAST_VALUE_FUNCTION),
    ("array_is_list", IS_LIST_FUNCTION),
    ("array_count_values", COUNT_VALUES_FUNCTION),
    ("array_sum", SUM_FUNCTION),
    ("array_product", PRODUCT_FUNCTION),
    ("array_column", COLUMN_FUNCTION),
    ("array_rand", PICK_KEYS_FUNCTION),
    ("range", RANGE_FUNCTION),
    ("array_merge", MERGE_FUNCTION),
    ("array_merge_recursive", MERGE_DEEP_FUNCTION),
    ("array_replace", REPLACE_ITEMS_FUNCTION),
    ("array_replace_recursive", REPLACE_DEEP_FUNCTION),
    ("array_combine", COMBINE_FUNCTION),
    ("array_fill", FILL_LIST_FUNCTION),
    ("array_fill_keys", FILL_KEYS_FUNCTION),
    ("array_pad", PAD_ARRAY_FUNCTION),
    ("array_flip", FLIP_ARRAY_FUNCTION),
    ("array_slice", SLICE_ARRAY_FUNCTION),
    ("array_chunk", CHUNK_ARRAY_FUNCTION),
    ("array_reverse", REVERSE_ARRAY_FUNCTION),
    ("array_unique", UNIQUE_VALUES_FUNCTION),
    ("array_change_key_case", CHANGE_CASE_FUNCTION),
    ("array_push", PUSH_VALUES_FUNCTION),
    ("array_pop", POP_VALUE_FUNCTION),
    ("array_shift", SHIFT_VALUE_FUNCTION),
    ("array_unshift", UNSHIFT_VALUES_FUNCTION),
    ("array_splice", SPLICE_ARRAY_FUNCTION),
];

/// A parameter of one of nphp's own functions, as PHP names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnParameter {
    pub parameter_name: &'static str,
    pub default_value: OwnDefault,
}

impl OwnParameter {
    const fn create_parameter(
        parameter_name: &'static str,
        default_value: OwnDefault,
    ) -> OwnParameter {
        OwnParameter {
            parameter_name,
            default_value,
        }
    }
}

/// What a parameter of one of nphp's own functions holds when a call
/// that gives a later one by name leaves it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnDefault {
    /// Each call must give it a value.
    MustPass,
    /// It may be left out only at the end: PHP doesn't say what it holds.
    UnknownValue,
    NullValue,
    FalseValue,
    TrueValue,
    IntegerNumber(i64),
    TextBytes(&'static [u8]),
    /// `...$args`: any number of values, and those whose names no
    /// parameter has.
    RestValues,
}

impl OwnDefault {
    /// The value itself; `None` when there is none to give.
    pub fn view_value(self) -> Option<ValueView<'static>> {
        match self {
            OwnDefault::MustPass | OwnDefault::UnknownValue | OwnDefault::RestValues => None,
            OwnDefault::NullValue => Some(ValueView::NullValue),
            OwnDefault::FalseValue => Some(ValueView::BooleanValue(false)),
            OwnDefault::TrueValue => Some(ValueView::BooleanValue(true)),
            OwnDefault::TextBytes(text_bytes) => Some(ValueView::TextBytes(text_bytes)),
            OwnDefault::IntegerNumber(integer_value) => {
                Some(ValueView::IntegerNumber(integer_value))
            }
        }
    }
}

/// The parameters of one of nphp's own functions, as PHP 8.5.13 declares
/// them (none for a function that takes no values).
pub fn list_own_parameters(function_number: i64) -> &'static [OwnParameter] {
    match function_number {
        RAND_FUNCTION | MERSENNE_RAND_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("min", OwnDefault::UnknownValue),
                    OwnParameter::create_parameter("max", OwnDefault::UnknownValue),
                ]
            }
        }
        EXISTS_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "function",
                    OwnDefault::MustPass,
                )]
            }
        }
        CALLABLE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("syntax_only", OwnDefault::FalseValue),
                    OwnParameter::create_parameter("callable_name", OwnDefault::NullValue),
                ]
            }
        }
        USER_CALL_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("callback", OwnDefault::MustPass),
                    OwnParameter::create_parameter("args", OwnDefault::RestValues),
                ]
            }
        }
        READ_ARGUMENT_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "position",
                    OwnDefault::MustPass,
                )]
            }
        }
        DEFINE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("constant_name", OwnDefault::MustPass),
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("case_insensitive", OwnDefault::FalseValue),
                ]
            }
        }
        DEFINED_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "constant_name",
                    OwnDefault::MustPass,
                )]
            }
        }
        CONSTANT_FUNCTION => {
            const { &[OwnParameter::create_parameter("name", OwnDefault::MustPass)] }
        }
        ERROR_REPORTING_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "error_level",
                    OwnDefault::NullValue,
                )]
            }
        }
        TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("message", OwnDefault::MustPass),
                    OwnParameter::create_parameter("error_level", OwnDefault::IntegerNumber(1024)),
                ]
            }
        }
        ERROR_LOG_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("message", OwnDefault::MustPass),
                    OwnParameter::create_parameter("message_type", OwnDefault::IntegerNumber(0)),
                    OwnParameter::create_parameter("destination", OwnDefault::NullValue),
                    OwnParameter::create_parameter("additional_headers", OwnDefault::NullValue),
                ]
            }
        }
        SET_HANDLER_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("callback", OwnDefault::MustPass),
                    OwnParameter::create_parameter(
                        "error_levels",
                        OwnDefault::IntegerNumber(30719),
                    ),
                ]
            }
        }
        ARRAY_CALL_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("callback", OwnDefault::MustPass),
                    OwnParameter::create_parameter("args", OwnDefault::MustPass),
                ]
            }
        }
        REGISTER_SHUTDOWN_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("callback", OwnDefault::MustPass),
                    OwnParameter::create_parameter("args", OwnDefault::RestValues),
                ]
            }
        }
        INI_GET_FUNCTION | INI_RESTORE_FUNCTION | CONFIG_VALUE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "option",
                    OwnDefault::MustPass,
                )]
            }
        }
        INI_SET_FUNCTION | INI_ALTER_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("option", OwnDefault::MustPass),
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                ]
            }
        }
        PARSE_QUANTITY_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "shorthand",
                    OwnDefault::MustPass,
                )]
            }
        }
        MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "real_usage",
                    OwnDefault::FalseValue,
                )]
            }
        }
        TIME_LIMIT_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "seconds",
                    OwnDefault::MustPass,
                )]
            }
        }
        EXIT_FUNCTION | DIE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "status",
                    OwnDefault::IntegerNumber(0),
                )]
            }
        }
        COUNT_FUNCTION | SIZE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("mode", OwnDefault::IntegerNumber(0)),
                ]
            }
        }
        CURRENT_FUNCTION | POSITION_FUNCTION | KEY_FUNCTION | NEXT_FUNCTION | PREVIOUS_FUNCTION
        | RESET_FUNCTION | END_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "array",
                    OwnDefault::MustPass,
                )]
            }
        }
        COMPACT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("var_name", OwnDefault::MustPass),
                    OwnParameter::create_parameter("var_names", OwnDefault::RestValues),
                ]
            }
        }
        EXTRACT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    // `EXTR_OVERWRITE`.
                    OwnParameter::create_parameter("flags", OwnDefault::IntegerNumber(0)),
                    OwnParameter::create_parameter("prefix", OwnDefault::TextBytes(b"")),
                ]
            }
        }
        DEFINED_FUNCTIONS_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "exclude_disabled",
                    OwnDefault::TrueValue,
                )]
            }
        }
        DEFINED_CONSTANTS_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "categorize",
                    OwnDefault::FalseValue,
                )]
            }
        }
        ABSOLUTE_FUNCTION
        | ROUND_UP_FUNCTION
        | ROUND_DOWN_FUNCTION
        | SQUARE_ROOT_FUNCTION
        | EXPONENTIAL_FUNCTION
        | COMMON_LOG_FUNCTION
        | TO_RADIANS_FUNCTION
        | TO_DEGREES_FUNCTION
        | IS_FINITE_FUNCTION
        | IS_INFINITE_FUNCTION
        | IS_NAN_FUNCTION
        | WRITE_BINARY_FUNCTION
        | WRITE_HEX_FUNCTION
        | WRITE_OCTAL_FUNCTION => {
            const { &[OwnParameter::create_parameter("num", OwnDefault::MustPass)] }
        }
        ROUND_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("num", OwnDefault::MustPass),
                    OwnParameter::create_parameter("precision", OwnDefault::IntegerNumber(0)),
                    OwnParameter::create_parameter("mode", OwnDefault::UnknownValue),
                ]
            }
        }
        RAISE_FUNCTION | RAISE_FLOAT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("num", OwnDefault::MustPass),
                    OwnParameter::create_parameter("exponent", OwnDefault::MustPass),
                ]
            }
        }
        DIVIDE_WHOLE_FUNCTION | REMAINDER_FUNCTION | DIVIDE_FLOAT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("num1", OwnDefault::MustPass),
                    OwnParameter::create_parameter("num2", OwnDefault::MustPass),
                ]
            }
        }
        NATURAL_LOG_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("num", OwnDefault::MustPass),
                    OwnParameter::create_parameter("base", OwnDefault::UnknownValue),
                ]
            }
        }
        HYPOTENUSE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("x", OwnDefault::MustPass),
                    OwnParameter::create_parameter("y", OwnDefault::MustPass),
                ]
            }
        }
        INTEGER_VALUE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("base", OwnDefault::IntegerNumber(10)),
                ]
            }
        }
        SET_TYPE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("var", OwnDefault::MustPass),
                    OwnParameter::create_parameter("type", OwnDefault::MustPass),
                ]
            }
        }
        TEXT_VALUE_FUNCTION..=FIRST_TYPE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "value",
                    OwnDefault::MustPass,
                )]
            }
        }
        LEAST_FUNCTION | GREATEST_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("values", OwnDefault::RestValues),
                ]
            }
        }
        READ_BINARY_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "binary_string",
                    OwnDefault::MustPass,
                )]
            }
        }
        READ_HEX_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "hex_string",
                    OwnDefault::MustPass,
                )]
            }
        }
        READ_OCTAL_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "octal_string",
                    OwnDefault::MustPass,
                )]
            }
        }
        CONVERT_BASE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("num", OwnDefault::MustPass),
                    OwnParameter::create_parameter("from_base", OwnDefault::MustPass),
                    OwnParameter::create_parameter("to_base", OwnDefault::MustPass),
                ]
            }
        }
        MERSENNE_SEED_FUNCTION | SEED_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("seed", OwnDefault::NullValue),
                    OwnParameter::create_parameter("mode", OwnDefault::IntegerNumber(0)),
                ]
            }
        }
        SECURE_INTEGER_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("min", OwnDefault::MustPass),
                    OwnParameter::create_parameter("max", OwnDefault::MustPass),
                ]
            }
        }
        SECURE_BYTES_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "length",
                    OwnDefault::MustPass,
                )]
            }
        }
        DUMP_VALUE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("values", OwnDefault::RestValues),
                ]
            }
        }
        PRINT_VALUE_FUNCTION | EXPORT_VALUE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                    OwnParameter::create_parameter("return", OwnDefault::FalseValue),
                ]
            }
        }
        PRINT_FORMAT_FUNCTION | FORMAT_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("format", OwnDefault::MustPass),
                    OwnParameter::create_parameter("values", OwnDefault::RestValues),
                ]
            }
        }
        PRINT_LIST_FUNCTION | FORMAT_LIST_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("format", OwnDefault::MustPass),
                    OwnParameter::create_parameter("values", OwnDefault::MustPass),
                ]
            }
        }
        FORMAT_NUMBER_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("num", OwnDefault::MustPass),
                    OwnParameter::create_parameter("decimals", OwnDefault::IntegerNumber(0)),
                    // `null` is as good as the default there.
                    OwnParameter::create_parameter("decimal_separator", OwnDefault::NullValue),
                    OwnParameter::create_parameter("thousands_separator", OwnDefault::NullValue),
                ]
            }
        }
        SCAN_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("format", OwnDefault::MustPass),
                    OwnParameter::create_parameter("vars", OwnDefault::RestValues),
                ]
            }
        }
        TEXT_LENGTH_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "string",
                    OwnDefault::MustPass,
                )]
            }
        }
        CUT_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                ]
            }
        }
        FIND_TEXT_FUNCTION
        | FIND_ANY_CASE_FUNCTION
        | FIND_LAST_FUNCTION
        | FIND_LAST_ANY_CASE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("haystack", OwnDefault::MustPass),
                    OwnParameter::create_parameter("needle", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::IntegerNumber(0)),
                ]
            }
        }
        HOLDS_TEXT_FUNCTION | STARTS_TEXT_FUNCTION | ENDS_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("haystack", OwnDefault::MustPass),
                    OwnParameter::create_parameter("needle", OwnDefault::MustPass),
                ]
            }
        }
        CUT_FOUND_FUNCTION
        | CUT_FOUND_ALIAS_FUNCTION
        | CUT_ANY_CASE_FUNCTION
        | CUT_LAST_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("haystack", OwnDefault::MustPass),
                    OwnParameter::create_parameter("needle", OwnDefault::MustPass),
                    OwnParameter::create_parameter("before_needle", OwnDefault::FalseValue),
                ]
            }
        }
        COMPARE_TEXTS_FUNCTION
        | COMPARE_ANY_CASE_FUNCTION
        | COLLATE_FUNCTION
        | COMPARE_NATURALLY_FUNCTION
        | COMPARE_NATURALLY_ANY_CASE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string1", OwnDefault::MustPass),
                    OwnParameter::create_parameter("string2", OwnDefault::MustPass),
                ]
            }
        }
        COMPARE_STARTS_FUNCTION | COMPARE_STARTS_ANY_CASE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string1", OwnDefault::MustPass),
                    OwnParameter::create_parameter("string2", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::MustPass),
                ]
            }
        }
        COMPARE_PART_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("haystack", OwnDefault::MustPass),
                    OwnParameter::create_parameter("needle", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                    OwnParameter::create_parameter("case_insensitive", OwnDefault::FalseValue),
                ]
            }
        }
        COUNT_FOUND_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("haystack", OwnDefault::MustPass),
                    OwnParameter::create_parameter("needle", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::IntegerNumber(0)),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                ]
            }
        }
        REPLACE_PART_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("replace", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                ]
            }
        }
        COUNT_START_IN_FUNCTION | COUNT_START_OUT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("characters", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::IntegerNumber(0)),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                ]
            }
        }
        CUT_AT_ANY_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("characters", OwnDefault::MustPass),
                ]
            }
        }
        READ_TOKEN_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("token", OwnDefault::NullValue),
                ]
            }
        }
        COUNT_WORDS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("format", OwnDefault::IntegerNumber(0)),
                    OwnParameter::create_parameter("characters", OwnDefault::NullValue),
                ]
            }
        }
        COUNT_BYTES_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("mode", OwnDefault::IntegerNumber(0)),
                ]
            }
        }
        READ_BYTE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "character",
                    OwnDefault::MustPass,
                )]
            }
        }
        CREATE_BYTE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "codepoint",
                    OwnDefault::MustPass,
                )]
            }
        }
        COMPARE_VERSIONS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("version1", OwnDefault::MustPass),
                    OwnParameter::create_parameter("version2", OwnDefault::MustPass),
                    OwnParameter::create_parameter("operator", OwnDefault::NullValue),
                ]
            }
        }
        TRIM_BOTH_FUNCTION | TRIM_START_FUNCTION | TRIM_END_FUNCTION | TRIM_END_ALIAS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter(
                        "characters",
                        OwnDefault::TextBytes(b" \n\r\t\x0B\0"),
                    ),
                ]
            }
        }
        JOIN_ITEMS_FUNCTION | JOIN_ITEMS_ALIAS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("separator", OwnDefault::MustPass),
                    OwnParameter::create_parameter("array", OwnDefault::NullValue),
                ]
            }
        }
        TRANSLATE_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("from", OwnDefault::MustPass),
                    OwnParameter::create_parameter("to", OwnDefault::NullValue),
                ]
            }
        }
        REPLACE_TEXTS_FUNCTION | REPLACE_ANY_CASE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("search", OwnDefault::MustPass),
                    OwnParameter::create_parameter("replace", OwnDefault::MustPass),
                    OwnParameter::create_parameter("subject", OwnDefault::MustPass),
                    OwnParameter::create_parameter("count", OwnDefault::NullValue),
                ]
            }
        }
        PAD_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::MustPass),
                    OwnParameter::create_parameter("pad_string", OwnDefault::TextBytes(b" ")),
                    OwnParameter::create_parameter("pad_type", OwnDefault::IntegerNumber(1)),
                ]
            }
        }
        REPEAT_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("times", OwnDefault::MustPass),
                ]
            }
        }
        REVERSE_TEXT_FUNCTION
        | LOWER_TEXT_FUNCTION
        | UPPER_TEXT_FUNCTION
        | UPPER_FIRST_FUNCTION
        | LOWER_FIRST_FUNCTION
        | SHUFFLE_TEXT_FUNCTION
        | INCREMENT_TEXT_FUNCTION
        | DECREMENT_TEXT_FUNCTION
        | SOUND_CODE_FUNCTION
        | ROTATE_LETTERS_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "string",
                    OwnDefault::MustPass,
                )]
            }
        }
        UPPER_WORDS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter(
                        "separators",
                        OwnDefault::TextBytes(b" \t\r\n\x0C\x0B"),
                    ),
                ]
            }
        }
        WRAP_WORDS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("width", OwnDefault::IntegerNumber(75)),
                    OwnParameter::create_parameter("break", OwnDefault::TextBytes(b"\n")),
                    OwnParameter::create_parameter("cut_long_words", OwnDefault::FalseValue),
                ]
            }
        }
        BREAK_LINES_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("use_xhtml", OwnDefault::TrueValue),
                ]
            }
        }
        SPLIT_CHUNKS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::IntegerNumber(76)),
                    OwnParameter::create_parameter("separator", OwnDefault::TextBytes(b"\r\n")),
                ]
            }
        }
        SPLIT_TEXT_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("separator", OwnDefault::MustPass),
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("limit", OwnDefault::IntegerNumber(i64::MAX)),
                ]
            }
        }
        LIST_PIECES_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::IntegerNumber(1)),
                ]
            }
        }
        COUNT_ALIKE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string1", OwnDefault::MustPass),
                    OwnParameter::create_parameter("string2", OwnDefault::MustPass),
                    OwnParameter::create_parameter("percent", OwnDefault::NullValue),
                ]
            }
        }
        MEASURE_DISTANCE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string1", OwnDefault::MustPass),
                    OwnParameter::create_parameter("string2", OwnDefault::MustPass),
                    OwnParameter::create_parameter("insertion_cost", OwnDefault::IntegerNumber(1)),
                    OwnParameter::create_parameter(
                        "replacement_cost",
                        OwnDefault::IntegerNumber(1),
                    ),
                    OwnParameter::create_parameter("deletion_cost", OwnDefault::IntegerNumber(1)),
                ]
            }
        }
        PHONE_CODE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("max_phonemes", OwnDefault::IntegerNumber(0)),
                ]
            }
        }
        REORDER_HEBREW_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter(
                        "max_chars_per_line",
                        OwnDefault::IntegerNumber(0),
                    ),
                ]
            }
        }
        STRIP_TAGS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("allowed_tags", OwnDefault::NullValue),
                ]
            }
        }
        READ_FIELDS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("string", OwnDefault::MustPass),
                    OwnParameter::create_parameter("separator", OwnDefault::TextBytes(b",")),
                    OwnParameter::create_parameter("enclosure", OwnDefault::TextBytes(b"\"")),
                    OwnParameter::create_parameter("escape", OwnDefault::TextBytes(b"\\")),
                ]
            }
        }
        IN_ARRAY_FUNCTION | SEARCH_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("needle", OwnDefault::MustPass),
                    OwnParameter::create_parameter("haystack", OwnDefault::MustPass),
                    OwnParameter::create_parameter("strict", OwnDefault::FalseValue),
                ]
            }
        }
        HAS_KEY_FUNCTION | KEY_EXISTS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("key", OwnDefault::MustPass),
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                ]
            }
        }
        LIST_KEYS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("filter_value", OwnDefault::UnknownValue),
                    OwnParameter::create_parameter("strict", OwnDefault::FalseValue),
                ]
            }
        }
        LIST_VALUES_FUNCTION
        | FIRST_KEY_FUNCTION
        | LAST_KEY_FUNCTION
        | FIRST_VALUE_FUNCTION
        | LAST_VALUE_FUNCTION
        | IS_LIST_FUNCTION
        | COUNT_VALUES_FUNCTION
        | SUM_FUNCTION
        | PRODUCT_FUNCTION
        | FLIP_ARRAY_FUNCTION
        | POP_VALUE_FUNCTION
        | SHIFT_VALUE_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "array",
                    OwnDefault::MustPass,
                )]
            }
        }
        COLUMN_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("column_key", OwnDefault::MustPass),
                    OwnParameter::create_parameter("index_key", OwnDefault::NullValue),
                ]
            }
        }
        PICK_KEYS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("num", OwnDefault::IntegerNumber(1)),
                ]
            }
        }
        MERGE_FUNCTION | MERGE_DEEP_FUNCTION => {
            const {
                &[OwnParameter::create_parameter(
                    "arrays",
                    OwnDefault::RestValues,
                )]
            }
        }
        REPLACE_ITEMS_FUNCTION | REPLACE_DEEP_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("replacements", OwnDefault::RestValues),
                ]
            }
        }
        COMBINE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("keys", OwnDefault::MustPass),
                    OwnParameter::create_parameter("values", OwnDefault::MustPass),
                ]
            }
        }
        FILL_LIST_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("start_index", OwnDefault::MustPass),
                    OwnParameter::create_parameter("count", OwnDefault::MustPass),
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                ]
            }
        }
        FILL_KEYS_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("keys", OwnDefault::MustPass),
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                ]
            }
        }
        PAD_ARRAY_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::MustPass),
                    OwnParameter::create_parameter("value", OwnDefault::MustPass),
                ]
            }
        }
        SLICE_ARRAY_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                    OwnParameter::create_parameter("preserve_keys", OwnDefault::FalseValue),
                ]
            }
        }
        CHUNK_ARRAY_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::MustPass),
                    OwnParameter::create_parameter("preserve_keys", OwnDefault::FalseValue),
                ]
            }
        }
        REVERSE_ARRAY_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("preserve_keys", OwnDefault::FalseValue),
                ]
            }
        }
        UNIQUE_VALUES_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("flags", OwnDefault::IntegerNumber(2)),
                ]
            }
        }
        CHANGE_CASE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("case", OwnDefault::IntegerNumber(0)),
                ]
            }
        }
        PUSH_VALUES_FUNCTION | UNSHIFT_VALUES_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("values", OwnDefault::RestValues),
                ]
            }
        }
        SPLICE_ARRAY_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("array", OwnDefault::MustPass),
                    OwnParameter::create_parameter("offset", OwnDefault::MustPass),
                    OwnParameter::create_parameter("length", OwnDefault::NullValue),
                    // PHP says `[]`, which `null` is taken for.
                    OwnParameter::create_parameter("replacement", OwnDefault::NullValue),
                ]
            }
        }
        RANGE_FUNCTION => {
            const {
                &[
                    OwnParameter::create_parameter("start", OwnDefault::MustPass),
                    OwnParameter::create_parameter("end", OwnDefault::MustPass),
                    OwnParameter::create_parameter("step", OwnDefault::IntegerNumber(1)),
                ]
            }
        }
        _ => &[],
    }
}

/// The parameters of nphp's own function `lower_name`.
#[allow(dead_code)]
pub fn find_own_parameters(lower_name: &str) -> &'static [OwnParameter] {
    OWN_FUNCTION_ITEMS
        .iter()
        .find(|(own_name, _)| *own_name == lower_name)
        .map_or(&[], |&(_, own_number)| list_own_parameters(own_number))
}

/// Where a value given by name goes in a call of one of nphp's own
/// functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterPlace {
    /// The parameter with that name, by its place in the list.
    KnownParameter(u32),
    /// Among the values of `...$args`, with its name.
    RestValue,
}

/// Where a value named `argument_name` goes in a call of nphp's own
/// function `function_number`; `None` when no parameter has that name.
pub fn find_own_place(function_number: i64, argument_name: &[u8]) -> Option<ParameterPlace> {
    let own_parameters = list_own_parameters(function_number);
    let has_rest = own_parameters
        .last()
        .is_some_and(|own_parameter| own_parameter.default_value == OwnDefault::RestValues);
    own_parameters
        .iter()
        .position(|own_parameter| {
            own_parameter.parameter_name.as_bytes() == argument_name
                && own_parameter.default_value != OwnDefault::RestValues
        })
        .map(|parameter_index| ParameterPlace::KnownParameter(parameter_index as u32))
        .or(has_rest.then_some(ParameterPlace::RestValue))
}

/// What a parameter of nphp's own function `function_number` that a call
/// left out before one it gave holds, or why the call fails.
pub fn find_own_default(
    function_number: i64,
    parameter_index: u32,
) -> Result<ValueView<'static>, FunctionFailure<'static>> {
    let own_parameter = list_own_parameters(function_number)[parameter_index as usize];
    own_parameter.default_value.view_value().ok_or_else(|| {
        let argument_spot = ArgumentSpot {
            function_name: find_own_name(function_number).unwrap_or("?"),
            argument_number: parameter_index as u8 + 1,
            parameter_name: own_parameter.parameter_name,
        };
        if own_parameter.default_value == OwnDefault::UnknownValue {
            FunctionFailure::UnknownDefault(argument_spot)
        } else {
            FunctionFailure::ArgumentMissing(argument_spot)
        }
    })
}

/// Says at once, for most names (in any case), that none of nphp's own
/// functions has it: a name a script asks about is most often its own.
pub static OWN_NAME_FILTER: NameFilter = NameFilter::create_from_items(&OWN_FUNCTION_ITEMS);

/// The names of [`OWN_FUNCTION_ITEMS`] one after the other, by their
/// functions' numbers, and where each starts: a table of strings would
/// take 2 KB of every compiled program, this one takes a few hundred bytes.
static OWN_NAME_TEXT: [u8; join_own_names().0] = {
    let (text_length, joined_bytes, _) = join_own_names();
    let mut name_text = [0; join_own_names().0];
    let mut byte_index = 0;
    while byte_index < text_length {
        name_text[byte_index] = joined_bytes[byte_index];
        byte_index += 1;
    }
    name_text
};
static OWN_NAME_STARTS: [u16; OWN_START_COUNT] = join_own_names().2;
/// One start for each number down to the last one with a name, for 0, and
/// for where the last name ends.
const OWN_START_COUNT: usize = (2 - LAST_NAMED_FUNCTION) as usize;

/// Whether a function is one of `number_functions.rs`, which checks how
/// many values it gets itself: they are all after the first one, and
/// `rand` with any number of values but two.
#[inline]
pub fn is_number_function(function_number: i64, argument_count: u32) -> bool {
    (LAST_NUMBER_FUNCTION..=FIRST_NUMBER_FUNCTION).contains(&function_number)
        || (function_number == RAND_FUNCTION && argument_count != 2)
}

/// Whether a function is one for the handler of messages, or for
/// settings, limits and memory in use, which interpreter mode does in a
/// few steps.
#[inline(always)]
pub const fn is_handler_function(function_number: i64) -> bool {
    matches!(
        function_number,
        SET_HANDLER_FUNCTION
            | GET_HANDLER_FUNCTION
            | RESTORE_HANDLER_FUNCTION
            | TRIGGER_ERROR_FUNCTION
            | USER_ERROR_FUNCTION
            | INI_GET_FUNCTION
            | INI_SET_FUNCTION
            | INI_ALTER_FUNCTION
            | INI_RESTORE_FUNCTION
            | TIME_LIMIT_FUNCTION
            | ERROR_REPORTING_FUNCTION
            | PARSE_QUANTITY_FUNCTION
            | MEMORY_USAGE_FUNCTION
            | PEAK_USAGE_FUNCTION
    )
}

/// Whether a function is one of `array_functions.rs`, which checks how
/// many values it gets itself.
#[inline]
pub fn is_array_function(function_number: i64) -> bool {
    (LAST_ARRAY_FUNCTION..=FIRST_ARRAY_FUNCTION).contains(&function_number)
}

/// Whether a function on arrays is one of the looks (`array_looks.rs`).
#[inline(always)]
pub const fn is_array_look(function_number: i64) -> bool {
    matches!(function_number, JOINED_KEY_LOOK..=PLAN_KEYS_LOOK)
}

/// Whether a function on arrays gives a new array, which may take the block
/// of the one its value takes the place of.
#[inline(always)]
pub const fn gives_new_array(function_number: i64) -> bool {
    matches!(
        function_number,
        LIST_KEYS_FUNCTION
            | LIST_VALUES_FUNCTION
            | COUNT_VALUES_FUNCTION
            | COLUMN_FUNCTION
            | PICK_KEYS_FUNCTION
            | RANGE_FUNCTION
            | CHANGE_CASE_FUNCTION..=MERGE_FUNCTION
    )
}

/// Whether it is a join of an array with elements written in the call
/// ([`MERGE_LISTED_JOIN`]).
#[inline(always)]
pub const fn is_written_join(function_number: i64) -> bool {
    matches!(function_number, REPLACE_KEYED_JOIN..=MERGE_LISTED_JOIN)
}

/// Whether a function changes the array of the variable that is its first
/// value (`array_push` and the others).
#[inline(always)]
pub const fn is_changing_function(function_number: i64) -> bool {
    matches!(
        function_number,
        SPLICE_ARRAY_FUNCTION..=PUSH_VALUES_FUNCTION
    )
}

/// Their names, in the order of their numbers, from
/// [`PUSH_VALUES_FUNCTION`] down: one text, as a list of strings takes 16
/// more bytes for each in the runtime every program carries.
const CHANGING_NAME_TEXT: &str = "array_pusharray_poparray_shiftarray_unshiftarray_splice";

/// Where each of them starts in that text, and where the last one ends.
const CHANGING_NAME_STARTS: [u8; 6] = [0, 10, 19, 30, 43, 55];

/// One of these names, by its place among them.
fn find_changing_name(name_index: usize) -> Option<&'static str> {
    let name_start = *CHANGING_NAME_STARTS.get(name_index)?;
    let name_end = *CHANGING_NAME_STARTS.get(name_index + 1)?;
    CHANGING_NAME_TEXT.get(usize::from(name_start)..usize::from(name_end))
}

/// The same by the function's name, in lower case.
pub fn is_changing_name(lower_name: &str) -> bool {
    (0..CHANGING_NAME_STARTS.len())
        .any(|name_index| find_changing_name(name_index) == Some(lower_name))
}

/// PHP's Error for what is no variable, given to a function that takes one
/// by reference.
pub fn refuse_plain_value(function_number: i64) -> OperationFailure {
    // The runtime every program carries has no other names of functions on
    // arrays.
    let changing_name = usize::try_from(PUSH_VALUES_FUNCTION - function_number)
        .ok()
        .and_then(find_changing_name);
    OperationFailure::ValueByReference(ArgumentSpot {
        function_name: changing_name
            .or_else(|| find_own_name(function_number))
            .unwrap_or("?"),
        argument_number: 1,
        parameter_name: "array",
    })
}

/// The number of a function the script names itself where it calls it
/// with `argument_count` values.
#[inline]
pub fn find_named_number(function_number: i64, argument_count: u32) -> i64 {
    match (function_number, argument_count) {
        (LEAST_FUNCTION, 2) => LEAST_PAIR_FUNCTION,
        (GREATEST_FUNCTION, 2) => GREATEST_PAIR_FUNCTION,
        (HAS_KEY_FUNCTION, 2) => NAMED_KEY_FUNCTION,
        (IN_ARRAY_FUNCTION, 2 | 3) => NAMED_SEARCH_FUNCTION,
        #[cfg(not(nphp_lacks_numbers))]
        (TEXT_LENGTH_FUNCTION, 1)
        | (CUT_TEXT_FUNCTION | FIND_TEXT_FUNCTION | CUT_FOUND_FUNCTION, 2 | 3)
        | (HOLDS_TEXT_FUNCTION | STARTS_TEXT_FUNCTION, 2) => {
            NAMED_TEXT_LENGTH_FUNCTION - (FIRST_PART_FUNCTION - function_number)
        }
        #[cfg(not(nphp_lacks_numbers))]
        (TRIM_BOTH_FUNCTION | JOIN_ITEMS_FUNCTION, 1 | 2)
        | (TRANSLATE_TEXT_FUNCTION, 2 | 3)
        | (REPLACE_TEXTS_FUNCTION, 3) => {
            NAMED_TRIM_BOTH_FUNCTION - (FIRST_CHANGE_FUNCTION - function_number)
        }
        _ => function_number,
    }
}

/// Whether a function reads a variable given to it only once its other
/// value is worked out: `min($a, $a = 5)` is 5. PHP calls `min` and `max`
/// of two values with an instruction of their own, as an operator.
#[inline]
pub fn reads_values_late(function_number: i64) -> bool {
    matches!(
        function_number,
        LEAST_PAIR_FUNCTION | GREATEST_PAIR_FUNCTION | NAMED_KEY_FUNCTION | NAMED_SEARCH_FUNCTION
    ) || is_named_part(function_number)
}

/// The number of one of nphp's own functions, by its name in lower case.
pub fn find_own_number(lower_name: &str) -> Option<i64> {
    OWN_FUNCTION_ITEMS
        .iter()
        .find(|(own_name, _)| *own_name == lower_name)
        .map(|&(_, own_number)| own_number)
}

/// Whether PHP's stack traces show no call for a function's error or
/// warning: what runs it is an instruction of the code that calls it.
#[inline]
pub fn is_unshown_call(function_number: i64) -> bool {
    matches!(
        function_number,
        NAMED_KEY_FUNCTION
            | UNSET_KEY_FUNCTION
            | UNSET_SEARCH_FUNCTION
            | NAMED_TEXT_LENGTH_FUNCTION
            | LAST_PART_FUNCTION..NAMED_REPLACE_TEXTS_FUNCTION
    )
}

/// Whether a function gives a part of its first string, or a string that is
/// often only cast or compared, as `(int) trim($text)`: compiled code does
/// that with no string made of it (`runtime/texts_runtime.rs`).
pub fn is_cut_part(function_number: i64) -> bool {
    matches!(
        find_part_number(function_number),
        CUT_TEXT_FUNCTION
            | CUT_FOUND_FUNCTION
            | CUT_FOUND_ALIAS_FUNCTION
            | CUT_ANY_CASE_FUNCTION
            | CUT_LAST_FUNCTION
            | CUT_AT_ANY_FUNCTION
            | TRIM_BOTH_FUNCTION
            | TRIM_START_FUNCTION
            | TRIM_END_FUNCTION
            | TRIM_END_ALIAS_FUNCTION
            | REPLACE_TEXTS_FUNCTION
            | PAD_TEXT_FUNCTION
            | LOWER_TEXT_FUNCTION
            | UPPER_TEXT_FUNCTION
    )
}

/// Whether the function prints a value, formats one, or is one of
/// `text_parts.rs`.
#[inline]
pub fn is_text_function(function_number: i64) -> bool {
    (LAST_NAMED_FUNCTION..=FIRST_TEXT_FUNCTION).contains(&function_number)
}

/// Whether a function is one of `text_parts.rs`.
#[inline(always)]
pub const fn is_part_function(function_number: i64) -> bool {
    matches!(function_number, LAST_PART_FUNCTION..=FIRST_PART_FUNCTION)
}

/// Whether it is one of them that the script names itself.
#[inline(always)]
pub const fn is_named_part(function_number: i64) -> bool {
    matches!(
        function_number,
        LAST_PART_FUNCTION..=NAMED_TEXT_LENGTH_FUNCTION
    )
}

/// The number of a call the script names, once a variable of it has no
/// value.
#[inline(always)]
pub const fn find_unset_part(function_number: i64) -> i64 {
    match function_number {
        NAMED_REPLACE_TEXTS_FUNCTION..=NAMED_TEXT_LENGTH_FUNCTION => {
            function_number - NAMED_PART_COUNT
        }
        _ => function_number,
    }
}

/// The number of one of them that a name finds.
#[inline(always)]
pub const fn find_part_number(function_number: i64) -> i64 {
    if !is_named_part(function_number) {
        return function_number;
    }
    let named_index = (NAMED_TEXT_LENGTH_FUNCTION - function_number) % NAMED_PART_COUNT;
    if named_index < NAMED_LOOK_COUNT {
        FIRST_PART_FUNCTION - named_index
    } else {
        FIRST_CHANGE_FUNCTION - (named_index - NAMED_LOOK_COUNT)
    }
}

/// Whether a function, by the number a name finds, is one of
/// `text_changes.rs`.
#[inline(always)]
pub const fn is_change_function(part_number: i64) -> bool {
    matches!(part_number, LAST_CHANGE_FUNCTION..=FIRST_CHANGE_FUNCTION)
}

/// The number of a function with a variable for a second result, for the one
/// the script calls and how many values it gives; `None` for any other call.
pub fn find_pair_number(function_number: i64, argument_count: usize) -> Option<i64> {
    Some(match (function_number, argument_count) {
        (REPLACE_TEXTS_FUNCTION, 4) => COUNT_REPLACED_FUNCTION,
        (REPLACE_ANY_CASE_FUNCTION, 4) => COUNT_REPLACED_ANY_CASE_FUNCTION,
        (COUNT_ALIKE_FUNCTION, 3) => MEASURE_ALIKE_FUNCTION,
        _ => return None,
    })
}

/// Whether a function is one a call has only by its number: it gives an
/// array the call is taken apart from.
#[inline(always)]
pub const fn gives_results(function_number: i64) -> bool {
    matches!(
        function_number,
        SCAN_VARIABLES_FUNCTION
            | COUNT_REPLACED_FUNCTION
            | COUNT_REPLACED_ANY_CASE_FUNCTION
            | MEASURE_ALIKE_FUNCTION
    )
}

/// Whether a name in lower case is that of a function that checks how many
/// values it gets itself: one on numbers, on arrays or that formats.
pub fn is_checked_name(lower_name: &str) -> bool {
    lower_name == "rand"
        || OWN_FUNCTION_ITEMS.iter().any(|&(own_name, own_number)| {
            own_name == lower_name
                && (is_number_function(own_number, 0)
                    || is_array_function(own_number)
                    || is_text_function(own_number))
        })
}

/// What [`OWN_NAME_TEXT`] and [`OWN_NAME_STARTS`] are made from: the text's
/// length, the text and the starts. A number with no function has an empty
/// name.
const fn join_own_names() -> (usize, [u8; 4096], [u16; OWN_START_COUNT]) {
    let mut joined_bytes = [0; 4096];
    let mut name_starts = [0; OWN_START_COUNT];
    let mut text_length = 0;
    let mut name_index = 0;
    while name_index < OWN_START_COUNT - 1 {
        name_starts[name_index] = text_length as u16;
        let own_name = find_listed_name(-(name_index as i64));
        let mut byte_index = 0;
        while byte_index < own_name.len() {
            joined_bytes[text_length] = own_name.as_bytes()[byte_index];
            text_length += 1;
            byte_index += 1;
        }
        name_index += 1;
    }
    name_starts[OWN_START_COUNT - 1] = text_length as u16;
    (text_length, joined_bytes, name_starts)
}

/// The name [`OWN_FUNCTION_ITEMS`] has for a number, or an empty one.
const fn find_listed_name(function_number: i64) -> &'static str {
    match function_number {
        LEAST_PAIR_FUNCTION => return "min",
        GREATEST_PAIR_FUNCTION => return "max",
        NAMED_KEY_FUNCTION | UNSET_KEY_FUNCTION => return "array_key_exists",
        NAMED_SEARCH_FUNCTION | UNSET_SEARCH_FUNCTION => return "in_array",
        SCAN_VARIABLES_FUNCTION => return "sscanf",
        COUNT_REPLACED_FUNCTION => return "str_replace",
        COUNT_REPLACED_ANY_CASE_FUNCTION => return "str_ireplace",
        MEASURE_ALIKE_FUNCTION => return "similar_text",
        _ if is_named_part(function_number) => {
            return find_listed_name(find_part_number(function_number));
        }
        _ => {}
    }
    // From the last one on: the last name listed for a number is its own.
    let mut item_index = OWN_FUNCTION_ITEMS.len();
    while item_index > 0 {
        item_index -= 1;
        let (own_name, own_number) = OWN_FUNCTION_ITEMS[item_index];
        assert!(own_number < 0);
        assert!(cfg!(nphp_lacks_numbers) || own_number >= LAST_NAMED_FUNCTION);
        if own_number == function_number {
            return own_name;
        }
    }
    ""
}

/// The name of one of nphp's own functions, by its number: every call of
/// one asks, so it is one look in a table.
pub fn find_own_name(function_number: i64) -> Option<&'static str> {
    let name_index = usize::try_from(function_number.checked_neg()?).ok()?;
    let [name_start, name_end] = *OWN_NAME_STARTS.get(name_index..)?.first_chunk()?;
    if name_start == name_end {
        return None;
    }
    // Safety: the starts are places in the text, between whole names.
    Some(unsafe {
        core::str::from_utf8_unchecked(
            OWN_NAME_TEXT.get_unchecked(usize::from(name_start)..usize::from(name_end)),
        )
    })
}

/// Whether PHP 8.5.13 has a constant of its own of this name. They exist,
/// so `define` can't make them, and nphp doesn't have all their values yet.
#[allow(dead_code)]
pub fn is_php_constant(constant_name: &[u8]) -> bool {
    static NAME_FILTER: NameFilter = NameFilter::create_filter(name_lists::CONSTANT_NAMES);
    NAME_FILTER.may_have(constant_name)
        && find_sorted_line(name_lists::view_constant_names(), constant_name)
}

/// Whether PHP 8.5.13 has a built-in function of this name, in lower case:
/// a search of the whole list, for a name a [`NameFilter`] let through. A
/// call to one of them that nphp doesn't have is refused before the script
/// runs, where a call to a function no file declares stops the script when
/// it is reached, as in PHP; a script can't declare a function of the same
/// name.
#[allow(dead_code)]
pub fn has_php_function(lower_name: &[u8]) -> bool {
    find_sorted_line(name_lists::view_function_names(), lower_name)
}

/// Whether `text_bytes`, lines sorted by their bytes (each ending with a
/// newline), has the line `wanted_line`: a search that halves the text,
/// with no memory taken.
pub fn find_sorted_line(text_bytes: &[u8], wanted_line: &[u8]) -> bool {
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

/// Says at once, for most names, that a list of lines doesn't have them,
/// in letters of any case: most names a script uses are its own, and
/// [`find_sorted_line`] looks at a dozen places for each.
pub struct NameFilter {
    /// One bit for each hash a line of the list has.
    hash_bits: [u64; NameFilter::WORD_COUNT],
}

impl NameFilter {
    const WORD_COUNT: usize = 256;
    const START_HASH: u64 = 0x811C_9DC5;
    /// `0x20` in each byte: letters that differ only in case count as
    /// the same.
    const CASE_BITS: u64 = 0x2020_2020_2020_2020;

    /// The filter for `sorted_text`, worked out when nphp is compiled.
    pub const fn create_filter(sorted_text: &str) -> NameFilter {
        let text_bytes = sorted_text.as_bytes();
        let mut hash_bits = [0; NameFilter::WORD_COUNT];
        let mut line_start = 0;
        let mut byte_index = 0;
        while byte_index < text_bytes.len() {
            if text_bytes[byte_index] == b'\n' {
                let line_bytes = text_bytes
                    .split_at(line_start)
                    .1
                    .split_at(byte_index - line_start)
                    .0;
                let bit_index = NameFilter::find_bit(NameFilter::hash_name(line_bytes));
                hash_bits[bit_index / 64] |= 1 << (bit_index % 64);
                line_start = byte_index + 1;
            }
            byte_index += 1;
        }
        NameFilter { hash_bits }
    }

    /// The filter for the names of `name_items`, worked out when nphp is
    /// compiled.
    pub const fn create_from_items(name_items: &[(&str, i64)]) -> NameFilter {
        let mut hash_bits = [0; NameFilter::WORD_COUNT];
        let mut item_index = 0;
        while item_index < name_items.len() {
            let name_hash = NameFilter::hash_name(name_items[item_index].0.as_bytes());
            let bit_index = NameFilter::find_bit(name_hash);
            hash_bits[bit_index / 64] |= 1 << (bit_index % 64);
            item_index += 1;
        }
        NameFilter { hash_bits }
    }

    /// Whether the list may have `wanted_name`; `false` is sure.
    #[inline]
    pub fn may_have(&self, wanted_name: &[u8]) -> bool {
        self.has_bit(NameFilter::find_name_bit(wanted_name))
    }

    /// Whether the list may have the name whose bit
    /// [`NameFilter::find_name_bit`] gave: one name's bit serves every
    /// filter, so a name looked for in several is hashed once.
    #[inline]
    pub fn has_bit(&self, bit_index: usize) -> bool {
        self.hash_bits[bit_index / 64] >> (bit_index % 64) & 1 == 1
    }

    /// The bit a name sets in any filter.
    #[inline]
    pub fn find_name_bit(wanted_name: &[u8]) -> usize {
        // As [`NameFilter::hash_name`], eight bytes in one load.
        let mut name_hash = NameFilter::START_HASH ^ wanted_name.len() as u64;
        let (name_pieces, last_bytes) = wanted_name.as_chunks::<8>();
        for name_piece in name_pieces {
            let piece_number = u64::from_le_bytes(*name_piece);
            name_hash = NameFilter::add_piece(name_hash, piece_number | NameFilter::CASE_BITS);
        }
        if !last_bytes.is_empty() {
            // Byte by byte: a copy would be a call where there is no libc.
            let mut piece_number = 0;
            for (byte_index, &name_byte) in last_bytes.iter().enumerate() {
                piece_number |= u64::from(name_byte | 0x20) << (8 * byte_index);
            }
            name_hash = NameFilter::add_piece(name_hash, piece_number);
        }
        NameFilter::find_bit(NameFilter::finish_hash(name_hash))
    }

    /// A name's hash, eight bytes at a time, each byte with `0x20` set.
    const fn hash_name(name_bytes: &[u8]) -> u32 {
        let mut name_hash = NameFilter::START_HASH ^ name_bytes.len() as u64;
        let mut piece_start = 0;
        while piece_start < name_bytes.len() {
            let mut piece_number = 0u64;
            let mut byte_offset = 0;
            while byte_offset < 8 && piece_start + byte_offset < name_bytes.len() {
                piece_number |=
                    ((name_bytes[piece_start + byte_offset] | 0x20) as u64) << (8 * byte_offset);
                byte_offset += 1;
            }
            name_hash = NameFilter::add_piece(name_hash, piece_number);
            piece_start += 8;
        }
        NameFilter::finish_hash(name_hash)
    }

    #[inline(always)]
    const fn add_piece(name_hash: u64, piece_number: u64) -> u64 {
        let mixed_hash = (name_hash ^ piece_number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        mixed_hash ^ (mixed_hash >> 29)
    }

    #[inline(always)]
    const fn finish_hash(name_hash: u64) -> u32 {
        (name_hash ^ (name_hash >> 32)) as u32
    }

    const fn find_bit(name_hash: u32) -> usize {
        ((name_hash ^ (name_hash >> 15)) as usize) % (NameFilter::WORD_COUNT * 64)
    }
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
    /// One of PHP's constants nphp has the value of: `true`, `false`,
    /// `null` (which PHP has as constants too) and the levels of errors
    /// (`E_ALL`).
    KnownValue(ValueView<'static>),
    /// One of PHP's own constants, which exists, and which nphp doesn't
    /// have the value of yet.
    PhpConstant,
    /// A name no constant can have that `defined` asks about
    /// (`'A::B'`): it gives `false`.
    MissingConstant,
}

/// What nphp knows of a name PHP or an extension may have a constant of.
pub enum PhpName {
    /// None of theirs.
    OtherName,
    /// One nphp doesn't have the value of yet.
    MissingValue,
    /// One of an extension.
    KnownValue(ValueView<'static>),
}

/// What the value of a constant's name names, by PHP's rules: the name
/// is the value's text (`null` is deprecated, and is the empty name);
/// `constant` and `defined` take one leading `\` off (`define` keeps
/// it); `true`, `false` and `null` in any case, and PHP's own constants
/// (`find_php_constant`), exist already.
pub fn find_named_constant<'name>(
    name_view: ValueView<'name>,
    constant_kind: ConstantKind,
    value_buffer: &'name mut ValueBuffer,
    find_php_constant: impl FnOnce(&[u8]) -> PhpName,
    notice_list: &NoticeList,
) -> Result<NamedConstant<'name>, FunctionFailure<'name>> {
    if name_view == ValueView::NullValue {
        let (function_name, parameter_name) = match constant_kind {
            ConstantKind::MakeConstant => ("define", "constant_name"),
            ConstantKind::CheckExists => ("defined", "constant_name"),
            ConstantKind::ReadValue => ("constant", "name"),
        };
        notice_list.add_notice(ValueNotice::NullArgument(
            ArgumentSpot {
                function_name,
                argument_number: 1,
                parameter_name,
            },
            "string",
        ));
    }
    let name_bytes = format_value(name_view, value_buffer, notice_list);
    let bare_name = match constant_kind {
        ConstantKind::MakeConstant => name_bytes,
        _ => name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes),
    };
    // Most names have no `:`: no pair of bytes is looked at.
    if has_matching_byte(bare_name, match_colon_bytes)
        && let Some(class_length) = bare_name
            .windows(2)
            .position(|name_pair| name_pair == b"::")
    {
        return match constant_kind {
            ConstantKind::MakeConstant => Err(FunctionFailure::ClassConstantDefined),
            ConstantKind::CheckExists => Ok(NamedConstant::MissingConstant),
            ConstantKind::ReadValue => {
                Err(FunctionFailure::ClassConstant(&bare_name[..class_length]))
            }
        };
    }
    let known_value = if bare_name.eq_ignore_ascii_case(b"true") {
        Some(ValueView::BooleanValue(true))
    } else if bare_name.eq_ignore_ascii_case(b"false") {
        Some(ValueView::BooleanValue(false))
    } else if bare_name.eq_ignore_ascii_case(b"null") {
        Some(ValueView::NullValue)
    } else if bare_name.starts_with(b"E_") {
        // The levels of errors all start so: most names are none of them.
        find_level_constant(bare_name).map(ValueView::IntegerNumber)
    } else {
        find_number_constant(bare_name)
    };
    let php_name = match known_value {
        Some(known_value) => PhpName::KnownValue(known_value),
        None => find_php_constant(bare_name),
    };
    let known_value = match php_name {
        PhpName::OtherName => return Ok(NamedConstant::ScriptConstant(bare_name)),
        PhpName::MissingValue => None,
        PhpName::KnownValue(known_value) => Some(known_value),
    };
    match (constant_kind, known_value) {
        (ConstantKind::MakeConstant, _) => Err(FunctionFailure::ConstantDefined(bare_name)),
        (ConstantKind::CheckExists, _) => Ok(NamedConstant::PhpConstant),
        (ConstantKind::ReadValue, Some(known_value)) => Ok(NamedConstant::KnownValue(known_value)),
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
    /// `set_error_handler(name)` (epic 16, story 3).
    HandlerCheck = 4,
    /// `register_shutdown_function(name)`.
    ShutdownCheck = 5,
    /// `call_user_func_array(name, $values)`.
    ArrayCall = 6,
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
            FindKind::HandlerCheck,
            FindKind::ShutdownCheck,
            FindKind::ArrayCall,
        ]
        .get(usize::from(kind_number))
        .copied()
    }
}

/// What is wrong with an array that is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackFault {
    /// Not two elements.
    WrongCount,
    /// Two, but not of the keys 0 and 1.
    MissingKeys,
    /// The first is no string.
    WrongClass,
    /// The second is no string.
    WrongMethod,
}

/// Why a function found by its name can't be called, or asked about, in
/// both modes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FunctionFailure<'name> {
    /// `$name(...)` when the value is not a string: its type.
    NotCallable(&'static str),
    /// `$name(...)` with a name no function has.
    UndefinedFunction(&'name [u8]),
    /// `call_user_func(...)` (or another function that takes a
    /// callback, by the kind of its search) with a value that is not a
    /// string.
    NoCallback(FindKind),
    /// `call_user_func(...)` (or another) with a name no function has.
    MissingCallback(&'name [u8], FindKind),
    /// A built-in function of PHP that nphp doesn't have yet.
    MissingFunction(&'name [u8]),
    /// `'Name::method'` called: the class, which doesn't exist (nphp has
    /// no classes yet), and whether `call_user_func` called it.
    MissingClass(&'name [u8], FindKind),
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
    /// A constant read that no `define` has made.
    UndefinedConstant(&'name [u8]),
    /// `define` of a constant that exists (PHP warns, and `define`
    /// gives `false`).
    ConstantDefined(&'name [u8]),
    /// `define('A::B', ...)`.
    ClassConstantDefined,
    /// `constant('A::B')`: the class, which doesn't exist.
    ClassConstant(&'name [u8]),
    /// One of PHP's own constants read (`PHP_EOL`).
    UnknownPhpConstant(&'name [u8]),
    /// More than [`MAX_CONSTANTS`] made by `define`.
    TooManyConstants,
    /// `trigger_error` with a level that is not one of the user's: the
    /// function's name.
    WrongErrorLevel(&'static str),
    /// `count` with a mode that is neither 0 nor 1: the function's number.
    WrongCountMode(i64),
    /// An array called, or given as a callback, that names no method.
    ArrayCallback(FindKind, CallbackFault),
    /// `error_log` of type 2.
    NetworkLog,
    /// `extract` with flags that are none of its own.
    WrongExtractFlags,
    /// `extract` with flags that need a prefix, and none.
    MissingPrefix,
    /// `extract` with a prefix no variable's name can start with.
    WrongPrefix,
    /// A variable `compact` or `extract` can't read or write.
    NameFailed(NameFailure<'name>),
    /// `error_log` of type 3 with no file.
    EmptyLogPath,
    /// `error_log` of type 1, which sends a mail.
    MailLog,
    /// `ini_set` of a setting nphp doesn't have yet, with another value
    /// than PHP's built-in one (epic 16, story 4): the setting's name.
    FixedSetting(&'name [u8]),
    /// A value of a type a number function's parameter doesn't take: the
    /// parameter's type, and the value's.
    WrongType(ArgumentSpot, &'static str, &'static str),
    /// A value of the right type that a number function refuses: what it
    /// must be.
    RefusedValue(ArgumentSpot, &'static str),
    /// `strval` of an object.
    ClosureText,
    /// `settype` to "resource".
    ResourceType,
    /// One of a function on arrays alone.
    #[cfg(not(nphp_lacks_arrays))]
    ArrayCall(ArrayCallFailure),
    /// Of a function that formats a value.
    #[cfg(not(nphp_lacks_texts))]
    TextCall(TextCallFailure),
    /// `intdiv(PHP_INT_MIN, -1)`.
    WholeOverflow,
    /// `base_convert` of a number too large for a float: the new base.
    InfiniteBase(i64),
    /// A value given by a name no parameter has.
    UnknownParameter(&'name [u8]),
    /// A value given by the name of a parameter that has one already.
    RepeatedParameter(&'name [u8]),
    /// A parameter of nphp's own function that a call must give, left out
    /// before one the call gave by name.
    ArgumentMissing(ArgumentSpot),
    /// The same, of one that may be left out only at the end.
    UnknownDefault(ArgumentSpot),
    /// `register_shutdown_function` with a name that is none of its own.
    ExtraNames(&'static str),
    /// An operation on the value failed.
    OperationFailed(OperationFailure),
}

/// Why a call of one of PHP's functions on arrays fails, but for what other
/// functions' calls fail for too. The pieces of a compiled program that
/// have none of these functions are built without it.
/// The errors of PHP's functions that format a value (`text_functions.rs`).
#[cfg(not(nphp_lacks_texts))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextCallFailure {
    /// ValueError with this message.
    WrongFormat(&'static str),
    /// `%y`, a letter PHP has no format for.
    UnknownLetter(u8),
    /// The same of `sscanf`.
    UnknownConversion(u8),
    /// The format asks for more values than the call has: how many of the
    /// call's it needs, and how many there are.
    MissingValues(i64, i64),
    /// The same of an array's values.
    ShortArray(i64, i64),
    /// TypeError or ValueError with these words after the value's place.
    TypeRule(ArgumentSpot, &'static str),
    ValueRule(ArgumentSpot, &'static str),
    /// `implode`, or `join`, of a string and no array: the function's name.
    MissingArray(&'static str),
    /// `str_decrement` of the first of its kind: the string.
    BelowRange(&'static [u8]),
}

#[cfg(not(nphp_lacks_texts))]
impl TextCallFailure {
    #[cold]
    fn write_message(self, message_writer: &mut impl Write) -> core::fmt::Result {
        let (message_start, wrong_letter) = match self {
            TextCallFailure::WrongFormat(error_message) => {
                return message_writer.write_str(error_message);
            }
            TextCallFailure::MissingValues(needed_count, given_count) => {
                return write!(
                    message_writer,
                    "{needed_count} arguments are required, {given_count} given"
                );
            }
            TextCallFailure::ShortArray(needed_count, given_count) => {
                return write!(
                    message_writer,
                    "The arguments array must contain {needed_count} items, {given_count} given"
                );
            }
            TextCallFailure::TypeRule(argument_spot, rule_text)
            | TextCallFailure::ValueRule(argument_spot, rule_text) => {
                argument_spot.write_start(message_writer)?;
                message_writer.write_str(" ")?;
                return message_writer.write_str(rule_text);
            }
            TextCallFailure::MissingArray(function_name) => {
                return write!(
                    message_writer,
                    "{function_name}(): If argument #1 ($separator) is of type string, \
                     argument #2 ($array) must be of type array, null given"
                );
            }
            TextCallFailure::BelowRange(text_bytes) => {
                message_writer.write_str("str_decrement(): Argument #1 ($string) \"")?;
                write_lossy_text(text_bytes, message_writer)?;
                return message_writer.write_str("\" is out of decrement range");
            }
            TextCallFailure::UnknownLetter(wrong_letter) => {
                ("Unknown format specifier \"", wrong_letter)
            }
            TextCallFailure::UnknownConversion(wrong_letter) => {
                ("Bad scan conversion character \"", wrong_letter)
            }
        };
        message_writer.write_str(message_start)?;
        // PHP's message ends at a zero byte.
        if wrong_letter != 0 {
            write_lossy_text(&[wrong_letter], message_writer)?;
            message_writer.write_str("\"")?;
        }
        Ok(())
    }
}

#[cfg(not(nphp_lacks_arrays))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrayCallFailure {
    /// A value refused for what the text says after the parameter:
    /// `range($start, $end, 0)`.
    RefusedArgument(ArgumentSpot, &'static str),
    /// `array_merge_recursive` or `array_replace_recursive` came to an
    /// array it is in.
    FoundRecursion,
    /// A key of `array_key_exists` that is an array.
    InvalidKeyType(ArgumentSpot),
    /// `range` of more numbers than an array of PHP's has room for: the
    /// two ends, the greater one first, and the step.
    LongRange(i64, i64, u64),
    LongFloatRange(f64, f64, f64),
}

#[cfg(not(nphp_lacks_arrays))]
impl ArrayCallFailure {
    fn write_text(self, message_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            ArrayCallFailure::RefusedArgument(argument_spot, rule_text) => {
                argument_spot.write_start(message_writer)?;
                write!(message_writer, " {rule_text}")
            }
            ArrayCallFailure::FoundRecursion => message_writer.write_str("Recursion detected"),
            ArrayCallFailure::InvalidKeyType(argument_spot) => {
                argument_spot.write_start(message_writer)?;
                message_writer.write_str(" must be a valid array offset type")
            }
            ArrayCallFailure::LongRange(high_number, low_number, step_number) => {
                let number_count = high_number.wrapping_sub(low_number) as u64 / step_number;
                write!(
                    message_writer,
                    "The supplied range exceeds the maximum array size by {} elements: \
                     start={low_number}, end={high_number}, step={step_number}. \
                     Calculated size: {number_count}. Maximum size: {MOST_RANGE_COUNT}.",
                    number_count - (MOST_RANGE_COUNT - 1),
                )
            }
            ArrayCallFailure::LongFloatRange(high_float, low_float, step_float) => {
                let number_count = (high_float - low_float) / step_float + 1.0;
                write!(
                    message_writer,
                    "The supplied range exceeds the maximum array size by {:.1} elements: \
                     start={low_float:.1}, end={high_float:.1}, step={step_float:.1}. \
                     Max size: {MOST_RANGE_COUNT}",
                    number_count - MOST_RANGE_COUNT as f64,
                )
            }
        }
    }
}

impl FunctionFailure<'_> {
    /// What PHP throws for it; `None` for a limit of nphp's own.
    pub fn find_thrown_class(self) -> Option<ThrownClass> {
        match self {
            FunctionFailure::NotCallable(_)
            | FunctionFailure::UndefinedFunction(_)
            | FunctionFailure::MissingClass(_, FindKind::VariableCall)
            | FunctionFailure::DynamicCall(_)
            | FunctionFailure::NoFunctionContext(_)
            | FunctionFailure::UndefinedConstant(_)
            | FunctionFailure::ArrayCallback(FindKind::VariableCall, _)
            | FunctionFailure::UnknownParameter(_)
            | FunctionFailure::RepeatedParameter(_)
            | FunctionFailure::ClosureText
            | FunctionFailure::ClassConstant(_) => Some(ThrownClass::Error),
            FunctionFailure::NoCallback(_)
            | FunctionFailure::ArrayCallback(..)
            | FunctionFailure::MissingCallback(..)
            | FunctionFailure::MissingClass(..) => Some(ThrownClass::TypeError),
            #[cfg(not(nphp_lacks_arrays))]
            FunctionFailure::ArrayCall(ArrayCallFailure::InvalidKeyType(_)) => {
                Some(ThrownClass::TypeError)
            }
            #[cfg(not(nphp_lacks_arrays))]
            FunctionFailure::ArrayCall(ArrayCallFailure::FoundRecursion) => {
                Some(ThrownClass::Error)
            }
            #[cfg(not(nphp_lacks_arrays))]
            FunctionFailure::ArrayCall(_) => Some(ThrownClass::ValueError),
            #[cfg(not(nphp_lacks_texts))]
            FunctionFailure::TextCall(
                TextCallFailure::TypeRule(..) | TextCallFailure::MissingArray(_),
            ) => Some(ThrownClass::TypeError),
            #[cfg(not(nphp_lacks_texts))]
            FunctionFailure::TextCall(TextCallFailure::MissingValues(..)) => {
                Some(ThrownClass::ArgumentCountError)
            }
            #[cfg(not(nphp_lacks_texts))]
            FunctionFailure::TextCall(_) => Some(ThrownClass::ValueError),
            FunctionFailure::WrongType(..) => Some(ThrownClass::TypeError),
            FunctionFailure::RefusedValue(..)
            | FunctionFailure::ResourceType
            | FunctionFailure::InfiniteBase(_) => Some(ThrownClass::ValueError),
            FunctionFailure::WholeOverflow => Some(ThrownClass::ArithmeticError),
            FunctionFailure::WrongCount(..)
            | FunctionFailure::ArgumentMissing(_)
            | FunctionFailure::UnknownDefault(_)
            | FunctionFailure::ExtraNames(_) => Some(ThrownClass::ArgumentCountError),
            FunctionFailure::PositionBelowZero
            | FunctionFailure::PositionPastEnd
            | FunctionFailure::ClassConstantDefined
            | FunctionFailure::WrongErrorLevel(_)
            | FunctionFailure::WrongCountMode(_)
            | FunctionFailure::NetworkLog
            | FunctionFailure::WrongExtractFlags
            | FunctionFailure::MissingPrefix
            | FunctionFailure::WrongPrefix
            | FunctionFailure::EmptyLogPath => Some(ThrownClass::ValueError),
            FunctionFailure::NameFailed(name_failure) => {
                name_failure.is_thrown_error().then_some(ThrownClass::Error)
            }
            FunctionFailure::MissingFunction(_)
            | FunctionFailure::IndirectCall(_)
            | FunctionFailure::MissingForm(_)
            | FunctionFailure::ConstantDefined(_)
            | FunctionFailure::UnknownPhpConstant(_)
            | FunctionFailure::TooManyConstants
            | FunctionFailure::MailLog
            | FunctionFailure::FixedSetting(_) => None,
            FunctionFailure::OperationFailed(operation_failure) => {
                operation_failure.find_thrown_class()
            }
        }
    }

    /// Whether PHP ends the script with a fatal error it doesn't throw.
    pub fn is_fatal(self) -> bool {
        matches!(self, FunctionFailure::OperationFailed(operation_failure) if operation_failure.is_fatal())
    }

    /// The message, as PHP gives it (nphp's own words for its limits).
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
            FunctionFailure::NotCallable(value_type) => {
                write!(message_writer, "Value of type {value_type} is not callable")
            }
            FunctionFailure::ResourceType => {
                message_writer.write_str("Cannot convert to resource type")
            }
            FunctionFailure::ClosureText => ValueNotice::ClosureText.write_message(message_writer),
            FunctionFailure::UndefinedFunction(function_name) => {
                message_writer.write_str("Call to undefined function ")?;
                write_function_name(function_name, message_writer)?;
                message_writer.write_str("()")
            }
            FunctionFailure::NoCallback(find_kind) => {
                write_callback_start(find_kind, message_writer)?;
                message_writer.write_str("no array or string given")
            }
            FunctionFailure::MissingCallback(function_name, find_kind) => {
                write_callback_start(find_kind, message_writer)?;
                message_writer.write_str("function \"")?;
                write_function_name(function_name, message_writer)?;
                message_writer.write_str("\" not found or invalid function name")
            }
            FunctionFailure::MissingFunction(function_name) => {
                message_writer.write_str("the function ")?;
                write_shown_name(function_name, message_writer)?;
                message_writer.write_str("() is not supported by nphp yet")
            }
            FunctionFailure::MissingClass(class_name, find_kind) => {
                if find_kind == FindKind::VariableCall {
                    message_writer.write_str("Class \"")?;
                } else {
                    write_callback_start(find_kind, message_writer)?;
                    message_writer.write_str("class \"")?;
                }
                write_lossy_text(class_name, message_writer)?;
                message_writer.write_str("\" not found")
            }
            FunctionFailure::DynamicCall(function_name) => {
                write!(message_writer, "Cannot call {function_name}() dynamically")
            }
            FunctionFailure::IndirectCall(function_name) => write!(
                message_writer,
                "{function_name}() called by call_user_func() is not supported by nphp yet"
            ),
            FunctionFailure::WrongCount(function_name, expected_text, given_count) => write!(
                message_writer,
                "{function_name}() expects {expected_text}, {given_count} given"
            ),
            FunctionFailure::UnknownParameter(parameter_name) => {
                message_writer.write_str("Unknown named parameter $")?;
                write_lossy_text(parameter_name, message_writer)
            }
            FunctionFailure::RepeatedParameter(parameter_name) => {
                message_writer.write_str("Named parameter $")?;
                write_lossy_text(parameter_name, message_writer)?;
                message_writer.write_str(" overwrites previous argument")
            }
            FunctionFailure::ArgumentMissing(argument_spot) => {
                argument_spot.write_start(message_writer)?;
                message_writer.write_str(" not passed")
            }
            FunctionFailure::UnknownDefault(argument_spot) => {
                argument_spot.write_start(message_writer)?;
                message_writer.write_str(
                    " must be passed explicitly, because the default value is not known",
                )
            }
            FunctionFailure::ExtraNames(function_name) => write!(
                message_writer,
                "{function_name}() does not accept unknown named parameters"
            ),
            FunctionFailure::MissingForm(form_text) => {
                write!(message_writer, "{form_text} is not supported by nphp yet")
            }
            FunctionFailure::NoFunctionContext(function_name @ "func_get_args") => write!(
                message_writer,
                "{function_name}() cannot be called from the global scope"
            ),
            FunctionFailure::NoFunctionContext(function_name) => write!(
                message_writer,
                "{function_name}() {}",
                if function_name == "func_get_arg" {
                    "cannot be called from the global scope"
                } else {
                    "must be called from a function context"
                }
            ),
            FunctionFailure::WrongExtractFlags => message_writer
                .write_str("extract(): Argument #2 ($flags) must be a valid extract type"),
            FunctionFailure::MissingPrefix => message_writer.write_str(
                "extract(): Argument #3 ($prefix) is required when using this extract type",
            ),
            FunctionFailure::WrongPrefix => message_writer
                .write_str("extract(): Argument #3 ($prefix) must be a valid identifier"),
            FunctionFailure::NameFailed(name_failure) => name_failure.write_message(message_writer),
            FunctionFailure::PositionBelowZero => message_writer.write_str(
                "func_get_arg(): Argument #1 ($position) must be greater than or equal to 0",
            ),
            FunctionFailure::PositionPastEnd => message_writer.write_str(
                "func_get_arg(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function",
            ),
            FunctionFailure::UndefinedConstant(constant_name) => {
                message_writer.write_str("Undefined constant \"")?;
                write_lossy_text(constant_name, message_writer)?;
                message_writer.write_str("\"")
            }
            FunctionFailure::ConstantDefined(constant_name) => {
                message_writer.write_str("Constant ")?;
                write_lossy_text(constant_name, message_writer)?;
                message_writer.write_str(" already defined, this will be an error in PHP 9")
            }
            FunctionFailure::ClassConstantDefined => message_writer.write_str(
                "define(): Argument #1 ($constant_name) cannot be a class constant",
            ),
            FunctionFailure::ClassConstant(class_name) => {
                message_writer.write_str("Class \"")?;
                write_lossy_text(class_name, message_writer)?;
                message_writer.write_str("\" not found")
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
            FunctionFailure::WrongErrorLevel(function_name) => write!(
                message_writer,
                "{function_name}(): Argument #2 ($error_level) must be one of E_USER_ERROR, E_USER_WARNING, E_USER_NOTICE, or E_USER_DEPRECATED"
            ),
            FunctionFailure::WrongCountMode(function_number) => write!(
                message_writer,
                "{}(): Argument #2 ($mode) must be either COUNT_NORMAL or COUNT_RECURSIVE",
                find_own_name(function_number).unwrap_or("?")
            ),
            FunctionFailure::ArrayCallback(FindKind::VariableCall, callback_fault) => {
                message_writer.write_str(match callback_fault {
                    CallbackFault::WrongCount => "Array callback must have exactly two elements",
                    CallbackFault::MissingKeys => {
                        "Array callback has to contain indices 0 and 1"
                    }
                    CallbackFault::WrongClass => {
                        "First array member is not a valid class name or object"
                    }
                    CallbackFault::WrongMethod => "Second array member is not a valid method",
                })
            }
            FunctionFailure::ArrayCallback(find_kind, callback_fault) => {
                write_callback_start(find_kind, message_writer)?;
                message_writer.write_str(match callback_fault {
                    CallbackFault::WrongCount => "array callback must have exactly two members",
                    CallbackFault::MissingKeys => {
                        "array callback has to contain indices 0 and 1"
                    }
                    CallbackFault::WrongClass => {
                        "first array member is not a valid class name or object"
                    }
                    CallbackFault::WrongMethod => "second array member is not a valid method",
                })
            }
            FunctionFailure::NetworkLog => {
                message_writer.write_str("TCP/IP option is not available for error logging")
            }
            FunctionFailure::EmptyLogPath => message_writer.write_str("Path must not be empty"),
            FunctionFailure::MailLog => message_writer
                .write_str("error_log() of message type 1 (a mail) is not supported by nphp yet"),
            FunctionFailure::FixedSetting(setting_name) => {
                message_writer.write_str("changing the setting \"")?;
                write_lossy_text(setting_name, message_writer)?;
                message_writer
                    .write_str("\" is not supported by nphp yet: nphp has PHP's built-in value of it")
            }
            FunctionFailure::WrongType(argument_spot, type_name, value_type) => {
                argument_spot.write_start(message_writer)?;
                write!(
                    message_writer,
                    " must be of type {type_name}, {value_type} given"
                )
            }
            FunctionFailure::RefusedValue(argument_spot, rule_text) => {
                argument_spot.write_start(message_writer)?;
                write!(message_writer, " must {rule_text}")
            }
            #[cfg(not(nphp_lacks_arrays))]
            FunctionFailure::ArrayCall(call_failure) => call_failure.write_text(message_writer),
            #[cfg(not(nphp_lacks_texts))]
            FunctionFailure::TextCall(call_failure) => call_failure.write_message(message_writer),
            FunctionFailure::WholeOverflow => {
                message_writer.write_str("Division of PHP_INT_MIN by -1 is not an integer")
            }
            FunctionFailure::InfiniteBase(base_number) => write!(
                message_writer,
                "An infinite value cannot be converted to base {base_number}"
            ),
            FunctionFailure::OperationFailed(operation_failure) => {
                operation_failure.write_message(message_writer)
            }
        }
    }
}

/// The level `trigger_error(message, level)` gives its message: one of
/// the user's levels (`E_USER_NOTICE` when there is no value).
pub fn find_user_level(
    function_name: &'static str,
    level_view: Option<ValueView<'_>>,
    notice_list: &NoticeList,
) -> Result<i64, FunctionFailure<'static>> {
    let Some(level_view) = level_view else {
        return Ok(E_USER_NOTICE);
    };
    let level_spot = ArgumentSpot {
        function_name,
        argument_number: 2,
        parameter_name: "error_level",
    };
    let error_level = convert_to_integer_argument(level_spot, level_view, notice_list)
        .map_err(FunctionFailure::OperationFailed)?;
    match error_level {
        E_USER_ERROR | E_USER_WARNING | E_USER_NOTICE | E_USER_DEPRECATED => Ok(error_level),
        _ => Err(FunctionFailure::WrongErrorLevel(function_name)),
    }
}

/// The text a function's parameter of type `string` gets (`null` gives
/// `""`, with a deprecation).
pub fn convert_to_text_argument<'value>(
    argument_spot: ArgumentSpot,
    value_view: ValueView<'value>,
    value_buffer: &'value mut ValueBuffer,
    notice_list: &NoticeList,
) -> &'value [u8] {
    if value_view == ValueView::NullValue {
        notice_list.add_notice(ValueNotice::NullArgument(argument_spot, "string"));
    }
    format_value(value_view, value_buffer, notice_list)
}

/// `memory_get_usage(real_usage)` and `memory_get_peak_usage(real_usage)`
/// (none: `false`): what they give, as PHP counts it with `true`, in
/// whole 2 MiB pieces.
pub fn find_usage_value(
    function_number: i64,
    real_view: Option<ValueView<'_>>,
    notice_list: &NoticeList,
) -> i64 {
    let is_real = real_view.is_some_and(|real_view| {
        if real_view == ValueView::NullValue {
            notice_list.add_notice(ValueNotice::NullArgument(
                ArgumentSpot {
                    function_name: find_own_name(function_number).unwrap_or("?"),
                    argument_number: 1,
                    parameter_name: "real_usage",
                },
                "bool",
            ));
        }
        convert_to_boolean(real_view)
    });
    let (counted_bytes, peak_bytes) = crate::script_memory::find_memory_usage();
    let usage_bytes = if function_number == PEAK_USAGE_FUNCTION {
        peak_bytes
    } else {
        counted_bytes
    };
    if is_real {
        crate::script_memory::find_real_size(usage_bytes) as i64
    } else {
        usage_bytes as i64
    }
}

/// `set_time_limit(seconds)`: the seconds, by PHP's rules for an `int`
/// parameter; the setting `max_execution_time` takes them, which starts
/// the count again (epic 16, story 6).
pub fn convert_time_limit(
    seconds_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<i64, FunctionFailure<'static>> {
    let seconds_spot = ArgumentSpot {
        function_name: "set_time_limit",
        argument_number: 1,
        parameter_name: "seconds",
    };
    convert_to_integer_argument(seconds_spot, seconds_view, notice_list)
        .map_err(FunctionFailure::OperationFailed)
}

/// `error_reporting(level)`: the new level, `None` for `null` (the
/// level stays).
pub fn convert_error_level(
    level_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Result<Option<i64>, FunctionFailure<'static>> {
    if level_view == ValueView::NullValue {
        return Ok(None);
    }
    let level_spot = ArgumentSpot {
        function_name: "error_reporting",
        argument_number: 1,
        parameter_name: "error_level",
    };
    // Whole, as the setting takes it: the level PHP keeps is its low 32
    // bits (`find_error_level`).
    convert_to_integer_argument(level_spot, level_view, notice_list)
        .map(Some)
        .map_err(FunctionFailure::OperationFailed)
}

/// Where `error_log(message, type, destination)` writes, by its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogTarget<'path> {
    /// The error stream (every type but 1, 2 and 3).
    ErrorStream,
    /// The end of this file (type 3).
    LogFile(&'path [u8]),
}

/// Where `error_log` writes, by its type (`type_view`, 0 when there is
/// none) and its destination.
pub fn find_log_target<'path>(
    type_view: Option<ValueView<'_>>,
    destination_view: Option<ValueView<'path>>,
    value_buffer: &'path mut ValueBuffer,
    notice_list: &NoticeList,
) -> Result<LogTarget<'path>, FunctionFailure<'static>> {
    let type_spot = ArgumentSpot {
        function_name: "error_log",
        argument_number: 2,
        parameter_name: "message_type",
    };
    let message_type = match type_view {
        Some(type_view) => convert_to_integer_argument(type_spot, type_view, notice_list)
            .map_err(FunctionFailure::OperationFailed)?,
        None => 0,
    };
    match message_type {
        1 => Err(FunctionFailure::MailLog),
        2 => Err(FunctionFailure::NetworkLog),
        3 => {
            let path_bytes = match destination_view {
                None | Some(ValueView::NullValue) => &[][..],
                Some(destination_view) => format_value(destination_view, value_buffer, notice_list),
            };
            if path_bytes.is_empty() {
                return Err(FunctionFailure::EmptyLogPath);
            }
            Ok(LogTarget::LogFile(path_bytes))
        }
        _ => Ok(LogTarget::ErrorStream),
    }
}

/// 1 in each byte of a number.
const BYTE_ONES: u64 = 0x0101_0101_0101_0101;

/// Whether `match_bytes`, given eight bytes of `text_bytes` at a time,
/// finds one: its result has the highest bit set of a byte that matches
/// (and of no byte when none does). A short text is read in one or two
/// loads, with no step for each byte; its missing bytes are 0, which
/// must not match.
#[inline(always)]
pub fn has_matching_byte(text_bytes: &[u8], match_bytes: impl Fn(u64) -> u64) -> bool {
    let byte_count = text_bytes.len();
    let read_number = |byte_offset: usize| {
        u64::from_le_bytes(
            text_bytes[byte_offset..byte_offset + 8]
                .try_into()
                .expect("8 bytes"),
        )
    };
    match byte_count {
        8..=16 => match_bytes(read_number(0)) | match_bytes(read_number(byte_count - 8)) != 0,
        // Read with no copy: two pieces of 4 bytes that overlap, or the
        // first, middle and last byte. A byte read twice is still one of
        // the text's.
        4..8 => {
            let read_quarter = |byte_offset: usize| {
                u64::from(u32::from_le_bytes(
                    text_bytes[byte_offset..byte_offset + 4]
                        .try_into()
                        .expect("4 bytes"),
                ))
            };
            match_bytes(read_quarter(0) | read_quarter(byte_count - 4) << 32) != 0
        }
        1..4 => {
            let short_number = u64::from(text_bytes[0])
                | u64::from(text_bytes[byte_count / 2]) << 8
                | u64::from(text_bytes[byte_count - 1]) << 16;
            match_bytes(short_number) != 0
        }
        0 => false,
        _ => text_bytes.chunks(8).any(|text_chunk| {
            let mut chunk_bytes = [0; 8];
            chunk_bytes[..text_chunk.len()].copy_from_slice(text_chunk);
            match_bytes(u64::from_le_bytes(chunk_bytes)) != 0
        }),
    }
}

/// [`has_matching_byte`]'s test for `:`.
#[inline(always)]
pub fn match_colon_bytes(text_number: u64) -> u64 {
    // A byte that is `:` is 0 once `:` is taken away.
    let colon_number = text_number ^ (u64::from(b':') * BYTE_ONES);
    colon_number.wrapping_sub(BYTE_ONES) & !colon_number & (BYTE_ONES << 7)
}

/// [`has_matching_byte`]'s test for a byte from `A` to `Z`.
#[inline(always)]
pub fn match_upper_bytes(text_number: u64) -> u64 {
    // With its highest bit set first, no byte borrows from the next: a
    // byte from `A` is still high once `A` is taken away, and a byte
    // from `[` still high once `[` is.
    let high_number = text_number | (BYTE_ONES << 7);
    high_number.wrapping_sub(u64::from(b'A') * BYTE_ONES)
        & !high_number.wrapping_sub(u64::from(b'[') * BYTE_ONES)
        & !text_number
        & (BYTE_ONES << 7)
}

/// The number a call of a closure has, which says where its block is: no
/// function's own number is as large.
pub fn number_closure(closure_view: ClosureView<'_>) -> i64 {
    CLOSURE_NUMBER_BASE | closure_view.find_address() as i64
}

/// The block of the closure a number of [`number_closure`] is; `None` for
/// any other function's.
#[inline(always)]
pub fn find_closure_address(function_number: i64) -> Option<u64> {
    (function_number >= CLOSURE_NUMBER_BASE)
        .then_some((function_number & !CLOSURE_NUMBER_BASE) as u64)
}

/// Past every address: Linux gives a process those below 2^47.
pub const CLOSURE_NUMBER_BASE: i64 = 1 << 60;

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
    notice_list: &NoticeList,
) -> Result<Option<i64>, FunctionFailure<'name>> {
    let name_bytes = match (name_view, find_kind) {
        (ValueView::TextBytes(name_bytes), _) => name_bytes,
        (ValueView::ClosureItem(closure_view), _) if find_kind != FindKind::ExistsCheck => {
            return Ok(Some(number_closure(closure_view)));
        }
        (ValueView::ArrayItems(callback_view), _) if names_closure_method(callback_view) => {
            return Err(FunctionFailure::MissingForm(
                "a closure's method as a function ([$closure, 'method'])",
            ));
        }
        // `is_callable` finds no method either: nphp has no classes yet.
        (ValueView::ArrayItems(callback_view), _) if find_kind != FindKind::CallableCheck => {
            return Err(fail_array_callback(callback_view, find_kind));
        }
        (_, FindKind::VariableCall) => {
            return Err(FunctionFailure::NotCallable(find_type_name(name_view)));
        }
        (
            _,
            FindKind::UserCall
            | FindKind::HandlerCheck
            | FindKind::ShutdownCheck
            | FindKind::ArrayCall,
        ) => {
            return Err(FunctionFailure::NoCallback(find_kind));
        }
        (_, FindKind::CallableCheck) => return Ok(None),
        (_, FindKind::ExistsCheck) => {
            if name_view == ValueView::NullValue {
                notice_list.add_notice(ValueNotice::NullArgument(
                    ArgumentSpot {
                        function_name: "function_exists",
                        argument_number: 1,
                        parameter_name: "function",
                    },
                    "string",
                ));
            }
            format_value(name_view, value_buffer, notice_list)
        }
    };
    let bare_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
    // Most names have no `:`: no pair of bytes is looked at.
    if has_matching_byte(bare_name, match_colon_bytes)
        && let Some(class_length) = bare_name
            .windows(2)
            .position(|name_pair| name_pair == b"::")
    {
        return match find_kind {
            FindKind::ExistsCheck | FindKind::CallableCheck => Ok(None),
            _ => Err(FunctionFailure::MissingClass(
                &bare_name[..class_length],
                find_kind,
            )),
        };
    }
    match (find_function(bare_name), find_kind) {
        (None, FindKind::VariableCall) => Err(FunctionFailure::UndefinedFunction(name_bytes)),
        (
            None,
            FindKind::UserCall
            | FindKind::HandlerCheck
            | FindKind::ShutdownCheck
            | FindKind::ArrayCall,
        ) => Err(FunctionFailure::MissingCallback(name_bytes, find_kind)),
        (None, _) => Ok(None),
        // It exists in PHP: a script that asks must not declare its own.
        (Some(MISSING_FUNCTION), FindKind::ExistsCheck | FindKind::CallableCheck) => {
            Ok(Some(MISSING_FUNCTION))
        }
        (Some(MISSING_FUNCTION), _) => Err(FunctionFailure::MissingFunction(bare_name)),
        (
            Some(function_number),
            FindKind::VariableCall
            | FindKind::UserCall
            | FindKind::HandlerCheck
            | FindKind::ShutdownCheck
            | FindKind::ArrayCall,
        ) if matches!(
            function_number,
            COUNT_ARGUMENTS_FUNCTION
                | READ_ARGUMENT_FUNCTION
                | LIST_ARGUMENTS_FUNCTION
                | COMPACT_FUNCTION
                | EXTRACT_FUNCTION
                | DEFINED_VARIABLES_FUNCTION
        ) =>
        {
            let function_name = find_own_name(function_number).unwrap_or("?");
            Err(if find_kind == FindKind::VariableCall {
                FunctionFailure::DynamicCall(function_name)
            } else {
                FunctionFailure::IndirectCall(function_name)
            })
        }
        (Some(function_number), _) => Ok(Some(function_number)),
    }
}

/// Whether an array names a method of a closure: `[$closure, '__invoke']`.
#[cold]
fn names_closure_method(callback_view: ArrayView<'_>) -> bool {
    let find_member = |key_number| {
        callback_view
            .find_item(ArrayKey::WholeNumber(key_number))
            .map(|item_value| item_value.view_value())
    };
    callback_view.count_elements() == 2
        && matches!(find_member(0), Some(ValueView::ClosureItem(_)))
        && matches!(find_member(1), Some(ValueView::TextBytes(_)))
}

/// Why an array can't be called: `['Name', 'method']` names a class, which
/// doesn't exist (nphp has no classes yet).
#[cold]
fn fail_array_callback(callback_view: ArrayView<'_>, find_kind: FindKind) -> FunctionFailure<'_> {
    let find_member = |key_number| {
        callback_view
            .find_item(ArrayKey::WholeNumber(key_number))
            .map(|item_value| item_value.view_value())
    };
    let callback_fault = match (find_member(0), find_member(1)) {
        _ if callback_view.count_elements() != 2 => CallbackFault::WrongCount,
        (None, _) | (_, None) => CallbackFault::MissingKeys,
        (Some(ValueView::TextBytes(class_name)), Some(ValueView::TextBytes(_))) => {
            return FunctionFailure::MissingClass(class_name, find_kind);
        }
        (Some(ValueView::TextBytes(_)), _) => CallbackFault::WrongMethod,
        _ => CallbackFault::WrongClass,
    };
    FunctionFailure::ArrayCallback(find_kind, callback_fault)
}

/// How PHP's errors for a value `call_user_func` can't call start.
pub const USER_CALLBACK_START: &str =
    "call_user_func(): Argument #1 ($callback) must be a valid callback, ";

/// `call_user_func(): Argument #1 ($callback) must be a valid callback, `,
/// for the function that takes the callback, by the kind of its search.
fn write_callback_start(find_kind: FindKind, message_writer: &mut impl Write) -> core::fmt::Result {
    message_writer.write_str(match find_kind {
        FindKind::HandlerCheck => {
            "set_error_handler(): Argument #1 ($callback) must be a valid callback or null, "
        }
        FindKind::ShutdownCheck => {
            "register_shutdown_function(): Argument #1 ($callback) must be a valid callback, "
        }
        FindKind::ArrayCall => {
            "call_user_func_array(): Argument #1 ($callback) must be a valid callback, "
        }
        _ => USER_CALLBACK_START,
    })
}

/// What `exit` does as it ends the script.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExitRequest<'text> {
    /// The process ends with this exit status (its low byte).
    GiveStatus(u8),
    /// Prints a text; the exit status stays what it was.
    PrintText(&'text [u8]),
}

/// What `exit` does with its value, a string or a whole number (`0`
/// when it has none), as PHP turns other types into one of them.
/// `function_name` is the name it is called by: `exit` or `die`.
pub fn convert_exit_argument<'text>(
    function_name: &'static str,
    status_view: Option<ValueView<'text>>,
    value_buffer: &'text mut ValueBuffer,
    notice_list: &NoticeList,
) -> ExitRequest<'text> {
    let status_number = match status_view {
        None => 0,
        Some(ValueView::TextBytes(text_bytes)) => return ExitRequest::PrintText(text_bytes),
        Some(ValueView::NullValue) => {
            notice_list.add_notice(ValueNotice::NullArgument(
                ArgumentSpot {
                    function_name,
                    argument_number: 1,
                    parameter_name: "status",
                },
                "string|int",
            ));
            0
        }
        Some(ValueView::FloatNumber(float_value)) if !is_integer_range(float_value) => {
            return ExitRequest::PrintText(format_value(
                ValueView::FloatNumber(float_value),
                value_buffer,
                notice_list,
            ));
        }
        Some(ValueView::FloatNumber(float_value)) => {
            let status_number = float_value as i64;
            if status_number as f64 != float_value {
                notice_list.add_notice(ValueNotice::LossyFloat(float_value));
            }
            status_number
        }
        Some(ValueView::IntegerNumber(integer_value)) => integer_value,
        Some(ValueView::BooleanValue(boolean_value)) => i64::from(boolean_value),
        // Refused before ([`refuse_own_argument`]).
        Some(ValueView::ArrayItems(_) | ValueView::ClosureItem(_)) => 0,
    };
    ExitRequest::GiveStatus(status_number as u8)
}

/// The type of the value `ini_set` takes.
const INI_VALUE_TYPE: &str = "string|int|float|bool|null";

/// The name and the type of a parameter of one of nphp's own functions
/// that takes no array; `None` for one that does, or looks at it itself.
fn find_own_parameter(
    function_number: i64,
    argument_index: usize,
) -> Option<(&'static str, &'static str)> {
    Some(match (function_number, argument_index) {
        (RAND_FUNCTION, 0) => ("min", "int"),
        (RAND_FUNCTION, 1) => ("max", "int"),
        (EXISTS_FUNCTION, 0) => ("function", "string"),
        (DEFINE_FUNCTION | DEFINED_FUNCTION, 0) => ("constant_name", "string"),
        (CONSTANT_FUNCTION, 0) => ("name", "string"),
        (ERROR_REPORTING_FUNCTION, 0) => ("error_level", "?int"),
        (TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION | ERROR_LOG_FUNCTION, 0) => {
            ("message", "string")
        }
        (TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION, 1) => ("error_level", "int"),
        (ERROR_LOG_FUNCTION, 1) => ("message_type", "int"),
        (ERROR_LOG_FUNCTION, 2) => ("destination", "?string"),
        (ERROR_LOG_FUNCTION, 3) => ("additional_headers", "?string"),
        (SET_HANDLER_FUNCTION, 1) => ("error_levels", "int"),
        (
            INI_GET_FUNCTION
            | INI_SET_FUNCTION
            | INI_ALTER_FUNCTION
            | INI_RESTORE_FUNCTION
            | CONFIG_VALUE_FUNCTION,
            0,
        ) => ("option", "string"),
        (INI_SET_FUNCTION | INI_ALTER_FUNCTION, 1) => ("value", INI_VALUE_TYPE),
        (PARSE_QUANTITY_FUNCTION, 0) => ("shorthand", "string"),
        (MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION, 0) => ("real_usage", "bool"),
        (TIME_LIMIT_FUNCTION, 0) => ("seconds", "int"),
        (EXIT_FUNCTION | DIE_FUNCTION, 0) => ("status", "string|int"),
        (COUNT_FUNCTION | SIZE_FUNCTION, 1) => ("mode", "int"),
        (DEFINED_FUNCTIONS_FUNCTION, 0) => ("exclude_disabled", "bool"),
        (DEFINED_CONSTANTS_FUNCTION, 0) => ("categorize", "bool"),
        (READ_ARGUMENT_FUNCTION, 0) => ("position", "int"),
        _ => return None,
    })
}

/// PHP's TypeError for a value of a type one of nphp's own functions
/// doesn't take there: an array for a parameter that takes none, and in
/// a call under `strict_types` (`is_strict`) any type but the
/// parameter's. `find_argument` gives the value at an index. A `null`
/// given before an array warns first, as PHP looks at the values in order.
/// Callers ask only for a strict call, or once one of the values is an
/// array, as few calls have one.
#[cold]
#[inline(never)]
pub fn refuse_own_argument<'value>(
    function_number: i64,
    argument_count: usize,
    find_argument: &dyn Fn(usize) -> ValueView<'value>,
    is_strict: bool,
    notice_list: &NoticeList,
) -> Result<(), OperationFailure> {
    let refused_index = (0..argument_count).find(|&argument_index| {
        find_own_parameter(function_number, argument_index).is_some_and(|(_, type_name)| {
            match find_argument(argument_index) {
                ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => true,
                argument_view => is_strict && !is_type_named(type_name, argument_view),
            }
        })
    });
    let Some(refused_index) = refused_index else {
        return Ok(());
    };
    for argument_index in 0..=refused_index {
        let Some((parameter_name, type_name)) = find_own_parameter(function_number, argument_index)
        else {
            continue;
        };
        let argument_spot = ArgumentSpot {
            function_name: find_own_name(function_number).unwrap_or("?"),
            argument_number: argument_index as u8 + 1,
            parameter_name,
        };
        if argument_index == refused_index {
            return Err(OperationFailure::UnsupportedArgument(
                argument_spot,
                type_name,
                find_given_name(find_argument(argument_index)),
            ));
        }
        if find_argument(argument_index) == ValueView::NullValue
            && !is_type_named(type_name, ValueView::NullValue)
        {
            notice_list.add_notice(ValueNotice::NullArgument(argument_spot, type_name));
        }
    }
    Ok(())
}

/// Whether the type of a parameter in [`find_own_parameter`], as PHP
/// writes it (`?int`, `string|int`), names the type of this value. Their
/// types start with different letters, so the first one is enough, which
/// keeps this small in every compiled program.
fn is_type_named(type_name: &str, value_view: ValueView<'_>) -> bool {
    let first_letter = match value_view {
        ValueView::NullValue if type_name.starts_with('?') => return true,
        ValueView::NullValue => b'n',
        ValueView::BooleanValue(_) => b'b',
        ValueView::IntegerNumber(_) => b'i',
        ValueView::FloatNumber(_) => b'f',
        ValueView::TextBytes(_) => b's',
        ValueView::ArrayItems(_) => b'a',
        // None of them takes one.
        ValueView::ClosureItem(_) => b'C',
    };
    let mut starts_name = true;
    type_name.bytes().any(|name_byte| {
        let is_named = starts_name && name_byte == first_letter;
        starts_name = matches!(name_byte, b'?' | b'|');
        is_named
    })
}

/// `count(value, mode)` and `sizeof(value, mode)` (`function_number` says
/// which): how many elements the array has.
pub fn count_items(
    function_number: i64,
    counted_view: ValueView<'_>,
    mode_view: Option<ValueView<'_>>,
    notice_list: &NoticeList,
) -> Result<i64, FunctionFailure<'static>> {
    let create_spot = |argument_number, parameter_name| ArgumentSpot {
        function_name: find_own_name(function_number).unwrap_or("?"),
        argument_number,
        parameter_name,
    };
    // PHP looks at the mode first.
    let count_mode = match mode_view {
        Some(mode_view) => {
            convert_to_integer_argument(create_spot(2, "mode"), mode_view, notice_list)
                .map_err(FunctionFailure::OperationFailed)?
        }
        None => 0,
    };
    if !(0..=1).contains(&count_mode) {
        return Err(FunctionFailure::WrongCountMode(function_number));
    }
    let ValueView::ArrayItems(array_view) = counted_view else {
        return Err(FunctionFailure::OperationFailed(
            OperationFailure::UnsupportedArgument(
                create_spot(1, "value"),
                "Countable|array",
                find_given_name(counted_view),
            ),
        ));
    };
    Ok(if count_mode == 0 {
        array_view.count_elements()
    } else {
        crate::array_blocks::count_all_elements(array_view, || {
            notice_list.add_notice(ValueNotice::FoundRecursion(
                find_own_name(function_number).unwrap_or("count"),
            ));
        })
    } as i64)
}

/// PHP's message for a parameter a call left out before one it gave.
pub fn write_missing_argument(
    function_name: &[u8],
    argument_number: u32,
    parameter_name: &[u8],
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    write_lossy_text(function_name, message_writer)?;
    write!(message_writer, "(): Argument #{argument_number} ($")?;
    write_lossy_text(parameter_name, message_writer)?;
    message_writer.write_str(") not passed")
}

/// Why one of nphp's own functions refuses values whose names none of
/// its parameters has, with `argument_count` values that have places.
/// PHP counts the values of `compact`, `min` and `max` before it looks at
/// the names; for the others the names come first.
pub fn find_rest_failure(function_number: i64, argument_count: u32) -> FunctionFailure<'static> {
    let own_name = find_own_name(function_number).unwrap_or("?");
    match check_own_count(function_number, argument_count) {
        Err(count_failure) if function_number == COMPACT_FUNCTION => count_failure,
        // Their values are counted where they are called.
        _ if argument_count == 0
            && matches!(function_number, LEAST_FUNCTION | GREATEST_FUNCTION) =>
        {
            FunctionFailure::WrongCount(own_name, "at least 1 argument", 0)
        }
        _ => FunctionFailure::ExtraNames(own_name),
    }
}

/// Whether one of nphp's own functions, called by its name, got as many
/// values as it takes (`call_user_func` takes the name off first).
pub fn check_own_count(
    function_number: i64,
    argument_count: u32,
) -> Result<(), FunctionFailure<'static>> {
    match function_number {
        END_FUNCTION..=CURRENT_FUNCTION if argument_count != 1 => Err(FunctionFailure::WrongCount(
            find_own_name(function_number).unwrap_or("?"),
            "exactly 1 argument",
            argument_count,
        )),
        ARRAY_CALL_FUNCTION if argument_count != 2 => Err(FunctionFailure::WrongCount(
            "call_user_func_array",
            "exactly 2 arguments",
            argument_count,
        )),
        COMPACT_FUNCTION | EXTRACT_FUNCTION if argument_count == 0 => {
            Err(FunctionFailure::WrongCount(
                find_own_name(function_number).unwrap_or("?"),
                "at least 1 argument",
                argument_count,
            ))
        }
        EXTRACT_FUNCTION if argument_count > 3 => Err(FunctionFailure::WrongCount(
            "extract",
            "at most 3 arguments",
            argument_count,
        )),
        DEFINED_FUNCTIONS_FUNCTION | DEFINED_CONSTANTS_FUNCTION if argument_count > 1 => {
            Err(FunctionFailure::WrongCount(
                find_own_name(function_number).unwrap_or("?"),
                "at most 1 argument",
                argument_count,
            ))
        }
        READ_ARGUMENT_FUNCTION if argument_count != 1 => Err(FunctionFailure::WrongCount(
            "func_get_arg",
            "exactly 1 argument",
            argument_count,
        )),
        COUNT_ARGUMENTS_FUNCTION
        | LIST_ARGUMENTS_FUNCTION
        | DEFINED_VARIABLES_FUNCTION
        | INCLUDED_FILES_FUNCTION
        | REQUIRED_FILES_FUNCTION
            if argument_count != 0 =>
        {
            Err(FunctionFailure::WrongCount(
                find_own_name(function_number).unwrap_or("?"),
                "exactly 0 arguments",
                argument_count,
            ))
        }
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
        EXIT_FUNCTION | DIE_FUNCTION if argument_count > 1 => Err(FunctionFailure::WrongCount(
            if function_number == EXIT_FUNCTION {
                "exit"
            } else {
                "die"
            },
            "at most 1 argument",
            argument_count,
        )),
        ERROR_REPORTING_FUNCTION if argument_count > 1 => Err(FunctionFailure::WrongCount(
            "error_reporting",
            "at most 1 argument",
            argument_count,
        )),
        TRIGGER_ERROR_FUNCTION | USER_ERROR_FUNCTION if !(1..=2).contains(&argument_count) => {
            Err(FunctionFailure::WrongCount(
                if function_number == TRIGGER_ERROR_FUNCTION {
                    "trigger_error"
                } else {
                    "user_error"
                },
                if argument_count == 0 {
                    "at least 1 argument"
                } else {
                    "at most 2 arguments"
                },
                argument_count,
            ))
        }
        SET_HANDLER_FUNCTION if !(1..=2).contains(&argument_count) => {
            Err(FunctionFailure::WrongCount(
                "set_error_handler",
                if argument_count == 0 {
                    "at least 1 argument"
                } else {
                    "at most 2 arguments"
                },
                argument_count,
            ))
        }
        RESTORE_HANDLER_FUNCTION | GET_HANDLER_FUNCTION if argument_count != 0 => {
            Err(FunctionFailure::WrongCount(
                if function_number == RESTORE_HANDLER_FUNCTION {
                    "restore_error_handler"
                } else {
                    "get_error_handler"
                },
                "exactly 0 arguments",
                argument_count,
            ))
        }
        REGISTER_SHUTDOWN_FUNCTION if argument_count == 0 => Err(FunctionFailure::WrongCount(
            "register_shutdown_function",
            "at least 1 argument",
            0,
        )),
        ERROR_LOG_FUNCTION if !(1..=4).contains(&argument_count) => {
            Err(FunctionFailure::WrongCount(
                "error_log",
                if argument_count == 0 {
                    "at least 1 argument"
                } else {
                    "at most 4 arguments"
                },
                argument_count,
            ))
        }
        MEMORY_USAGE_FUNCTION | PEAK_USAGE_FUNCTION if argument_count > 1 => {
            Err(FunctionFailure::WrongCount(
                find_own_name(function_number).unwrap_or("?"),
                "at most 1 argument",
                argument_count,
            ))
        }
        RESET_PEAK_FUNCTION if argument_count != 0 => Err(FunctionFailure::WrongCount(
            "memory_reset_peak_usage",
            "exactly 0 arguments",
            argument_count,
        )),
        COUNT_FUNCTION | SIZE_FUNCTION if !(1..=2).contains(&argument_count) => {
            Err(FunctionFailure::WrongCount(
                find_own_name(function_number).unwrap_or("?"),
                if argument_count == 0 {
                    "at least 1 argument"
                } else {
                    "at most 2 arguments"
                },
                argument_count,
            ))
        }
        TIME_LIMIT_FUNCTION if argument_count != 1 => Err(FunctionFailure::WrongCount(
            "set_time_limit",
            "exactly 1 argument",
            argument_count,
        )),
        INI_GET_FUNCTION
        | INI_RESTORE_FUNCTION
        | CONFIG_VALUE_FUNCTION
        | PARSE_QUANTITY_FUNCTION
        | INI_SET_FUNCTION
        | INI_ALTER_FUNCTION
        | LOADED_FILE_FUNCTION
        | SCANNED_FILES_FUNCTION => {
            let (expected_count, expected_text) = match function_number {
                INI_SET_FUNCTION | INI_ALTER_FUNCTION => (2, "exactly 2 arguments"),
                LOADED_FILE_FUNCTION | SCANNED_FILES_FUNCTION => (0, "exactly 0 arguments"),
                _ => (1, "exactly 1 argument"),
            };
            if argument_count == expected_count {
                return Ok(());
            }
            Err(FunctionFailure::WrongCount(
                find_own_name(function_number).unwrap_or("?"),
                expected_text,
                argument_count,
            ))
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

/// Why the values of a call can't be the elements of `values_view`: it is
/// no array. `is_array_call`: they are the second value of
/// `call_user_func_array`.
#[cold]
pub fn refuse_call_values(values_view: ValueView<'_>, is_array_call: bool) -> OperationFailure {
    let value_name = find_given_name(values_view);
    if !is_array_call {
        return OperationFailure::NotUnpacked(value_name, true);
    }
    OperationFailure::UnsupportedArgument(
        ArgumentSpot {
            function_name: "call_user_func_array",
            argument_number: 2,
            parameter_name: "args",
        },
        "array",
        value_name,
    )
}

/// The failure of a call with an element that has a string key: PHP gives
/// it to the parameter of that name (epic 19, story 1).
pub const NAMED_ARGUMENT_FAILURE: FunctionFailure<'static> =
    FunctionFailure::MissingForm("an argument given by its name (a string key)");

/// `func_get_arg(position)`: the position, a whole number below
/// `argument_count`.
pub fn check_argument_position(
    position_view: ValueView<'_>,
    argument_count: u64,
    is_strict: bool,
    notice_list: &NoticeList,
) -> Result<u64, FunctionFailure<'static>> {
    if is_strict {
        refuse_own_argument(
            READ_ARGUMENT_FUNCTION,
            1,
            &|_| position_view,
            is_strict,
            notice_list,
        )
        .map_err(FunctionFailure::OperationFailed)?;
    }
    let position_number = convert_to_integer_argument(
        ArgumentSpot {
            function_name: "func_get_arg",
            argument_number: 1,
            parameter_name: "position",
        },
        position_view,
        notice_list,
    )
    .map_err(FunctionFailure::OperationFailed)?;
    if position_number < 0 {
        return Err(FunctionFailure::PositionBelowZero);
    }
    if position_number as u64 >= argument_count {
        return Err(FunctionFailure::PositionPastEnd);
    }
    Ok(position_number as u64)
}

/// A variable's name's hash, eight bytes at a time (the last piece
/// filled with zeros, and the length mixed in), for compiled programs:
/// nphp puts it in a frame's table of names, and the runtime finds
/// names by it.
#[inline]
pub fn hash_name_bytes(name_bytes: &[u8]) -> u64 {
    let mix_piece = |name_hash: u64, piece_number: u64| {
        let mixed_hash = (name_hash ^ piece_number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        mixed_hash ^ (mixed_hash >> 29)
    };
    // The length spread over every bit: in the lowest only, it would
    // cancel a short last piece's first byte (`aaaa`, `baaaaaa`).
    let mut name_hash: u64 =
        0xCBF2_9CE4_8422_2325 ^ (name_bytes.len() as u64).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    let (name_pieces, last_bytes) = name_bytes.as_chunks::<8>();
    for name_piece in name_pieces {
        name_hash = mix_piece(name_hash, u64::from_le_bytes(*name_piece));
    }
    if !last_bytes.is_empty() {
        name_hash = mix_piece(name_hash, read_short_piece(last_bytes));
    }
    name_hash
}

/// A number for a piece shorter than 8 bytes, different for every two
/// different pieces of the same length: two reads that may overlap (its
/// first 4 bytes and its last 4, or 2 and 2), where a copy would be a
/// call to a function that reads one byte at a time, with no libc.
#[inline(always)]
pub fn read_short_piece(short_bytes: &[u8]) -> u64 {
    let byte_count = short_bytes.len();
    if byte_count >= 4 {
        let first_part = u32::from_le_bytes(short_bytes[..4].try_into().expect("4 bytes"));
        let last_part =
            u32::from_le_bytes(short_bytes[byte_count - 4..].try_into().expect("4 bytes"));
        u64::from(first_part) | u64::from(last_part) << 32
    } else if byte_count >= 2 {
        let first_part = u16::from_le_bytes(short_bytes[..2].try_into().expect("2 bytes"));
        let last_part =
            u16::from_le_bytes(short_bytes[byte_count - 2..].try_into().expect("2 bytes"));
        u64::from(first_part) | u64::from(last_part) << 16
    } else {
        short_bytes
            .first()
            .map_or(0, |&first_byte| u64::from(first_byte))
    }
}

/// Whether two names are the same bytes: eight at a time, the last eight
/// overlapping the piece before, and a short name in at most three reads.
#[inline(never)]
#[cfg_attr(not(nphp_runtime), allow(dead_code))]
pub fn is_same_name(left_name: &[u8], right_name: &[u8]) -> bool {
    compare_name_bytes(left_name, right_name)
}

/// [`is_same_name`] in the caller's own code, whatever the compiler makes of
/// it: for the one search a measured loop spends its time in. In every
/// search, the pieces for names and for `eval` would be 13 KiB larger.
#[inline(always)]
#[cfg_attr(not(nphp_runtime), allow(dead_code))]
pub fn compare_name_bytes(left_name: &[u8], right_name: &[u8]) -> bool {
    let byte_count = left_name.len();
    if byte_count != right_name.len() {
        return false;
    }
    if byte_count < 8 {
        return read_short_piece(left_name) == read_short_piece(right_name);
    }
    let read_piece = |name_bytes: &[u8], byte_offset: usize| {
        u64::from_le_bytes(
            name_bytes[byte_offset..byte_offset + 8]
                .try_into()
                .expect("8 bytes"),
        )
    };
    let mut byte_offset = 0;
    while byte_offset + 8 < byte_count {
        if read_piece(left_name, byte_offset) != read_piece(right_name, byte_offset) {
            return false;
        }
        byte_offset += 8;
    }
    read_piece(left_name, byte_count - 8) == read_piece(right_name, byte_count - 8)
}

/// The bytes before the entries of a frame's table of names, in a
/// compiled program: how many names, the slot of the frame's hidden
/// store, where the table's index is, the shift that gives a hash's place
/// in the index, the mask of the index's places, and four spare bytes.
pub const NAME_TABLE_HEADER_SIZE: usize = 24;

/// An entry of such a table: where the name's bytes are from the table's
/// start, their length (with [`SPECIAL_NAME_FLAG`]), the variable's slot
/// and the highest half of the name's hash.
pub const NAME_TABLE_ENTRY_SIZE: usize = 16;

/// The place a name's hash has in the index of such a table, before the
/// index's mask: the hash is spread once more, as names that end the same
/// way (`first_number`, `second_number`) have hashes that start alike.
#[inline(always)]
pub fn find_index_place(name_hash: u64, index_shift: u32) -> usize {
    (name_hash.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> index_shift) as usize
}

/// In an entry's length: the name is no plain one (`is_plain_name` of the
/// scope's rules).
pub const SPECIAL_NAME_FLAG: u32 = 1 << 31;

/// Whether a name as written (any case) is `lower_name`, which is in
/// lower case: a short one in a few steps, eight bytes at a time.
#[inline]
#[cfg_attr(not(nphp_runtime), allow(dead_code))]
pub fn is_same_function_name(written_name: &[u8], lower_name: &[u8]) -> bool {
    let byte_count = written_name.len();
    if byte_count != lower_name.len() {
        return false;
    }
    if byte_count > 16 {
        return compare_function_names(written_name, lower_name).is_eq();
    }
    // Both read the same way: every byte, once or twice.
    let (written_first, written_last) = read_short_numbers(written_name);
    let (lower_first, lower_last) = read_short_numbers(lower_name);
    let lower_number = |text_number: u64| text_number | (match_upper_bytes(text_number) >> 2);
    lower_number(written_first) == lower_first && lower_number(written_last) == lower_last
}

/// All the bytes of a text of at most 16, in two numbers: pieces that
/// overlap, or for under 4 bytes the first, middle and last. Two texts of
/// the same length are the same when their numbers are.
#[inline(always)]
fn read_short_numbers(text_bytes: &[u8]) -> (u64, u64) {
    let byte_count = text_bytes.len();
    let read_number = |byte_offset: usize| {
        u64::from_le_bytes(
            text_bytes[byte_offset..byte_offset + 8]
                .try_into()
                .expect("8 bytes"),
        )
    };
    let read_quarter = |byte_offset: usize| {
        u64::from(u32::from_le_bytes(
            text_bytes[byte_offset..byte_offset + 4]
                .try_into()
                .expect("4 bytes"),
        ))
    };
    match byte_count {
        8..=16 => (read_number(0), read_number(byte_count - 8)),
        4..8 => (read_quarter(0) | read_quarter(byte_count - 4) << 32, 0),
        1..4 => (
            u64::from(text_bytes[0])
                | u64::from(text_bytes[byte_count / 2]) << 8
                | u64::from(text_bytes[byte_count - 1]) << 16,
            0,
        ),
        _ => (0, 0),
    }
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
/// `$GLOBALS`: the script's own variables, by name.
pub const GLOBALS_NAME: &[u8] = b"GLOBALS";

pub const SUPERGLOBAL_NAMES: [&[u8]; 9] = [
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
    /// The same of `$GLOBALS['name']`.
    UnsetGlobal(&'name [u8]),
    /// `$this` given a value (PHP stops).
    ThisAssigned,
    /// A superglobal, which is an array in PHP.
    SpecialName(&'name [u8]),
    /// A scope would make more than [`MAX_NAMED_VARIABLES`].
    TooManyNames,
}

impl NameFailure<'_> {
    /// Whether PHP throws an Error for it (`$this` given a value by its
    /// name); else it is a limit of nphp's own (an unset name warns).
    pub fn is_thrown_error(self) -> bool {
        self == NameFailure::ThisAssigned
    }

    /// The message, as PHP gives it (nphp's own words for its limits).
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
            NameFailure::UnsetName(name_bytes) => {
                message_writer.write_str("Undefined variable $")?;
                write_lossy_text(name_bytes, message_writer)
            }
            NameFailure::UnsetGlobal(name_bytes) => {
                message_writer.write_str("Undefined global variable $")?;
                write_lossy_text(name_bytes, message_writer)
            }
            NameFailure::ThisAssigned => message_writer.write_str("Cannot re-assign $this"),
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
#[inline]
pub fn check_special_name(name_bytes: &[u8], is_written: bool) -> Result<(), NameFailure<'_>> {
    // Every other superglobal's name starts with `_`: no search for one
    // that doesn't.
    // `$$name` with 'GLOBALS' is a variable like any other in PHP.
    if name_bytes.first() == Some(&b'_') && SUPERGLOBAL_NAMES.contains(&name_bytes) {
        return Err(NameFailure::SpecialName(name_bytes));
    }
    if is_written && name_bytes == b"this" {
        return Err(NameFailure::ThisAssigned);
    }
    Ok(())
}

/// Bytes as text: what is not UTF-8 as U+FFFD.
pub fn write_lossy_text(text_bytes: &[u8], message_writer: &mut impl Write) -> core::fmt::Result {
    for text_chunk in text_bytes.utf8_chunks() {
        message_writer.write_str(text_chunk.valid())?;
        if !text_chunk.invalid().is_empty() {
            message_writer.write_str("\u{FFFD}")?;
        }
    }
    Ok(())
}

/// A function's name in a message: as PHP prints it, up to its first 0
/// byte, and bytes that are not UTF-8 as U+FFFD.
fn write_function_name(name_bytes: &[u8], message_writer: &mut impl Write) -> core::fmt::Result {
    let shown_length = name_bytes
        .iter()
        .position(|name_byte| *name_byte == 0)
        .unwrap_or(name_bytes.len());
    write_lossy_text(&name_bytes[..shown_length], message_writer)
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

/// The start of the names of the variables that hold a closure's `static`
/// ones, which no list of variables shows.
pub const CLOSURE_STATIC_MARK: &str = "\0static ";

/// Whether a list of a scope's variables has this one.
pub fn is_listed_name(name_bytes: &[u8]) -> bool {
    !name_bytes.starts_with(CLOSURE_STATIC_MARK.as_bytes())
}

#[cfg(test)]
mod value_rules_tests {
    use super::*;

    /// The hash of names tells names apart that differ in one byte, or
    /// only in zeros at their end.
    #[test]
    fn hashes_names_apart() {
        let mut seen_hashes = std::collections::HashSet::new();
        for name_length in 0..=20 {
            let base_name = vec![b'a'; name_length];
            assert!(seen_hashes.insert(hash_name_bytes(&base_name)));
            for byte_place in 0..name_length {
                let mut changed_name = base_name.clone();
                changed_name[byte_place] = b'b';
                seen_hashes.insert(hash_name_bytes(&changed_name));
            }
        }
        assert_ne!(hash_name_bytes(b"a"), hash_name_bytes(b"a\0"));
        assert_ne!(hash_name_bytes(b""), hash_name_bytes(b"\0"));
        assert_eq!(seen_hashes.len(), 21 + (1..=20).sum::<usize>());
    }

    /// Short numbers in strings are read as the longer ones are.
    #[test]
    fn reads_short_numbers() {
        for number_text in [
            "0",
            "007",
            "5.",
            ".5",
            "0.1",
            "00.10",
            "123456.789",
            "0.00000000000001",
            "99999999999999.9",
            "999999999999999.",
            ".999999999999999",
            "9007199254.74099",
            "123456789012345678",
            "1234567890123.4567",
        ] {
            let short_number = read_short_number(number_text.as_bytes());
            let expected_number = match number_text.contains('.') {
                false => NumberValue::IntegerNumber(number_text.parse().unwrap()),
                true => NumberValue::FloatNumber(number_text.parse().unwrap()),
            };
            if number_text.len() <= 16 || !number_text.contains('.') {
                assert_eq!(short_number, Some(expected_number), "{number_text}");
            }
            assert_eq!(
                parse_numeric_text(number_text.as_bytes()),
                TextNumber::WholeText(expected_number),
                "{number_text}"
            );
        }
        let mut whole_digits: u64 = 7;
        for _ in 0..100_000 {
            whole_digits = whole_digits.wrapping_mul(6_364_136_223_846_793_005) + 1;
            let mut number_text =
                (whole_digits % 10u64.pow(whole_digits as u32 % 15 + 1)).to_string();
            let point_index = whole_digits as usize / 7 % (number_text.len() + 1);
            number_text.insert(point_index, '.');
            assert_eq!(
                read_short_number(number_text.as_bytes()),
                Some(NumberValue::FloatNumber(number_text.parse().unwrap())),
                "{number_text}"
            );
        }
        for other_text in [
            "", ".", "1.2.3", "1e5", " 1", "-1", "+1", "1 ", "a", "/", ":",
        ] {
            assert_eq!(
                read_short_number(other_text.as_bytes()),
                None,
                "{other_text}"
            );
        }
    }

    /// Names that differ only in their last byte take different places of
    /// a table of 32, which a table's place takes from the highest bits
    /// of their hashes: in the lowest, every byte past the fourth is lost.
    #[test]
    fn spreads_names_in_tables() {
        for name_head in ["LIMIT_", "slot_value_", "a_much_longer_name_number_"] {
            let place_set: std::collections::HashSet<u64> = (b'0'..=b'9')
                .map(|last_byte| {
                    let name_bytes = [name_head.as_bytes(), &[last_byte]].concat();
                    hash_name_bytes(&name_bytes) >> 59
                })
                .collect();
            assert!(place_set.len() >= 8, "{name_head}: {}", place_set.len());
        }
    }

    /// Two names are the same, read eight bytes at a time, only when
    /// they are byte for byte: every byte at every place, every length
    /// to 20.
    #[test]
    fn tells_names_apart() {
        for left_length in 0..=20 {
            for right_length in [0, 1, 3, 4, 7, 8, 9, 16, 17, 20] {
                for byte_place in 0..left_length.max(1) {
                    for placed_byte in [0, 1, b'a', b'b', 127, 128, 255] {
                        let mut left_name = vec![b'a'; left_length];
                        if byte_place < left_length {
                            left_name[byte_place] = placed_byte;
                        }
                        let right_name = vec![b'a'; right_length];
                        assert_eq!(
                            is_same_name(&left_name, &right_name),
                            left_name == right_name,
                            "{left_name:?} {right_name:?}"
                        );
                    }
                }
            }
        }
    }

    /// Every two different pieces of the same length, shorter than 8,
    /// are different numbers: each byte at each place changed.
    #[test]
    fn reads_short_pieces() {
        for byte_count in 0..8 {
            let base_piece = vec![b'a'; byte_count];
            let mut seen_numbers = std::collections::HashSet::new();
            assert!(seen_numbers.insert(read_short_piece(&base_piece)));
            for byte_place in 0..byte_count {
                for placed_byte in [0, b'b', 255] {
                    let mut changed_piece = base_piece.clone();
                    changed_piece[byte_place] = placed_byte;
                    assert!(
                        seen_numbers.insert(read_short_piece(&changed_piece)),
                        "{changed_piece:?}"
                    );
                }
            }
        }
    }

    /// A filter has every name of its list, in any case, read eight
    /// bytes at a time as when it was made one byte at a time.
    #[test]
    fn find_every_own_name() {
        for function_number in -280..=1 {
            let listed_name = OWN_FUNCTION_ITEMS
                .iter()
                .rfind(|&&(_, own_number)| own_number == function_number)
                .map(|&(own_name, _)| own_name);
            let own_name = match function_number {
                LEAST_PAIR_FUNCTION => Some("min"),
                GREATEST_PAIR_FUNCTION => Some("max"),
                NAMED_KEY_FUNCTION | UNSET_KEY_FUNCTION => Some("array_key_exists"),
                NAMED_SEARCH_FUNCTION | UNSET_SEARCH_FUNCTION => Some("in_array"),
                SCAN_VARIABLES_FUNCTION => Some("sscanf"),
                COUNT_REPLACED_FUNCTION => Some("str_replace"),
                COUNT_REPLACED_ANY_CASE_FUNCTION => Some("str_ireplace"),
                MEASURE_ALIKE_FUNCTION => Some("similar_text"),
                _ if is_named_part(function_number) => {
                    find_own_name(find_part_number(function_number))
                }
                _ => listed_name,
            };
            assert_eq!(
                find_own_name(function_number),
                own_name,
                "{function_number}"
            );
        }
        assert_eq!(find_own_name(i64::MIN), None);
    }

    #[test]
    fn keeps_every_listed_name() {
        let listed_text = "a\nab\nabcdefg\nabcdefgh\nabcdefghi\nfunction_exists\nphp_int_max\nzz_a_very_long_name_of_thirty\n";
        let list_filter = NameFilter::create_filter(listed_text);
        for listed_name in listed_text.lines() {
            assert!(
                list_filter.may_have(listed_name.as_bytes()),
                "{listed_name}"
            );
            let upper_name = listed_name.to_ascii_uppercase();
            assert!(list_filter.may_have(upper_name.as_bytes()), "{upper_name}");
        }
        let item_filter = NameFilter::create_from_items(&OWN_FUNCTION_ITEMS);
        for (own_name, _) in OWN_FUNCTION_ITEMS {
            assert!(
                item_filter.may_have(own_name.to_ascii_uppercase().as_bytes()),
                "{own_name}"
            );
        }
        // Most other names are not let through.
        let passed_count = (0..1000)
            .filter(|name_number| list_filter.may_have(format!("other_{name_number}").as_bytes()))
            .count();
        assert!(passed_count < 20, "{passed_count}");
    }

    /// The tests eight bytes at a time give what a test of each byte
    /// gives: every byte, at every place, in texts of every length to 40.
    #[test]
    fn matches_bytes_as_each_byte() {
        use super::{has_matching_byte, match_colon_bytes, match_upper_bytes};
        for byte_count in 1..=40 {
            for byte_place in 0..byte_count {
                for placed_byte in 0..=255u8 {
                    let mut text_bytes = vec![b'a'; byte_count];
                    text_bytes[byte_place] = placed_byte;
                    assert_eq!(
                        has_matching_byte(&text_bytes, match_upper_bytes),
                        placed_byte.is_ascii_uppercase(),
                        "{text_bytes:?}"
                    );
                    assert_eq!(
                        has_matching_byte(&text_bytes, match_colon_bytes),
                        placed_byte == b':',
                        "{text_bytes:?}"
                    );
                }
            }
        }
        assert!(!has_matching_byte(b"", match_upper_bytes));
    }

    /// A name as written is the same as one in lower case just when each
    /// byte, made lower case, is: every byte, at every place, to 20.
    #[test]
    fn compares_names_as_each_byte() {
        use super::is_same_function_name;
        for byte_count in 1..=20 {
            for byte_place in 0..byte_count {
                for placed_byte in 0..=255u8 {
                    let lower_name = vec![b'k'; byte_count];
                    let mut written_name = lower_name.clone();
                    written_name[byte_place] = placed_byte;
                    assert_eq!(
                        is_same_function_name(&written_name, &lower_name),
                        placed_byte.eq_ignore_ascii_case(&b'k'),
                        "{written_name:?}"
                    );
                }
            }
            assert!(!is_same_function_name(
                &vec![b'k'; byte_count],
                &vec![b'k'; byte_count + 1]
            ));
        }
        assert!(is_same_function_name(b"", b""));
    }

    /// Every line of a sorted list is found, and nothing between them.
    #[test]
    fn finds_sorted_lines() {
        let sorted_text = b"b\nbd\nf\nzz\n";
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
        assert!(!find_sorted_line(b"", b"a"));
    }

    fn format_text(float_value: f64) -> String {
        let mut float_buffer = FloatBuffer::default();
        match format_float(float_value, &mut float_buffer) {
            Ok(float_text) => String::from_utf8(float_text.to_vec()).expect("ASCII"),
            Err(_) => "(NAN)".to_string(),
        }
    }

    /// The short way gives the long way's text for every float it takes:
    /// whole numbers up to 10^14, numbers with up to four digits after
    /// the point near every power of ten, sums like `0.1 + 0.2`, and the
    /// floats next to each of them.
    #[test]
    fn prints_short_floats_as_the_long_way() {
        let mut picked_seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut pick_number = || {
            picked_seed ^= picked_seed << 13;
            picked_seed ^= picked_seed >> 7;
            picked_seed ^= picked_seed << 17;
            picked_seed
        };
        let mut checked_values = Vec::new();
        for ten_exponent in 0..15u32 {
            let ten_power = 10u64.pow(ten_exponent);
            for _ in 0..2000 {
                let whole_number = pick_number() % (ten_power * 10).max(1);
                for point_count in 0..6 {
                    checked_values.push(whole_number as f64 / 10f64.powi(point_count));
                }
                checked_values.push(whole_number as f64 / 8.0);
                checked_values.push(whole_number as f64 * 0.1 + 0.2);
            }
            checked_values.push((ten_power as f64) - 0.5);
            checked_values.push(ten_power as f64 * 9.99995);
        }
        for ten_exponent in 14..20u32 {
            for _ in 0..20000 {
                let large_number = pick_number() % 10u64.pow(ten_exponent).saturating_mul(10);
                checked_values.push(large_number as f64);
                // Ends in a 5 after 14 digits: the halves.
                let half_number = large_number / 10u64.pow(ten_exponent - 13)
                    * 10u64.pow(ten_exponent - 13)
                    + 5 * 10u64.pow(ten_exponent - 14);
                checked_values.push(half_number as f64);
            }
        }
        checked_values.extend([
            420926995945585.06,
            1e14,
            99999999999999.0,
            99999999999999.5,
            999999999999995.0,
            120000000000005.0,
            120000000000015.0,
            9223372036854775807.0,
            18446744073709549568.0,
            1e-4,
            0.00009999,
        ]);
        let mut short_count = 0;
        for checked_value in checked_values {
            for float_value in [
                checked_value,
                -checked_value,
                f64::from_bits(checked_value.to_bits() + 1),
                f64::from_bits(checked_value.to_bits().saturating_sub(1)),
            ] {
                if float_value.is_nan() || float_value == 0.0 {
                    continue;
                }
                let mut short_buffer = FloatBuffer::default();
                let mut long_buffer = FloatBuffer::default();
                if let Some(text_range) = write_short_float(float_value, &mut short_buffer) {
                    short_count += 1;
                    assert_eq!(
                        &short_buffer[text_range],
                        write_long_float(float_value, &mut long_buffer),
                        "{float_value:e}"
                    );
                }
            }
        }
        assert!(short_count > 100_000, "{short_count}");
    }

    /// Every number the quick way takes, and nothing after its digits.
    #[test]
    fn packs_short_numbers() {
        for short_number in 0..10_000 {
            let (digit_bytes, digit_count) = pack_short_number(short_number);
            assert_eq!(
                &digit_bytes[..digit_count],
                short_number.to_string().as_bytes()
            );
            assert!(digit_bytes[digit_count..].iter().all(|&byte| byte == 0));
        }
    }

    /// The digits a string starts with, as `(int)` reads them; `None` for
    /// what the long way must read: a plus, a space, a float, 19 digits.
    #[test]
    fn reads_first_digits_alone() {
        for (read_text, expected_number) in [
            ("12 pieces", Some(12)),
            ("0", Some(0)),
            ("007", Some(7)),
            ("12_3", Some(12)),
            ("0x1A", Some(0)),
            ("999999999999999999", Some(999_999_999_999_999_999)),
            ("999999999999999999x", Some(999_999_999_999_999_999)),
            ("1000000000000000000", None),
            ("99999999999999999999", None),
            ("1.5", None),
            ("1e3", None),
            ("1E3", None),
            ("-5", Some(-5)),
            ("-0", Some(0)),
            ("-12 pieces", Some(-12)),
            ("-999999999999999999", Some(-999_999_999_999_999_999)),
            ("-1000000000000000000", None),
            ("-1.5", None),
            ("-1e3", None),
            ("-", None),
            ("--5", None),
            ("- 5", None),
            ("+5", None),
            (" 7", None),
            ("abc", None),
            ("", None),
        ] {
            assert_eq!(
                read_first_digits(read_text.as_bytes()),
                expected_number,
                "{read_text}"
            );
        }
    }

    /// Checked against the standard library's, at the edges of each number
    /// of digits and in between.
    #[test]
    fn writes_whole_numbers() {
        let mut checked_items = vec![i64::MIN, i64::MIN + 1, i64::MAX];
        for ten_power in 0..19 {
            let edge_number = 10_i64.pow(ten_power);
            checked_items.extend((-2..=2).map(|step_number| edge_number + step_number));
        }
        checked_items.extend(0..20_000);
        checked_items.extend((0..100_000_000).step_by(997));
        checked_items.extend((0..i64::MAX).step_by(9_123_456_789_012_345));
        for checked_number in checked_items {
            for signed_number in [checked_number, checked_number.wrapping_neg()] {
                let mut integer_buffer = [0; 20];
                assert_eq!(
                    format_integer(signed_number, &mut integer_buffer),
                    signed_number.to_string().as_bytes()
                );
            }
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
            // A half goes to the even digit; a whole number of 15 digits
            // that rounds down that way keeps its zeros, as in PHP.
            (100_000_000_000_005.0, "1.0000000000000E+14"),
            (120_000_000_000_005.0, "1.2000000000000E+14"),
            (120_000_000_000_015.0, "1.2000000000002E+14"),
            (100_000_000_000_004.0, "1.0E+14"),
            (199_999_999_999_996.0, "2.0E+14"),
            (999_999_999_999_995.0, "1.0E+15"),
            (10_000_000_000_000.5, "10000000000000"),
            (1_000_000_000_000.25, "1000000000000.2"),
            (1e-9, "1.0E-9"),
            (3.5e38, "3.5E+38"),
        ] {
            assert_eq!(format_text(float_value), php_text, "{float_value:e}");
        }
        assert_eq!(format_text(f64::NAN), "(NAN)");
    }

    /// The fast way to the 14 digits and Rust's exact formatting agree,
    /// apart from the zeros PHP keeps after a half (see
    /// `find_float_digits`).
    #[test]
    fn finds_digits_as_exact_formatting() {
        let mut random_state = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..200_000 {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            let float_value = f64::from_bits(random_state >> 1);
            if !float_value.is_finite() || float_value == 0.0 {
                continue;
            }
            let Some((digit_number, exponent_value, keeps_zeros)) = find_float_digits(float_value)
            else {
                continue;
            };
            let mut fast_bytes = [b'0'; 14];
            write_fourteen_digits(digit_number, &mut fast_bytes);
            let mut fast_count = 14;
            while !keeps_zeros && fast_count > 1 && fast_bytes[fast_count - 1] == b'0' {
                fast_count -= 1;
            }
            let mut slow_bytes = [b'0'; 14];
            let (slow_count, slow_exponent) = find_slow_digits(float_value, &mut slow_bytes);
            assert_eq!(
                (&fast_bytes[..fast_count], exponent_value),
                (&slow_bytes[..slow_count], slow_exponent),
                "{float_value:e}"
            );
        }
    }

    /// The same on floats where the fast way works (10^-9 to 2^127):
    /// random ones, powers of ten and their neighbours, and whole
    /// numbers of 15 to 23 digits that end in 5 (ties).
    #[test]
    fn finds_digits_in_the_fast_range() {
        let check_float = |float_value: f64| {
            let Some((digit_number, exponent_value, keeps_zeros)) = find_float_digits(float_value)
            else {
                panic!("no fast digits for {float_value:e}");
            };
            let mut fast_bytes = [b'0'; 14];
            write_fourteen_digits(digit_number, &mut fast_bytes);
            let mut fast_count = 14;
            while !keeps_zeros && fast_count > 1 && fast_bytes[fast_count - 1] == b'0' {
                fast_count -= 1;
            }
            let mut slow_bytes = [b'0'; 14];
            let (slow_count, slow_exponent) = find_slow_digits(float_value, &mut slow_bytes);
            let slow_count = if keeps_zeros { 14 } else { slow_count };
            assert_eq!(
                (&fast_bytes[..fast_count], exponent_value),
                (&slow_bytes[..slow_count], slow_exponent),
                "{float_value:e}"
            );
        };
        let mut random_state = 0x2545_F491_4F6C_DD1D_u64;
        let mut next_random = || {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            random_state
        };
        for _ in 0..300_000 {
            let random_bits = next_random();
            // A biased exponent from 2^-29 (below 10^-9 is 2^-30) to 2^126
            // (a float from 2^127 has 128 bits once shifted).
            let exponent_bits = 1023 - 29 + (random_bits >> 52) % 156;
            check_float(f64::from_bits(
                (exponent_bits << 52) | (random_bits & ((1 << 52) - 1)),
            ));
        }
        for power_index in -8..=38 {
            let power_value = 10f64.powi(power_index);
            if power_value >= 2f64.powi(127) {
                continue;
            }
            for neighbour_value in [
                power_value,
                f64::from_bits(power_value.to_bits() - 1),
                f64::from_bits(power_value.to_bits() + 1),
            ] {
                check_float(neighbour_value);
            }
        }
        for digit_count in 15..=23 {
            for _ in 0..2_000 {
                let base_value = 10f64.powi(digit_count - 1);
                let whole_value =
                    (base_value * (1.0 + (next_random() % 9_000) as f64 / 1_000.0)).round();
                check_float(whole_value);
                check_float(whole_value + 5.0);
            }
        }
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
        let notice_list = NoticeList::default();
        assert_eq!(
            compute_arithmetic(
                ArithmeticOperator::AddOperator,
                text_view(b"abc"),
                ValueView::IntegerNumber(1),
                &notice_list
            ),
            Err(OperationFailure::UnsupportedOperands("+", "string", "int"))
        );
        assert_eq!(
            compute_arithmetic(
                ArithmeticOperator::AddOperator,
                text_view(b"5 apples"),
                ValueView::IntegerNumber(1),
                &notice_list
            ),
            Ok(IntegerNumber(6))
        );
        assert_eq!(
            notice_list.take_notices().collect::<Vec<_>>(),
            [ValueNotice::NonNumericValue]
        );
        assert_eq!(
            step_value(StepDirection::StepDown, text_view(b"2.5"), &notice_list),
            StepOutcome::SteppedNumber(FloatNumber(1.5))
        );
        let rand_spot = ArgumentSpot {
            function_name: "rand",
            argument_number: 1,
            parameter_name: "min",
        };
        assert_eq!(
            convert_to_integer_argument(rand_spot, text_view(b" 4"), &notice_list),
            Ok(4)
        );
        let mut value_buffer = ValueBuffer::default();
        assert_eq!(
            format_value(ValueView::FloatNumber(0.5), &mut value_buffer, &notice_list),
            b"0.5"
        );
        assert_eq!(
            format_value(
                ValueView::BooleanValue(true),
                &mut value_buffer,
                &notice_list
            ),
            b"1"
        );
        assert_eq!(
            format_value(
                ValueView::IntegerNumber(i64::MIN),
                &mut value_buffer,
                &notice_list
            ),
            b"-9223372036854775808"
        );
        assert!(!notice_list.has_notices());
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

    /// The shorter ways (improvement 13.2) give what the rules give: a
    /// whole number against a string of digits, two such strings, and a
    /// float against a whole number.
    #[test]
    fn compares_digit_strings_as_the_rules_do() {
        let operator_items = [
            ComparisonOperator::IsEqual,
            ComparisonOperator::NotEqual,
            ComparisonOperator::IsIdentical,
            ComparisonOperator::NotIdentical,
            ComparisonOperator::IsLess,
            ComparisonOperator::IsLessOrEqual,
            ComparisonOperator::IsGreater,
            ComparisonOperator::IsGreaterOrEqual,
        ];
        let number_items = [
            0,
            1,
            5,
            7,
            -5,
            10,
            999_999_999_999_999_999,
            i64::MAX,
            i64::MIN,
        ];
        let text_items: [&[u8]; 9] = [
            b"0",
            b"00",
            b"5",
            b"05",
            b"007",
            b"10",
            b"999999999999999999",
            b"9999999999999999999",
            b"9223372036854775807",
        ];
        for number_value in number_items {
            for text_bytes in text_items {
                let TextNumber::WholeText(text_number) = parse_numeric_text(text_bytes) else {
                    panic!("{text_bytes:?} is a number");
                };
                let (number_view, parsed_view) = (
                    ValueView::IntegerNumber(number_value),
                    view_number(text_number),
                );
                assert_eq!(
                    compare_loosely(number_view, ValueView::TextBytes(text_bytes)),
                    compare_loosely(number_view, parsed_view),
                    "{number_value} against {text_bytes:?}"
                );
                assert_eq!(
                    compare_loosely(ValueView::TextBytes(text_bytes), number_view),
                    compare_loosely(parsed_view, number_view),
                    "{text_bytes:?} against {number_value}"
                );
                let Some(text_integer) = read_digit_text(text_bytes) else {
                    continue;
                };
                for comparison_operator in operator_items {
                    // A string is never identical to a whole number.
                    let rules_answer = match comparison_operator {
                        ComparisonOperator::IsIdentical => false,
                        ComparisonOperator::NotIdentical => true,
                        _ => compare_values(comparison_operator, number_view, parsed_view),
                    };
                    assert_eq!(
                        compare_number_text(comparison_operator, number_value, text_integer),
                        rules_answer,
                        "{number_value} {comparison_operator:?} {text_bytes:?}"
                    );
                    assert_eq!(
                        compare_values(
                            comparison_operator,
                            number_view,
                            ValueView::TextBytes(text_bytes)
                        ),
                        rules_answer,
                        "{number_value} {comparison_operator:?} {text_bytes:?}"
                    );
                }
            }
        }
        for float_value in [
            0.0,
            -0.0,
            0.5,
            5.0,
            f64::NAN,
            f64::INFINITY,
            -f64::INFINITY,
            9.3e18,
        ] {
            for number_value in [0, 5, -5, i64::MAX] {
                for comparison_operator in operator_items {
                    assert_eq!(
                        compare_float_pair(
                            comparison_operator,
                            number_value as f64,
                            float_value,
                            false
                        ),
                        compare_values(
                            comparison_operator,
                            ValueView::IntegerNumber(number_value),
                            ValueView::FloatNumber(float_value)
                        ),
                        "{number_value} {comparison_operator:?} {float_value}"
                    );
                    assert_eq!(
                        compare_float_pair(comparison_operator, float_value, float_value, true),
                        compare_values(
                            comparison_operator,
                            ValueView::FloatNumber(float_value),
                            ValueView::FloatNumber(float_value)
                        ),
                        "{float_value} {comparison_operator:?} itself"
                    );
                }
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
                Ok(IntegerNumber(1)),
            ),
            (
                ModuloOperator,
                ValueView::FloatNumber(1e20),
                integer_view(2),
                Ok(IntegerNumber(0)),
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
            let computed_result = compute_arithmetic(
                arithmetic_operator,
                left_view,
                right_view,
                &NoticeList::default(),
            );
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
        let notice_list = NoticeList::default();
        assert_eq!(
            step_value(StepDirection::StepUp, integer_view(i64::MAX), &notice_list),
            StepOutcome::SteppedNumber(FloatNumber(9.223372036854776e18))
        );
        assert_eq!(
            step_value(
                StepDirection::StepDown,
                integer_view(i64::MIN),
                &notice_list
            ),
            StepOutcome::SteppedNumber(FloatNumber(-9.223372036854776e18))
        );
        assert_eq!(
            step_value(
                StepDirection::StepDown,
                ValueView::FloatNumber(0.5),
                &notice_list
            ),
            StepOutcome::SteppedNumber(FloatNumber(-0.5))
        );
        assert_eq!(
            step_value(StepDirection::StepUp, ValueView::NullValue, &notice_list),
            StepOutcome::SteppedNumber(IntegerNumber(1))
        );
        assert!(!notice_list.has_notices());
        assert_eq!(
            step_value(StepDirection::StepDown, ValueView::NullValue, &notice_list),
            StepOutcome::KeptValue
        );
        assert_eq!(
            notice_list.take_notices().collect::<Vec<_>>(),
            [ValueNotice::StepNoEffect(StepDirection::StepDown, "null")]
        );
        let mut next_bytes = [0; 3];
        let next_length = increment_text(b"Zz", &mut next_bytes);
        assert_eq!(&next_bytes[..next_length], b"AAa");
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
            describe_failure(OperationFailure::ModuloByZero),
            "Modulo by zero"
        );
        assert_eq!(
            describe_failure(OperationFailure::UnsupportedOperands("*", "string", "int")),
            "Unsupported operand types: string * int"
        );
    }
}
