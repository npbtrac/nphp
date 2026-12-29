//! PHP's `sprintf` and those like it, and `number_format` (epic 20, story
//! 2), written once for both modes.

use crate::array_blocks::{ArrayValue, ArrayView};
use crate::array_items::ItemValue;
use crate::number_functions::round_float;
use crate::own_arguments::ArgumentReader;
use crate::php_messages::{NoticeList, TextNotice, ValueNotice, write_exact_float};
use crate::text_functions::GiveNotices;
use crate::text_maker::{TextMaker, fail_text};
use crate::value_rules::*;
use core::fmt::Write;
use core::mem::MaybeUninit;

/// How many digits after the point a float is formatted with at most.
const MOST_PRECISION: i64 = 53;
/// The digits after the point when the format doesn't say.
const USUAL_PRECISION: i64 = 6;
/// The digits after the point `number_format` works out at most: the rest
/// are zeros.
const MOST_DECIMALS: usize = 318;
/// The mode of `round` that `number_format` rounds with.
const HALF_UP_MODE: i64 = 1;
const LARGEST_COUNT: i64 = i32::MAX as i64;
/// Room for a float with [`MOST_DECIMALS`]: the longest has 309 digits
/// before the point.
const LONG_FLOAT_SIZE: usize = 640;

/// The values a format takes.
#[derive(Clone, Copy)]
pub(crate) enum FormatValues<'call, 'value, ReadArgument> {
    /// Those of the call after the format.
    CallValues(&'call ReadArgument, u32),
    /// Those of an array with no place left out, and how many they are.
    ListValues(ArrayView<'value>),
}

impl<'value, ReadArgument: Fn(u32) -> ValueView<'value>> FormatValues<'_, 'value, ReadArgument> {
    fn count_values(&self) -> i64 {
        match *self {
            FormatValues::CallValues(_, value_count) => value_count.into(),
            FormatValues::ListValues(array_view) => array_view.count_elements() as i64,
        }
    }

    /// The value at an index, which is one of theirs.
    #[inline(always)]
    fn read_value(&self, value_index: i64) -> ValueView<'value> {
        match *self {
            FormatValues::CallValues(read_argument, _) => read_argument(value_index as u32 + 1),
            FormatValues::ListValues(array_view) => array_view
                .find_place_value(value_index as usize)
                .map_or(ValueView::NullValue, ItemValue::view_value),
        }
    }
}

/// The format and how far it is read.
struct FormatReader<'format> {
    format_bytes: &'format [u8],
    format_offset: usize,
}

impl FormatReader<'_> {
    /// The next byte; 0 at the end, as PHP's strings end with one.
    #[inline(always)]
    fn peek_byte(&self) -> u8 {
        self.format_bytes
            .get(self.format_offset)
            .copied()
            .unwrap_or(0)
    }

    /// The number that is next, whose first digit was seen; `None` past
    /// PHP's largest.
    fn read_count(&mut self) -> Option<i64> {
        let mut read_number = 0i64;
        while let digit_byte @ b'0'..=b'9' = self.peek_byte() {
            read_number = read_number
                .saturating_mul(10)
                .saturating_add(i64::from(digit_byte - b'0'));
            self.format_offset += 1;
        }
        (read_number < LARGEST_COUNT).then_some(read_number)
    }

    /// The index `<number>$` gives; `None` when the format doesn't have one
    /// next.
    fn read_value_index(&mut self) -> Result<Option<i64>, FunctionFailure<'static>> {
        let digit_count = self.format_bytes[self.format_offset..]
            .iter()
            .take_while(|format_byte| format_byte.is_ascii_digit())
            .count();
        if self.format_bytes.get(self.format_offset + digit_count) != Some(&b'$') {
            return Ok(None);
        }
        let value_index = self
            .read_count()
            .filter(|&value_number| value_number > 0)
            .ok_or(refuse_format(
                "Argument number specifier must be greater than zero and less than 2147483647",
            ))?;
        self.format_offset += 1;
        Ok(Some(value_index - 1))
    }
}

/// PHP's ValueError for a format, whose whole message is `error_message`.
#[cold]
fn refuse_format(error_message: &'static str) -> FunctionFailure<'static> {
    FunctionFailure::TextCall(TextCallFailure::WrongFormat(error_message))
}

/// How a value is written: what stands between `%` and the letter.
struct FieldRules {
    /// How many bytes it takes at least.
    field_width: usize,
    padding_byte: u8,
    is_left: bool,
    has_plus: bool,
    /// The number after the point, when there is one.
    precision: Option<i64>,
    /// Whether a digit or a `*` stands after the point.
    cuts_text: bool,
}

/// Writes the values as `format_bytes` says. `added_count` is how many
/// values of the call are not of `format_values`; `None` when those are of
/// an array.
pub(crate) fn format_values<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    text_maker: &mut TextMaker<'_>,
    format_bytes: &[u8],
    format_values: FormatValues<'_, 'value, ReadArgument>,
    (function_name, added_count): (&'static str, Option<i64>),
    give_notices: GiveNotices<'_>,
) -> Result<(), FunctionFailure<'static>> {
    let mut format_reader = FormatReader {
        format_bytes,
        format_offset: 0,
    };
    let value_count = format_values.count_values();
    let mut next_index = 0;
    // The last value the format asks for that there is none for.
    let mut missing_index = -1;
    let notice_list = NoticeList::default();
    while format_reader.format_offset < format_bytes.len() {
        let left_bytes = &format_bytes[format_reader.format_offset..];
        let plain_count = left_bytes
            .iter()
            .position(|&format_byte| format_byte == b'%')
            .unwrap_or(left_bytes.len());
        text_maker.push_bytes(&left_bytes[..plain_count]);
        if plain_count == left_bytes.len() {
            break;
        }
        format_reader.format_offset += plain_count + 1;
        if format_reader.peek_byte() == b'%' {
            text_maker.push_byte(b'%');
            format_reader.format_offset += 1;
            continue;
        }
        let mut field_rules = FieldRules {
            field_width: 0,
            padding_byte: b' ',
            is_left: false,
            has_plus: false,
            precision: None,
            cuts_text: false,
        };
        let mut value_index = None;
        if !format_reader.peek_byte().is_ascii_alphabetic() {
            value_index = format_reader.read_value_index()?;
            read_flags(&mut format_reader, &mut field_rules)?;
            if format_reader.peek_byte() == b'*' {
                format_reader.format_offset += 1;
                let width_index = find_index(&mut format_reader, &mut next_index)?;
                if width_index >= value_count {
                    missing_index = missing_index.max(width_index);
                    continue;
                }
                field_rules.field_width = match format_values.read_value(width_index) {
                    ValueView::IntegerNumber(field_width @ 0..=LARGEST_COUNT) => {
                        field_width as usize
                    }
                    ValueView::IntegerNumber(_) => {
                        return Err(refuse_format("Width must be between 0 and 2147483647"));
                    }
                    _ => return Err(refuse_format("Width must be an integer")),
                };
            } else if format_reader.peek_byte().is_ascii_digit() {
                field_rules.field_width = format_reader
                    .read_count()
                    .ok_or(refuse_format("Width must be between 0 and 2147483647"))?
                    as usize;
            }
            if format_reader.peek_byte() == b'.' {
                format_reader.format_offset += 1;
                field_rules.precision = Some(0);
                if format_reader.peek_byte() == b'*' {
                    format_reader.format_offset += 1;
                    let precision_index = find_index(&mut format_reader, &mut next_index)?;
                    if precision_index >= value_count {
                        missing_index = missing_index.max(precision_index);
                        continue;
                    }
                    field_rules.precision = match format_values.read_value(precision_index) {
                        ValueView::IntegerNumber(precision @ -1..=LARGEST_COUNT) => Some(precision),
                        ValueView::IntegerNumber(_) => {
                            return Err(refuse_format(
                                "Precision must be between -1 and 2147483647",
                            ));
                        }
                        _ => return Err(refuse_format("Precision must be an integer")),
                    };
                    field_rules.cuts_text = true;
                } else if format_reader.peek_byte().is_ascii_digit() {
                    field_rules.precision = Some(
                        format_reader
                            .read_count()
                            .ok_or(refuse_format("Precision must be between 0 and 2147483647"))?,
                    );
                    field_rules.cuts_text = true;
                }
            }
        }
        if format_reader.peek_byte() == b'l' {
            format_reader.format_offset += 1;
        }
        let value_index = value_index.unwrap_or_else(|| {
            next_index += 1;
            next_index - 1
        });
        if value_index >= value_count {
            missing_index = missing_index.max(value_index);
            continue;
        }
        let format_letter = format_reader.peek_byte();
        if field_rules.precision == Some(-1) && !matches!(format_letter, b'g' | b'G' | b'h' | b'H')
        {
            return Err(refuse_format(
                "Precision -1 is only supported for %g, %G, %h and %H",
            ));
        }
        if format_letter == 0 && format_reader.format_offset >= format_bytes.len() {
            return Err(refuse_format("Missing format specifier at end of string"));
        }
        write_field(
            text_maker,
            &field_rules,
            format_letter,
            format_values.read_value(value_index),
            (function_name, &notice_list),
        )?;
        if notice_list.has_notices() {
            give_notices(&notice_list);
        }
        format_reader.format_offset += 1;
        if text_maker.has_failed() {
            break;
        }
    }
    if missing_index < 0 {
        return Ok(());
    }
    Err(FunctionFailure::TextCall(match added_count {
        None => TextCallFailure::ShortArray(missing_index + 1, value_count),
        Some(added_count) => TextCallFailure::MissingValues(
            missing_index + added_count + 1,
            value_count + added_count,
        ),
    }))
}

/// The index of a value `*` stands for.
fn find_index(
    format_reader: &mut FormatReader<'_>,
    next_index: &mut i64,
) -> Result<i64, FunctionFailure<'static>> {
    Ok(match format_reader.read_value_index()? {
        Some(value_index) => value_index,
        None => {
            *next_index += 1;
            *next_index - 1
        }
    })
}

/// Reads ` `, `0`, `-`, `+` and `'<byte>`, in any order.
fn read_flags(
    format_reader: &mut FormatReader<'_>,
    field_rules: &mut FieldRules,
) -> Result<(), FunctionFailure<'static>> {
    loop {
        match format_reader.peek_byte() {
            padding_byte @ (b' ' | b'0') => field_rules.padding_byte = padding_byte,
            b'-' => field_rules.is_left = true,
            b'+' => field_rules.has_plus = true,
            b'\'' => {
                format_reader.format_offset += 1;
                field_rules.padding_byte = *format_reader
                    .format_bytes
                    .get(format_reader.format_offset)
                    .ok_or(refuse_format("Missing padding character"))?;
            }
            _ => return Ok(()),
        }
        format_reader.format_offset += 1;
    }
}

/// Writes one value as its letter says.
fn write_field(
    text_maker: &mut TextMaker<'_>,
    field_rules: &FieldRules,
    format_letter: u8,
    value_view: ValueView<'_>,
    (function_name, notice_list): (&'static str, &NoticeList),
) -> Result<(), FunctionFailure<'static>> {
    let find_whole = || match value_view {
        ValueView::IntegerNumber(integer_value) => integer_value,
        _ => match cast_value(CastKind::IntegerNumber, value_view, notice_list) {
            Some(ValueView::IntegerNumber(integer_value)) => integer_value,
            _ => 0,
        },
    };
    // A number with zeros after it would be another one.
    let whole_rules = |padding_byte| FieldRules {
        padding_byte: if field_rules.is_left && padding_byte == b'0' {
            b' '
        } else {
            padding_byte
        },
        ..*field_rules
    };
    match format_letter {
        b's' => {
            let mut value_buffer = ValueBuffer::default();
            let text_bytes = match value_view {
                ValueView::TextBytes(text_bytes) => text_bytes,
                ValueView::ClosureItem(_) => return Err(FunctionFailure::ClosureText),
                _ => format_value(value_view, &mut value_buffer, notice_list),
            };
            let kept_count = match field_rules.precision {
                Some(precision) if field_rules.cuts_text => {
                    text_bytes.len().min(precision as usize)
                }
                _ => text_bytes.len(),
            };
            push_padded(text_maker, field_rules, &text_bytes[..kept_count], false);
        }
        b'd' => {
            let integer_value = find_whole();
            let mut number_buffer = [0; 21];
            let digit_buffer = number_buffer.last_chunk_mut().expect("20 of 21 bytes");
            let digit_count = format_integer(integer_value, digit_buffer).len();
            let mut number_start = number_buffer.len() - digit_count;
            let has_plus = field_rules.has_plus && integer_value >= 0;
            if has_plus {
                number_start -= 1;
                number_buffer[number_start] = b'+';
            }
            push_padded(
                text_maker,
                &whole_rules(field_rules.padding_byte),
                &number_buffer[number_start..],
                has_plus || integer_value < 0,
            );
        }
        b'u' => {
            let mut digit_buffer = [0; 20];
            let digit_start =
                write_radix(find_whole() as u64, &mut digit_buffer, (10, LOWER_DIGITS));
            push_padded(
                text_maker,
                &whole_rules(field_rules.padding_byte),
                &digit_buffer[digit_start..],
                false,
            );
        }
        b'o' | b'x' | b'X' | b'b' => {
            let (base_number, digit_items) = match format_letter {
                b'o' => (8, LOWER_DIGITS),
                b'x' => (16, LOWER_DIGITS),
                b'X' => (16, b"0123456789ABCDEF"),
                _ => (2, LOWER_DIGITS),
            };
            let mut digit_buffer = [0; 64];
            let digit_start = write_radix(
                find_whole() as u64,
                &mut digit_buffer,
                (base_number, digit_items),
            );
            // With a number after the point PHP writes none of them.
            let digit_start = if field_rules.cuts_text {
                digit_buffer.len()
            } else {
                digit_start
            };
            push_padded(text_maker, field_rules, &digit_buffer[digit_start..], false);
        }
        b'c' => text_maker.push_byte(find_whole() as u8),
        b'%' => text_maker.push_byte(b'%'),
        b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'h' | b'H' => {
            let float_value = match value_view {
                ValueView::FloatNumber(float_value) => float_value,
                ValueView::IntegerNumber(integer_value) => integer_value as f64,
                _ => match cast_value(CastKind::FloatNumber, value_view, notice_list) {
                    Some(ValueView::FloatNumber(float_value)) => float_value,
                    _ => 0.0,
                },
            };
            let mut precision = field_rules.precision.unwrap_or(USUAL_PRECISION);
            if precision > MOST_PRECISION {
                notice_list.add_notice(ValueNotice::TextCall(TextNotice::LongPrecision(
                    function_name,
                    precision,
                )));
                precision = MOST_PRECISION;
            }
            write_float(
                text_maker,
                field_rules,
                format_letter,
                (float_value, precision),
            );
        }
        _ => {
            return Err(FunctionFailure::TextCall(TextCallFailure::UnknownLetter(
                format_letter,
            )));
        }
    }
    Ok(())
}

const LOWER_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// The digits of a number in a base, at the end of `digit_buffer`: where
/// they start.
#[inline(always)]
fn write_radix(
    mut left_number: u64,
    digit_buffer: &mut [u8],
    (base_number, digit_items): (u64, &[u8; 16]),
) -> usize {
    let mut digit_start = digit_buffer.len();
    loop {
        digit_start -= 1;
        digit_buffer[digit_start] = digit_items[(left_number % base_number) as usize % 16];
        left_number /= base_number;
        if left_number == 0 {
            return digit_start;
        }
    }
}

/// Writes `written_bytes` in a field. Zeros go between a sign, the first
/// byte then (`starts_signed`), and the rest.
#[inline(always)]
fn push_padded(
    text_maker: &mut TextMaker<'_>,
    field_rules: &FieldRules,
    written_bytes: &[u8],
    starts_signed: bool,
) {
    let padding_count = field_rules.field_width.saturating_sub(written_bytes.len());
    if padding_count == 0 {
        return text_maker.push_bytes(written_bytes);
    }
    push_far(
        text_maker,
        field_rules,
        written_bytes,
        (starts_signed, padding_count),
    );
}

/// [`push_padded`] of what is shorter than its field.
fn push_far(
    text_maker: &mut TextMaker<'_>,
    field_rules: &FieldRules,
    mut written_bytes: &[u8],
    (starts_signed, padding_count): (bool, usize),
) {
    if field_rules.is_left {
        text_maker.push_bytes(written_bytes);
        return text_maker.push_repeated(field_rules.padding_byte, padding_count);
    }
    if starts_signed
        && field_rules.padding_byte == b'0'
        && let Some((&sign_byte, left_bytes)) = written_bytes.split_first()
    {
        text_maker.push_byte(sign_byte);
        written_bytes = left_bytes;
    }
    text_maker.push_repeated(field_rules.padding_byte, padding_count);
    text_maker.push_bytes(written_bytes);
}

/// Writes a float as its letter says.
fn write_float(
    text_maker: &mut TextMaker<'_>,
    field_rules: &FieldRules,
    format_letter: u8,
    (float_value, precision): (f64, i64),
) {
    if !float_value.is_finite() {
        let named_bytes: &[u8] = if float_value.is_nan() {
            b"NaN"
        } else if float_value < 0.0 {
            b"-INF"
        } else {
            b"INF"
        };
        // PHP leaves the width out, and with `+` and zeros writes the sign
        // over the first letter.
        if field_rules.has_plus
            && field_rules.padding_byte == b'0'
            && !field_rules.is_left
            && float_value != f64::NEG_INFINITY
        {
            text_maker.push_byte(b'+');
            return text_maker.push_bytes(&named_bytes[1..]);
        }
        return text_maker.push_bytes(named_bytes);
    }
    let mut float_text = FloatText::create_text();
    // Only the letters for the fewest digits show the sign of -0.0.
    let is_negative = match format_letter {
        b'e' | b'E' | b'f' | b'F' => float_value < 0.0,
        _ => float_value.is_sign_negative(),
    };
    let size_value = float_value.abs();
    match format_letter {
        b'f' | b'F' => float_text.write_fixed(size_value, precision as usize),
        b'e' | b'E' => float_text.write_scientific(size_value, precision as usize, format_letter),
        _ => float_text.write_shortest(
            size_value,
            precision,
            if matches!(format_letter, b'G' | b'H') {
                b'E'
            } else {
                b'e'
            },
        ),
    }
    let sign_byte = if is_negative {
        Some(b'-')
    } else {
        field_rules.has_plus.then_some(b'+')
    };
    push_padded(
        text_maker,
        field_rules,
        float_text.find_signed(sign_byte),
        sign_byte.is_some(),
    );
}

/// The text of a float that is not below 0, with a free byte before it for
/// its sign.
struct FloatText {
    /// Written between `text_start` and `text_end`.
    text_bytes: [MaybeUninit<u8>; LONG_FLOAT_SIZE],
    text_start: usize,
    text_end: usize,
}

impl FloatText {
    #[inline(always)]
    fn create_text() -> FloatText {
        FloatText {
            text_bytes: [MaybeUninit::uninit(); LONG_FLOAT_SIZE],
            text_start: 1,
            text_end: 1,
        }
    }

    /// Its bytes, with the sign, if any, added to them.
    #[inline(always)]
    fn find_signed(&mut self, sign_byte: Option<u8>) -> &[u8] {
        if let Some(sign_byte) = sign_byte {
            self.push_front(sign_byte);
        }
        self.find_written()
    }

    #[inline(always)]
    fn find_written(&mut self) -> &mut [u8] {
        let written_bytes = &mut self.text_bytes[self.text_start..self.text_end];
        // Safety: the bytes between the two were written.
        unsafe {
            core::slice::from_raw_parts_mut(
                written_bytes.as_mut_ptr().cast::<u8>(),
                written_bytes.len(),
            )
        }
    }

    #[inline(always)]
    fn push_front(&mut self, pushed_byte: u8) {
        self.text_start -= 1;
        self.text_bytes[self.text_start].write(pushed_byte);
    }

    /// With exactly `decimal_count` digits after the point, rounded to the
    /// even one when the float is just between two.
    fn write_fixed(&mut self, size_value: f64, decimal_count: usize) {
        if let Some(scaled_number) = scale_exactly(size_value, decimal_count) {
            self.write_scaled(scaled_number, decimal_count);
            return;
        }
        let _ = write!(self, "{size_value:.decimal_count$}");
    }

    /// `scaled_number / 10^decimal_count`, with all its digits.
    #[inline(always)]
    fn write_scaled(&mut self, mut left_number: u64, decimal_count: usize) {
        // 20 digits at most, a point and a sign.
        self.text_end = 32;
        self.text_start = self.text_end;
        for _ in 0..decimal_count {
            self.push_front(b'0' + (left_number % 10) as u8);
            left_number /= 10;
        }
        if decimal_count > 0 {
            self.push_front(b'.');
        }
        loop {
            self.push_front(b'0' + (left_number % 10) as u8);
            left_number /= 10;
            if left_number == 0 {
                return;
            }
        }
    }

    /// `d.ddde+d`, with `decimal_count` digits after the point.
    fn write_scientific(&mut self, size_value: f64, decimal_count: usize, exponent_letter: u8) {
        let _ = write!(self, "{size_value:.decimal_count$e}");
        self.sign_exponent(exponent_letter);
    }

    /// PHP's form of the exponent that Rust wrote.
    fn sign_exponent(&mut self, exponent_letter: u8) {
        let written_bytes = self.find_written();
        let Some(letter_index) = written_bytes.iter().position(|&byte| byte == b'e') else {
            return;
        };
        written_bytes[letter_index] = exponent_letter;
        if written_bytes[letter_index + 1] != b'-' {
            self.push_text(b"+");
            self.find_written()[letter_index + 1..].rotate_right(1);
        }
    }

    /// With `digit_count` digits at most, with no zeros at the end, and
    /// with an exponent when it is a small or a large one; -1 for as many
    /// digits as give the float back.
    fn write_shortest(&mut self, size_value: f64, digit_count: i64, exponent_letter: u8) {
        if digit_count < 0 {
            let _ = write_exact_float(size_value, self);
            for text_byte in self.find_written() {
                if *text_byte == b'E' {
                    *text_byte = exponent_letter;
                }
            }
            return;
        }
        if size_value == 0.0 {
            return self.push_text(b"0");
        }
        let digit_count = (digit_count as usize).max(1);
        let mut digit_text = FloatText::create_text();
        let _ = write!(digit_text, "{size_value:.0$e}", digit_count - 1);
        let written_bytes = &*digit_text.find_written();
        let letter_index = written_bytes
            .iter()
            .position(|&text_byte| text_byte == b'e')
            .unwrap_or(written_bytes.len());
        let (mantissa_bytes, exponent_bytes) = written_bytes.split_at(letter_index);
        let exponent_value: i32 = core::str::from_utf8(&exponent_bytes[1..])
            .ok()
            .and_then(|exponent_text| exponent_text.parse().ok())
            .unwrap_or(0);
        let mut digit_items = [0; MOST_PRECISION as usize];
        let mut found_count = 0;
        for &mantissa_byte in mantissa_bytes {
            if mantissa_byte != b'.' && found_count < digit_items.len() {
                digit_items[found_count] = mantissa_byte;
                found_count += 1;
            }
        }
        while found_count > 1 && digit_items[found_count - 1] == b'0' {
            found_count -= 1;
        }
        let digit_items = &digit_items[..found_count];
        let point_place = exponent_value + 1;
        if point_place < -3 || point_place > digit_count as i32 {
            self.push_text(&digit_items[..1]);
            self.push_text(b".");
            self.push_text(if found_count == 1 {
                b"0"
            } else {
                &digit_items[1..]
            });
            self.push_text(&[
                exponent_letter,
                if exponent_value < 0 { b'-' } else { b'+' },
            ]);
            let _ = write!(self, "{}", exponent_value.unsigned_abs());
        } else if point_place <= 0 {
            self.push_text(b"0.");
            self.push_text(&b"000"[..(-point_place) as usize]);
            self.push_text(digit_items);
        } else {
            let whole_count = point_place as usize;
            for digit_index in 0..whole_count.max(found_count) {
                if digit_index == whole_count {
                    self.push_text(b".");
                }
                self.push_text(&[digit_items.get(digit_index).copied().unwrap_or(b'0')]);
            }
        }
    }

    fn push_text(&mut self, pushed_bytes: &[u8]) {
        if let Some(free_bytes) = self
            .text_bytes
            .get_mut(self.text_end..self.text_end + pushed_bytes.len())
        {
            free_bytes.write_copy_of_slice(pushed_bytes);
            self.text_end += pushed_bytes.len();
        }
    }
}

impl Write for FloatText {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        self.push_text(written_text.as_bytes());
        Ok(())
    }
}

/// `size_value * 10^decimal_count` as a whole number, rounded to the even
/// one when it is just between two; `None` when that takes more than 64
/// bits. The float is a whole number of 53 bits times a power of two, so
/// 128 bits hold every digit of the product.
#[inline(always)]
pub(crate) fn scale_exactly(size_value: f64, decimal_count: usize) -> Option<u64> {
    let ten_power = u128::from(*TEN_WHOLE_POWERS.get(decimal_count)?);
    let float_bits = size_value.to_bits();
    let exponent_bits = (float_bits >> 52) as i32;
    let fraction_bits = float_bits & ((1 << 52) - 1);
    let (whole_bits, shift_count) = if exponent_bits == 0 {
        (fraction_bits, 1074)
    } else {
        (fraction_bits | 1 << 52, 1075 - exponent_bits)
    };
    let scaled_bits = u128::from(whole_bits) * ten_power;
    let scaled_number = match shift_count {
        // Below a half: the product has 103 bits at most.
        105.. => 0,
        1..105 => {
            let whole_part = scaled_bits >> shift_count;
            let left_part = scaled_bits & ((1 << shift_count) - 1);
            let half_part = 1 << (shift_count - 1);
            whole_part
                + u128::from(
                    left_part > half_part || (left_part == half_part && whole_part & 1 == 1),
                )
        }
        -10..=0 => scaled_bits << -shift_count,
        _ => return None,
    };
    u64::try_from(scaled_number).ok()
}

/// 10^0 to 10^15.
pub(crate) const TEN_WHOLE_POWERS: [u64; 16] = {
    let mut power_items = [1; 16];
    let mut power_index = 1;
    while power_index < power_items.len() {
        power_items[power_index] = power_items[power_index - 1] * 10;
        power_index += 1;
    }
    power_items
};

/// The values of an array in their order, with no place left out: the
/// array itself, or a new one.
pub(crate) fn list_whole_values(
    array_view: ArrayView<'_>,
) -> Result<ArrayValue, FunctionFailure<'static>> {
    if array_view.is_filled_whole() {
        return Ok(array_view.share_array());
    }
    let mut value_list =
        ArrayValue::create_with_room(false, array_view.count_elements()).ok_or_else(fail_text)?;
    for place_index in 0..array_view.count_places() {
        if let Some(item_value) = array_view.find_place_value(place_index) {
            value_list
                .append_item(item_value.copy_item())
                .map_err(|_| fail_text())?;
        }
    }
    Ok(value_list)
}

/// `number_format`.
pub(crate) fn format_number<'value>(
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
) -> Result<ItemValue, FunctionFailure<'static>> {
    let given_number = if (argument_reader.read_argument)(0) == ValueView::NullValue
        && !argument_reader.is_strict
    {
        // PHP names the parameter's type here, and what it takes below.
        argument_reader.add_null_notice(0, "float");
        NumberValue::IntegerNumber(0)
    } else {
        argument_reader.find_number(0)?
    };
    let argument_count = argument_reader.argument_count;
    let decimal_count = if argument_count > 1 {
        argument_reader.find_integer(1, "int")?
    } else {
        0
    };
    let mut point_buffer = ValueBuffer::default();
    let mut group_buffer = ValueBuffer::default();
    let point_bytes = find_separator(argument_reader, 2, (b".", &mut point_buffer))?;
    let group_bytes = find_separator(argument_reader, 3, (b",", &mut group_buffer))?;
    let mut text_maker = TextMaker::create_maker();
    let whole_number = match given_number {
        NumberValue::IntegerNumber(whole_number) => Some(whole_number),
        // Such a float has no fraction.
        NumberValue::FloatNumber(float_value)
            if float_value.abs() >= 4_503_599_627_370_496.0
                && float_value >= i64::MIN as f64
                && float_value < -(i64::MIN as f64) =>
        {
            Some(float_value as i64)
        }
        NumberValue::FloatNumber(_) => None,
    };
    let mut float_text = FloatText::create_text();
    let (is_negative, digit_bytes, fraction_bytes): (bool, &[u8], &[u8]) =
        if let Some(whole_number) = whole_number {
            let rounded_number = round_whole(whole_number.unsigned_abs(), decimal_count);
            float_text.write_scaled(rounded_number, 0);
            (
                whole_number < 0 && rounded_number != 0,
                float_text.find_signed(None),
                b"",
            )
        } else {
            let float_value = given_number.convert_to_float();
            let place_count = decimal_count.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
            let rounded_value = round_float(float_value.abs(), place_count, HALF_UP_MODE);
            if !rounded_value.is_finite() {
                text_maker.push_bytes(if rounded_value.is_nan() {
                    b"nan"
                } else {
                    b"inf"
                });
                return text_maker.finish_text();
            }
            let shown_count = (place_count.max(0) as usize).min(MOST_DECIMALS);
            float_text.write_fixed(rounded_value, shown_count);
            let written_bytes = float_text.find_signed(None);
            let digit_count = written_bytes.len() - shown_count - usize::from(shown_count > 0);
            (
                float_value < 0.0 && rounded_value != 0.0,
                &written_bytes[..digit_count],
                &written_bytes[written_bytes.len() - shown_count..],
            )
        };
    if is_negative {
        text_maker.push_byte(b'-');
    }
    let first_count = (digit_bytes.len() - 1) % 3 + 1;
    text_maker.push_bytes(&digit_bytes[..first_count]);
    for digit_group in digit_bytes[first_count..].as_chunks::<3>().0 {
        text_maker.push_bytes(group_bytes);
        text_maker.push_bytes(digit_group);
    }
    if decimal_count > 0 {
        text_maker.push_bytes(point_bytes);
        text_maker.push_bytes(fraction_bytes);
        // PHP has no more digits than its numbers for places count.
        let shown_places = match whole_number {
            Some(_) => decimal_count,
            None => decimal_count.min(LARGEST_COUNT),
        };
        text_maker.push_repeated(b'0', shown_places as usize - fraction_bytes.len());
    }
    text_maker.finish_text()
}

/// What stands between groups of digits, or before the fraction:
/// `usual_bytes` when the call gives none, or `null`.
fn find_separator<'text, 'value: 'text>(
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    argument_index: u32,
    (usual_bytes, value_buffer): (&'static [u8], &'text mut ValueBuffer),
) -> Result<&'text [u8], FunctionFailure<'static>> {
    if argument_reader.argument_count <= argument_index
        || (argument_reader.read_argument)(argument_index) == ValueView::NullValue
    {
        return Ok(usual_bytes);
    }
    argument_reader.convert_text(argument_index, "?string", value_buffer)
}

/// A whole number rounded to a place before the point, when
/// `decimal_count` is below 0.
fn round_whole(whole_number: u64, decimal_count: i64) -> u64 {
    let place_count = match decimal_count {
        0.. => return whole_number,
        -19..0 => decimal_count.unsigned_abs() as u32,
        _ => return 0,
    };
    let ten_power = 10u64.pow(place_count);
    let left_number = whole_number % ten_power;
    let round_number = whole_number - left_number;
    if left_number >= ten_power / 2 {
        round_number.wrapping_add(ten_power)
    } else {
        round_number
    }
}
