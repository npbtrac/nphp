//! The types a script writes on parameters and returned values (epic 19,
//! story 2), the same in both modes: the set of types one names, its text
//! in PHP's messages, and what a value of another type becomes.

use core::fmt::Write;

use crate::php_messages::{NoticeList, ValueNotice};
use crate::value_rules::{
    ArithmeticOperator, CastKind, NumberValue, ShortText, TextNumber, ValueBuffer, ValueView,
    convert_to_boolean, format_value, is_integer_range, parse_numeric_text, read_digit_text,
    write_lossy_text,
};

/// A set of types, one bit each: `?int` is `int` and `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TypeSet(u16);

impl TypeSet {
    pub const NO_TYPE: TypeSet = TypeSet(0);
    pub const NULL_TYPE: TypeSet = TypeSet(1);
    pub const FALSE_TYPE: TypeSet = TypeSet(1 << 1);
    pub const TRUE_TYPE: TypeSet = TypeSet(1 << 2);
    pub const INTEGER_TYPE: TypeSet = TypeSet(1 << 3);
    pub const FLOAT_TYPE: TypeSet = TypeSet(1 << 4);
    pub const TEXT_TYPE: TypeSet = TypeSet(1 << 5);
    pub const ARRAY_TYPE: TypeSet = TypeSet(1 << 6);
    /// A closure, an object of the class `Closure`. (The bit of a type is
    /// that of its tag in a compiled program, one lower; the one before
    /// is a reference's, which no value has.)
    pub const CLOSURE_TYPE: TypeSet = TypeSet(1 << 8);
    /// A value that can be called: a closure, or a string or an array that
    /// names a function.
    pub const CALLABLE_TYPE: TypeSet = TypeSet(1 << 9);
    /// `Traversable`, which PHP writes for `iterable` beside `array`: no
    /// value is one yet.
    const TRAVERSABLE_TYPE: TypeSet = TypeSet(1 << 10);
    pub const VOID_TYPE: TypeSet = TypeSet(1 << 11);
    pub const NEVER_TYPE: TypeSet = TypeSet(1 << 12);
    pub const BOOLEAN_TYPE: TypeSet = TypeSet(1 << 1 | 1 << 2);
    pub const NUMBER_TYPE: TypeSet = TypeSet(1 << 3 | 1 << 4);
    pub const ITERABLE_TYPE: TypeSet = TypeSet(1 << 6 | 1 << 10);
    /// Every value there is.
    pub const MIXED_TYPE: TypeSet = TypeSet(((1 << 7) - 1) | (1 << 8));
    /// The word `mixed`: any object too. PHP writes it so, and
    /// `string|int|...` for the types of every other value.
    pub const WRITTEN_MIXED_TYPE: TypeSet = TypeSet(((1 << 7) - 1) | (1 << 8) | (1 << 13));

    /// A bit for each kind of value that surely has one of the types: from
    /// the lowest `null`, a boolean, a whole number, a float, a string, an
    /// array and a closure.
    #[allow(dead_code)]
    pub fn find_kind_mask(self) -> u8 {
        [
            (TypeSet::NULL_TYPE, 1),
            (TypeSet::BOOLEAN_TYPE, 1 << 1),
            (TypeSet::INTEGER_TYPE, 1 << 2),
            (TypeSet::FLOAT_TYPE, 1 << 3),
            (TypeSet::TEXT_TYPE, 1 << 4),
            (TypeSet::ARRAY_TYPE, 1 << 5),
            (TypeSet::CALLABLE_TYPE, 1 << 6),
            (TypeSet::CLOSURE_TYPE, 1 << 6),
        ]
        .into_iter()
        .filter(|&(kind_types, _)| self.has_types(kind_types))
        .fold(0, |kind_mask, (_, kind_bit)| kind_mask | kind_bit)
    }

    /// The types a [`Self::find_kind_mask`] stands for: each bit is that
    /// of a type one lower, but for `null`'s and, as a boolean's has two,
    /// for that of `false`; a closure's, whose types take other values too,
    /// stands for none.
    #[allow(dead_code)]
    pub const fn find_mask_types(kind_mask: u8) -> TypeSet {
        let kind_types = kind_mask as u16;
        TypeSet(kind_types & 0b11 | (kind_types & 0b11_1110) << 1)
    }

    /// The type a word names (`int`), in any case; `None` for a class's
    /// name.
    pub fn find_named_type(type_name: &str) -> Option<TypeSet> {
        [
            ("int", TypeSet::INTEGER_TYPE),
            ("string", TypeSet::TEXT_TYPE),
            ("float", TypeSet::FLOAT_TYPE),
            ("bool", TypeSet::BOOLEAN_TYPE),
            ("array", TypeSet::ARRAY_TYPE),
            ("mixed", TypeSet::WRITTEN_MIXED_TYPE),
            ("null", TypeSet::NULL_TYPE),
            ("false", TypeSet::FALSE_TYPE),
            ("true", TypeSet::TRUE_TYPE),
            ("void", TypeSet::VOID_TYPE),
            ("never", TypeSet::NEVER_TYPE),
            ("callable", TypeSet::CALLABLE_TYPE),
            ("iterable", TypeSet::ITERABLE_TYPE),
            ("closure", TypeSet::CLOSURE_TYPE),
        ]
        .into_iter()
        .find(|(known_name, _)| type_name.eq_ignore_ascii_case(known_name))
        .map(|(_, type_set)| type_set)
    }

    /// The set as a number, for a compiled program.
    pub const fn find_number(self) -> u16 {
        self.0
    }

    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub const fn create_set(set_number: u16) -> TypeSet {
        TypeSet(set_number)
    }

    pub const fn join_types(self, other_set: TypeSet) -> TypeSet {
        TypeSet(self.0 | other_set.0)
    }

    pub const fn find_shared_types(self, other_set: TypeSet) -> TypeSet {
        TypeSet(self.0 & other_set.0)
    }

    pub const fn is_empty_set(self) -> bool {
        self.0 == 0
    }

    /// Whether a value of another type may be converted to one of these:
    /// not when they are only arrays and `null`.
    pub const fn can_convert(self) -> bool {
        const SCALAR_TYPES: u16 = (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5);
        self.0 & SCALAR_TYPES != 0
    }

    /// Whether a value of these types may be an array, a string or a
    /// closure, which are blocks of memory that several slots can hold.
    pub const fn can_hold_block(self) -> bool {
        self.0 & (TypeSet::ARRAY_TYPE.0 | TypeSet::TEXT_TYPE.0 | TypeSet::CLOSURE_TYPE.0) != 0
    }

    /// Whether each type of `other_set` is in this one.
    #[inline(always)]
    pub const fn has_types(self, other_set: TypeSet) -> bool {
        other_set.0 & !self.0 == 0
    }

    /// The types the values that pass a check of this one have.
    pub const fn find_value_types(self) -> TypeSet {
        let value_types = TypeSet(self.0 & TypeSet::MIXED_TYPE.0);
        if self.0 & TypeSet::CALLABLE_TYPE.0 != 0 {
            return TypeSet(
                value_types.0
                    | TypeSet::TEXT_TYPE.0
                    | TypeSet::ARRAY_TYPE.0
                    | TypeSet::CLOSURE_TYPE.0,
            );
        }
        value_types
    }

    /// The type of a value.
    #[inline(always)]
    pub fn find_value_type(value_view: ValueView<'_>) -> TypeSet {
        match value_view {
            ValueView::NullValue => TypeSet::NULL_TYPE,
            ValueView::BooleanValue(false) => TypeSet::FALSE_TYPE,
            ValueView::BooleanValue(true) => TypeSet::TRUE_TYPE,
            ValueView::IntegerNumber(_) => TypeSet::INTEGER_TYPE,
            ValueView::FloatNumber(_) => TypeSet::FLOAT_TYPE,
            ValueView::TextBytes(_) => TypeSet::TEXT_TYPE,
            ValueView::ArrayItems(_) => TypeSet::ARRAY_TYPE,
            ValueView::ClosureItem(_) => TypeSet::CLOSURE_TYPE,
        }
    }

    /// The types `(int)` and the other casts give.
    pub fn find_cast_types(cast_kind: CastKind) -> TypeSet {
        match cast_kind {
            CastKind::IntegerNumber | CastKind::TypeNumber => TypeSet::INTEGER_TYPE,
            CastKind::FloatNumber => TypeSet::FLOAT_TYPE,
            CastKind::TextBytes => TypeSet::TEXT_TYPE,
            CastKind::BooleanValue => TypeSet::BOOLEAN_TYPE,
            CastKind::ArrayItems => TypeSet::ARRAY_TYPE,
            CastKind::JoinedPart | CastKind::OwnKey => TypeSet::MIXED_TYPE,
            _ => TypeSet::BOOLEAN_TYPE,
        }
    }

    /// The types `left <operator> right` can give, for sides of these
    /// types.
    pub fn find_arithmetic_types(
        arithmetic_operator: ArithmeticOperator,
        left_types: TypeSet,
        right_types: TypeSet,
    ) -> TypeSet {
        let both_have = |type_set: TypeSet| {
            !left_types.find_shared_types(type_set).is_empty_set()
                && !right_types.find_shared_types(type_set).is_empty_set()
        };
        match arithmetic_operator {
            ArithmeticOperator::ModuloOperator
            | ArithmeticOperator::ShiftLeftOperator
            | ArithmeticOperator::ShiftRightOperator
            | ArithmeticOperator::OrderOperator
            | ArithmeticOperator::LogicXorOperator => TypeSet::INTEGER_TYPE,
            ArithmeticOperator::BitNotOperator => {
                TypeSet::INTEGER_TYPE.join_types(left_types.find_shared_types(TypeSet::TEXT_TYPE))
            }
            ArithmeticOperator::BitAndOperator
            | ArithmeticOperator::BitOrOperator
            | ArithmeticOperator::BitXorOperator => {
                if both_have(TypeSet::TEXT_TYPE) {
                    TypeSet::INTEGER_TYPE.join_types(TypeSet::TEXT_TYPE)
                } else {
                    TypeSet::INTEGER_TYPE
                }
            }
            _ if TypeSet::FLOAT_TYPE.has_types(left_types)
                && TypeSet::NUMBER_TYPE.has_types(right_types)
                || TypeSet::FLOAT_TYPE.has_types(right_types)
                    && TypeSet::NUMBER_TYPE.has_types(left_types) =>
            {
                TypeSet::FLOAT_TYPE
            }
            ArithmeticOperator::AddOperator if both_have(TypeSet::ARRAY_TYPE) => {
                TypeSet::NUMBER_TYPE.join_types(TypeSet::ARRAY_TYPE)
            }
            _ => TypeSet::NUMBER_TYPE,
        }
    }

    /// The type as PHP writes it in messages: `string|int`, `?int`.
    pub fn write_text(self, message_writer: &mut impl Write) -> core::fmt::Result {
        if self == TypeSet::WRITTEN_MIXED_TYPE {
            return message_writer.write_str("mixed");
        }
        let has_null = self.has_types(TypeSet::NULL_TYPE);
        let named_items = [
            ("Closure", TypeSet::CLOSURE_TYPE),
            ("Traversable", TypeSet::TRAVERSABLE_TYPE),
            ("callable", TypeSet::CALLABLE_TYPE),
            ("array", TypeSet::ARRAY_TYPE),
            ("string", TypeSet::TEXT_TYPE),
            ("int", TypeSet::INTEGER_TYPE),
            ("float", TypeSet::FLOAT_TYPE),
            ("bool", TypeSet::BOOLEAN_TYPE),
            ("false", TypeSet::FALSE_TYPE),
            ("true", TypeSet::TRUE_TYPE),
            ("void", TypeSet::VOID_TYPE),
            ("never", TypeSet::NEVER_TYPE),
        ];
        let is_named = |type_set: TypeSet| {
            self.has_types(type_set)
                // `bool` stands for both.
                && (type_set == TypeSet::BOOLEAN_TYPE
                    || !TypeSet::BOOLEAN_TYPE.has_types(type_set)
                    || !self.has_types(TypeSet::BOOLEAN_TYPE))
        };
        let named_count = named_items
            .iter()
            .filter(|(_, type_set)| is_named(*type_set))
            .count();
        if has_null && named_count == 1 {
            message_writer.write_str("?")?;
        }
        let mut is_first = true;
        for (type_name, type_set) in named_items {
            if is_named(type_set) {
                if !is_first {
                    message_writer.write_str("|")?;
                }
                message_writer.write_str(type_name)?;
                is_first = false;
            }
        }
        match (has_null, named_count) {
            (true, 0) => message_writer.write_str("null"),
            (true, 2..) => message_writer.write_str("|null"),
            _ => Ok(()),
        }
    }
}

/// Whose rules a check of a type follows for a value of another type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StrictRule {
    /// No file involved has `declare(strict_types=1)`: PHP's conversions.
    NeverStrict = 0,
    /// The file has it: a whole number for a float is all it converts.
    AlwaysStrict = 1,
    /// The file of the call says, when the check runs.
    CallerDecides = 2,
}

impl StrictRule {
    pub fn create_rule(is_strict: bool) -> StrictRule {
        if is_strict {
            StrictRule::AlwaysStrict
        } else {
            StrictRule::NeverStrict
        }
    }
}

/// Who calls a function that the caller's own code doesn't reach (one of
/// another program, or nphp's own): whose rules the types of its
/// parameters follow, and whether an error shows the call's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallRule {
    /// PHP itself.
    InternalCall = 0,
    /// Code in a file with no `declare(strict_types=1)`.
    LooseCode = 1,
    /// Code in a file with it.
    StrictCode = 2,
}

impl CallRule {
    pub fn create_code(is_strict: bool) -> CallRule {
        if is_strict {
            CallRule::StrictCode
        } else {
            CallRule::LooseCode
        }
    }

    /// The rule of a number, as it was kept.
    pub fn find_rule(rule_number: u64) -> CallRule {
        match rule_number {
            1 => CallRule::LooseCode,
            2 => CallRule::StrictCode,
            _ => CallRule::InternalCall,
        }
    }
}

/// What a value of a type a check doesn't name becomes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TypeOutcome<'value> {
    /// Another value; a text is in the buffer given.
    BecomesValue(ValueView<'value>),
    /// PHP's TypeError.
    IsRefused,
}

/// What a value whose type `type_set` lacks becomes (PHP's
/// `zend_verify_scalar_type_hint`): what PHP warns about goes in
/// `notice_list`. Whether it can be called was asked before.
pub fn convert_typed_value<'value>(
    type_set: TypeSet,
    value_view: ValueView<'_>,
    is_strict: bool,
    value_buffer: &'value mut ValueBuffer,
    notice_list: &NoticeList,
) -> TypeOutcome<'value> {
    if let ValueView::NullValue | ValueView::ArrayItems(_) | ValueView::ClosureItem(_) = value_view
    {
        return TypeOutcome::IsRefused;
    }
    if is_strict
        && !(type_set.has_types(TypeSet::FLOAT_TYPE)
            && matches!(value_view, ValueView::IntegerNumber(_)))
    {
        return TypeOutcome::IsRefused;
    }
    if type_set.has_types(TypeSet::INTEGER_TYPE)
        && let Some(number_view) = convert_to_typed_integer(type_set, value_view, notice_list)
    {
        return TypeOutcome::BecomesValue(number_view);
    }
    if type_set.has_types(TypeSet::FLOAT_TYPE) {
        let float_value = match value_view {
            ValueView::IntegerNumber(integer_value) => Some(integer_value as f64),
            ValueView::BooleanValue(boolean_value) => Some(f64::from(u8::from(boolean_value))),
            ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
                TextNumber::WholeText(NumberValue::IntegerNumber(integer_value)) => {
                    Some(integer_value as f64)
                }
                TextNumber::WholeText(NumberValue::FloatNumber(float_value)) => Some(float_value),
                _ => None,
            },
            _ => None,
        };
        if let Some(float_value) = float_value {
            return TypeOutcome::BecomesValue(ValueView::FloatNumber(float_value));
        }
    }
    if type_set.has_types(TypeSet::TEXT_TYPE) && !matches!(value_view, ValueView::TextBytes(_)) {
        // A text of the value's own is no view of the buffer.
        let text_length = match value_view {
            ValueView::BooleanValue(boolean_value) => {
                value_buffer[0] = b'1';
                usize::from(boolean_value)
            }
            _ => {
                let mut written_buffer = ValueBuffer::default();
                let text_bytes = format_value(value_view, &mut written_buffer, notice_list);
                value_buffer[..text_bytes.len()].copy_from_slice(text_bytes);
                text_bytes.len()
            }
        };
        return TypeOutcome::BecomesValue(ValueView::TextBytes(&value_buffer[..text_length]));
    }
    if type_set.has_types(TypeSet::BOOLEAN_TYPE) {
        if let ValueView::FloatNumber(float_value) = value_view
            && float_value.is_nan()
        {
            notice_list.add_notice(ValueNotice::NotNumberCondition);
        }
        return TypeOutcome::BecomesValue(ValueView::BooleanValue(convert_to_boolean(value_view)));
    }
    TypeOutcome::IsRefused
}

/// What [`find_plain_conversion`] finds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlainConversion {
    BecomesNumber(NumberValue),
    /// The string of a whole number.
    BecomesDigits(i64),
}

/// The usual conversions of a value none of whose types is in `type_set`,
/// which have no message and need no long way: [`convert_typed_value`]
/// does all of them. Without `strict_types` (`is_loose`) a string of a
/// sign and up to 18 digits, or a float with no fraction, becomes a whole
/// number, and a whole number a string; always, a whole number becomes a
/// float.
#[inline(always)]
pub fn find_plain_conversion(
    type_set: TypeSet,
    value_view: ValueView<'_>,
    is_loose: bool,
) -> Option<PlainConversion> {
    let whole_number = match value_view {
        ValueView::IntegerNumber(whole_number) if type_set.has_types(TypeSet::FLOAT_TYPE) => {
            return Some(PlainConversion::BecomesNumber(NumberValue::FloatNumber(
                whole_number as f64,
            )));
        }
        _ if !is_loose => return None,
        ValueView::IntegerNumber(whole_number) if type_set.has_types(TypeSet::TEXT_TYPE) => {
            return Some(PlainConversion::BecomesDigits(whole_number));
        }
        _ if !type_set.has_types(TypeSet::INTEGER_TYPE) => return None,
        ValueView::TextBytes(text_bytes) => match text_bytes.strip_prefix(b"-") {
            Some(digit_bytes) => -read_digit_text(digit_bytes)?,
            None => read_digit_text(text_bytes)?,
        },
        ValueView::FloatNumber(float_number)
            if float_number.abs() < 1e18 && float_number as i64 as f64 == float_number =>
        {
            float_number as i64
        }
        _ => return None,
    };
    Some(PlainConversion::BecomesNumber(NumberValue::IntegerNumber(
        whole_number,
    )))
}

/// What a value becomes for a type with `int`; `None` when it is no whole
/// number. A numeric string may be a float beside it.
fn convert_to_typed_integer(
    type_set: TypeSet,
    value_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> Option<ValueView<'static>> {
    let (float_value, lossy_notice) = match value_view {
        ValueView::BooleanValue(boolean_value) => {
            return Some(ValueView::IntegerNumber(i64::from(boolean_value)));
        }
        ValueView::FloatNumber(float_value) => (float_value, ValueNotice::LossyFloat(float_value)),
        ValueView::TextBytes(text_bytes) => match parse_numeric_text(text_bytes) {
            TextNumber::WholeText(NumberValue::IntegerNumber(integer_value)) => {
                return Some(ValueView::IntegerNumber(integer_value));
            }
            TextNumber::WholeText(NumberValue::FloatNumber(float_value)) => {
                if type_set.has_types(TypeSet::FLOAT_TYPE) {
                    return Some(ValueView::FloatNumber(float_value));
                }
                (
                    float_value,
                    ValueNotice::LossyFloatText(ShortText::create_text(text_bytes)),
                )
            }
            _ => return None,
        },
        _ => return None,
    };
    if !is_integer_range(float_value) {
        return None;
    }
    if float_value as i64 as f64 != float_value {
        notice_list.add_notice(lossy_notice);
    }
    Some(ValueView::IntegerNumber(float_value as i64))
}

/// Where a call whose value is refused is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPlace<'name> {
    /// The script didn't make it: PHP did (a function for the end).
    PhpItself,
    /// A file and a line.
    KnownPlace(&'name [u8], u32),
    /// What reports the error knows: this byte stands for it.
    MarkByte(u8),
}

/// Which value a check refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedValue<'name> {
    /// The value of a parameter: its number, counted from 1, and its name;
    /// where the call is.
    GivenArgument {
        argument_number: u32,
        parameter_name: &'name [u8],
        call_place: CallPlace<'name>,
    },
    ReturnedValue,
}

/// PHP's TypeError for a value a function's type refuses. `given_name` is
/// the value's type (`none` when a function ends with no `return`).
pub fn write_type_refusal(
    function_name: &[u8],
    refused_value: RefusedValue<'_>,
    (type_set, given_name): (TypeSet, &str),
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    write_lossy_text(function_name, message_writer)?;
    match refused_value {
        RefusedValue::GivenArgument {
            argument_number,
            parameter_name,
            call_place,
        } => {
            write!(message_writer, "(): Argument #{argument_number} ($")?;
            write_lossy_text(parameter_name, message_writer)?;
            message_writer.write_str(") must be of type ")?;
            type_set.write_text(message_writer)?;
            write!(message_writer, ", {given_name} given")?;
            // What follows is the parameter's place.
            match call_place {
                CallPlace::PhpItself => {}
                CallPlace::KnownPlace(call_file, call_line) => {
                    message_writer.write_str(", called in ")?;
                    write_lossy_text(call_file, message_writer)?;
                    write!(message_writer, " on line {call_line} and defined")?;
                }
                CallPlace::MarkByte(place_mark) => {
                    message_writer.write_str(", called in ")?;
                    message_writer.write_char(char::from(place_mark))?;
                    message_writer.write_str(" and defined")?;
                }
            }
            Ok(())
        }
        RefusedValue::ReturnedValue if type_set == TypeSet::NEVER_TYPE => {
            message_writer.write_str("(): never-returning function must not implicitly return")
        }
        RefusedValue::ReturnedValue => {
            message_writer.write_str("(): Return value must be of type ")?;
            type_set.write_text(message_writer)?;
            write!(message_writer, ", {given_name} returned")
        }
    }
}
