//! PHP's `sscanf` (epic 20, story 2), written once for both modes: a string
//! read as a format says. As in PHP both end at their first zero byte.

use crate::array_blocks::{ArrayValue, ArrayView};
use crate::array_items::{ItemValue, KeyBlock};
use crate::text_maker::fail_text;
use crate::value_rules::*;

/// The largest place `%<place>$d` can name when the call has no variables.
const MOST_PLACES: usize = 255;
/// How many bytes of a number are read.
const NUMBER_SIZE: usize = 63;
/// No number of so many digits is too large.
const SAFE_DIGITS: usize = 18;

/// PHP's ValueError for a format.
#[cold]
fn refuse_format(error_message: &'static str) -> FunctionFailure<'static> {
    FunctionFailure::TextCall(TextCallFailure::WrongFormat(error_message))
}

/// Bytes read one by one, which end with zeros.
#[derive(Clone, Copy)]
pub(crate) struct ByteReader<'text> {
    text_bytes: &'text [u8],
    pub(crate) text_offset: usize,
}

impl<'text> ByteReader<'text> {
    fn create_reader(text_bytes: &'text [u8]) -> ByteReader<'text> {
        let text_length = text_bytes
            .iter()
            .position(|&text_byte| text_byte == 0)
            .unwrap_or(text_bytes.len());
        ByteReader {
            text_bytes: &text_bytes[..text_length],
            text_offset: 0,
        }
    }

    /// One that reads zero bytes too.
    #[inline(always)]
    pub(crate) fn create_whole(text_bytes: &'text [u8]) -> ByteReader<'text> {
        ByteReader {
            text_bytes,
            text_offset: 0,
        }
    }

    #[inline(always)]
    pub(crate) fn peek_byte(&self) -> u8 {
        self.text_bytes.get(self.text_offset).copied().unwrap_or(0)
    }

    #[inline(always)]
    pub(crate) fn read_byte(&mut self) -> u8 {
        let next_byte = self.peek_byte();
        self.text_offset += 1;
        next_byte
    }

    #[inline(always)]
    pub(crate) fn is_ended(&self) -> bool {
        self.text_offset >= self.text_bytes.len()
    }

    #[inline(always)]
    pub(crate) fn skip_spaces(&mut self) {
        while is_space(self.peek_byte()) {
            self.text_offset += 1;
        }
    }

    /// The number that is next; 0 without one.
    fn read_count(&mut self) -> usize {
        let mut read_number = 0usize;
        while let digit_byte @ b'0'..=b'9' = self.peek_byte() {
            read_number = read_number
                .saturating_mul(10)
                .saturating_add(usize::from(digit_byte - b'0'));
            self.text_offset += 1;
        }
        read_number
    }

    /// The number that is next when it has up to [`SAFE_DIGITS`]; `None` for
    /// any other, and then nothing is read.
    #[inline(always)]
    fn read_short_number(&mut self) -> Option<i64> {
        let mut read_number = 0;
        let mut digit_count = 0;
        for &text_byte in self.text_bytes.get(self.text_offset..)? {
            let digit_number = text_byte.wrapping_sub(b'0');
            if digit_number > 9 {
                break;
            }
            if digit_count == SAFE_DIGITS {
                return None;
            }
            read_number = read_number * 10 + i64::from(digit_number);
            digit_count += 1;
        }
        self.text_offset += digit_count;
        (digit_count > 0).then_some(read_number)
    }

    /// The place `<place>$` names; `None` when the format doesn't have one
    /// next, and then nothing is read.
    fn read_place(&mut self) -> Option<usize> {
        let start_offset = self.text_offset;
        if self.peek_byte().is_ascii_digit() {
            let place_number = self.read_count();
            if self.peek_byte() == b'$' {
                self.text_offset += 1;
                return Some(place_number);
            }
            self.text_offset = start_offset;
        }
        None
    }
}

#[inline(always)]
pub(crate) fn is_space(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t'..=b'\r')
}

/// Whether the format is right, and how many values it reads. (PHP's
/// `ValidateFormat`.)
fn check_format(
    mut format_reader: ByteReader<'_>,
    variable_count: usize,
) -> Result<usize, FunctionFailure<'static>> {
    let mut names_places = false;
    let mut counts_places = false;
    let mut place_index = 0;
    let mut most_place = 0;
    let mut use_counts = [0u8; MOST_PLACES + 1];
    let bad_place = |names_places: bool| {
        refuse_format(if names_places {
            "\"%n$\" argument index out of range"
        } else {
            "Different numbers of variable names and field specifiers"
        })
    };
    while !format_reader.is_ended() {
        if format_reader.read_byte() != b'%' {
            continue;
        }
        if format_reader.peek_byte() == b'%' {
            format_reader.text_offset += 1;
            continue;
        }
        let is_left_out = format_reader.peek_byte() == b'*';
        if is_left_out {
            format_reader.text_offset += 1;
        } else {
            let named_place = format_reader.read_place();
            names_places |= named_place.is_some();
            counts_places |= named_place.is_none();
            if names_places && counts_places {
                return Err(refuse_format(
                    "cannot mix \"%\" and \"%n$\" conversion specifiers",
                ));
            }
            if let Some(named_place) = named_place {
                let place_limit = match variable_count {
                    0 => MOST_PLACES,
                    _ => variable_count,
                };
                if !(1..=place_limit).contains(&named_place) {
                    return Err(bad_place(true));
                }
                if variable_count == 0 {
                    most_place = most_place.max(named_place);
                }
                place_index = named_place - 1;
            }
        }
        format_reader.read_count();
        if matches!(format_reader.peek_byte(), b'l' | b'L' | b'h') {
            format_reader.text_offset += 1;
        }
        if !is_left_out && variable_count > 0 && place_index >= variable_count {
            return Err(bad_place(names_places));
        }
        match format_reader.read_byte() {
            b'n' | b'd' | b'D' | b'i' | b'o' | b'x' | b'X' | b'u' | b'f' | b'e' | b'E' | b'g'
            | b's' | b'c' => {}
            b'[' => {
                read_byte_set(&mut format_reader)
                    .ok_or_else(|| refuse_format("Unmatched [ in format string"))?;
            }
            other_letter => {
                return Err(FunctionFailure::TextCall(
                    TextCallFailure::UnknownConversion(other_letter),
                ));
            }
        }
        if !is_left_out {
            // Counted places are used once each.
            if let Some(use_count) = use_counts.get_mut(place_index)
                && !counts_places
            {
                *use_count = use_count.saturating_add(1);
            }
            place_index += 1;
        }
    }
    let value_count = match (variable_count, most_place) {
        (0, 0) => place_index,
        (0, _) => most_place,
        _ => variable_count,
    };
    if counts_places || !names_places {
        if place_index < value_count {
            return Err(refuse_format(
                "Variable is not assigned by any conversion specifiers",
            ));
        }
        return Ok(value_count);
    }
    for &use_count in &use_counts[..value_count] {
        if use_count > 1 {
            return Err(refuse_format(
                "Variable is assigned by multiple \"%n$\" conversion specifiers",
            ));
        }
        if use_count == 0 && most_place == 0 {
            return Err(refuse_format(
                "Variable is not assigned by any conversion specifiers",
            ));
        }
    }
    Ok(value_count)
}

/// The bytes between `[` and `]`, and whether those not among them are
/// meant; `None` when there is no `]`.
#[inline]
pub(crate) fn read_byte_set<'format>(
    format_reader: &mut ByteReader<'format>,
) -> Option<(&'format [u8], bool)> {
    let is_excluding = format_reader.peek_byte() == b'^';
    if is_excluding {
        format_reader.text_offset += 1;
    }
    let set_start = format_reader.text_offset;
    let left_bytes = format_reader.text_bytes.get(set_start..)?;
    // A `]` that is first is one of the bytes.
    let set_length = 1 + left_bytes
        .get(1..)?
        .iter()
        .position(|&set_byte| set_byte == b']')?;
    format_reader.text_offset = set_start + set_length + 1;
    Some((&left_bytes[..set_length], is_excluding))
}

/// Whether a set of bytes ([`read_byte_set`]) has `text_byte`, with
/// `a-z` as all from the one to the other.
#[inline]
pub(crate) fn has_byte(set_bytes: &[u8], text_byte: u8) -> bool {
    let mut set_index = 0;
    // A `-` that is first is itself.
    if let Some(&first_byte @ (b']' | b'-')) = set_bytes.first() {
        if first_byte == text_byte {
            return true;
        }
        set_index = 1;
    }
    let mut start_byte = set_bytes.first().copied().unwrap_or(0);
    while let Some(&set_byte) = set_bytes.get(set_index) {
        let next_byte = set_bytes.get(set_index + 1).copied();
        set_index += 1;
        if next_byte == Some(b'-') {
            start_byte = set_byte;
        } else if set_byte == b'-' {
            let Some(end_byte) = next_byte else {
                return text_byte == start_byte || text_byte == b'-';
            };
            set_index += 1;
            // PHP compares them as signed bytes.
            let (start_number, end_number) = (start_byte as i8, end_byte as i8);
            let low_number = start_number.min(end_number);
            if (low_number..=start_number.max(end_number)).contains(&(text_byte as i8)) {
                return true;
            }
        } else if set_byte == text_byte {
            return true;
        }
    }
    false
}

/// `sscanf`: the list of what was read, `null` where nothing was; -1 or
/// `null` when the string ended before the first of them. With
/// `kept_values`, what the variables of a call that gives some have: how
/// many were read (or -1), then what each variable has then.
pub(crate) fn scan_text(
    text_bytes: &[u8],
    format_bytes: &[u8],
    kept_values: Option<ArrayView<'_>>,
) -> Result<ItemValue, FunctionFailure<'static>> {
    let variable_count = kept_values.map_or(0, |kept_values| kept_values.count_elements());
    let mut format_reader = ByteReader::create_reader(format_bytes);
    let value_count = check_format(format_reader, variable_count)?;
    let first_place = usize::from(variable_count > 0);
    let mut value_list =
        ArrayValue::create_with_room(false, value_count + first_place).ok_or_else(fail_text)?;
    for place_index in 0..value_count + first_place {
        let kept_item = kept_values
            .filter(|_| place_index > 0)
            .and_then(|kept_values| kept_values.find_place_value(place_index - 1));
        value_list
            .append_item(kept_item.map_or_else(create_null, |kept_item| kept_item.copy_item()))
            .map_err(|_| fail_text())?;
    }
    let mut read_count = 0;
    let ends_early = scan_fields(
        &mut ByteReader::create_reader(text_bytes),
        &mut format_reader,
        &mut |place_index, scanned_value| {
            if let Some(scanned_value) = scanned_value
                && let Some(place_item) = value_list.find_own_item(place_index + first_place)
            {
                *place_item = scanned_value.create_item().ok_or_else(fail_text)?;
            }
            read_count += 1;
            Ok(())
        },
    )?;
    let is_empty = ends_early && read_count == 0;
    if variable_count == 0 {
        return Ok(if is_empty {
            create_null()
        } else {
            ItemValue::create_array(value_list)
        });
    }
    if let Some(count_item) = value_list.find_own_item(0) {
        *count_item = ItemValue::create_integer(if is_empty { -1 } else { read_count });
    }
    Ok(ItemValue::create_array(value_list))
}

fn create_null() -> ItemValue {
    ItemValue::NULL_VALUE
}

/// What a field read.
enum ScannedValue<'text> {
    WholeNumber(i64),
    /// A number too large for `%u` to give as one.
    LargeNumber(u64),
    FloatNumber(f64),
    TextBytes(&'text [u8]),
}

impl ScannedValue<'_> {
    fn create_item(self) -> Option<ItemValue> {
        Some(match self {
            ScannedValue::WholeNumber(whole_number) => ItemValue::create_integer(whole_number),
            ScannedValue::FloatNumber(float_number) => {
                ItemValue::create_number(NumberValue::FloatNumber(float_number))
            }
            ScannedValue::TextBytes(text_bytes) => {
                ItemValue::create_text(KeyBlock::copy_bytes(text_bytes)?)
            }
            ScannedValue::LargeNumber(mut left_number) => {
                let mut digit_bytes = [0; 20];
                let mut digit_start = digit_bytes.len();
                while left_number > 0 {
                    digit_start -= 1;
                    digit_bytes[digit_start] = b'0' + (left_number % 10) as u8;
                    left_number /= 10;
                }
                ItemValue::create_text(KeyBlock::copy_bytes(&digit_bytes[digit_start..])?)
            }
        })
    }
}

/// What takes a field's place, and its value if it isn't left out.
type GiveField<'give> =
    &'give mut dyn FnMut(usize, Option<ScannedValue<'_>>) -> Result<(), FunctionFailure<'static>>;

/// Reads the fields of a format that was checked: `give_field` gets each
/// one's place and value, `None` for one that is left out (`%*d`). Whether
/// the string ended where the format wants more.
fn scan_fields(
    text_reader: &mut ByteReader<'_>,
    format_reader: &mut ByteReader<'_>,
    give_field: GiveField<'_>,
) -> Result<bool, FunctionFailure<'static>> {
    let mut place_index = 0;
    while !format_reader.is_ended() {
        let format_byte = format_reader.read_byte();
        if is_space(format_byte) {
            text_reader.skip_spaces();
            continue;
        }
        if format_byte != b'%' || format_reader.peek_byte() == b'%' {
            if format_byte == b'%' {
                format_reader.text_offset += 1;
            }
            if text_reader.is_ended() {
                return Ok(true);
            }
            if text_reader.read_byte() != format_byte {
                return Ok(false);
            }
            continue;
        }
        let is_left_out = format_reader.peek_byte() == b'*';
        if is_left_out {
            format_reader.text_offset += 1;
        } else if let Some(named_place) = format_reader.read_place() {
            place_index = named_place - 1;
        }
        let field_width = format_reader.read_count();
        if matches!(format_reader.peek_byte(), b'l' | b'L' | b'h') {
            format_reader.text_offset += 1;
        }
        let format_letter = format_reader.read_byte();
        let scanned_value = if format_letter == b'n' {
            ScannedValue::WholeNumber(text_reader.text_offset as i64)
        } else {
            if text_reader.is_ended() {
                return Ok(true);
            }
            if !matches!(format_letter, b'c' | b'[') {
                text_reader.skip_spaces();
                if text_reader.is_ended() {
                    return Ok(true);
                }
            }
            match format_letter {
                b's' | b'c' | b'[' => {
                    let most_count = match field_width {
                        0 if format_letter == b'c' => 1,
                        0 => usize::MAX,
                        _ => field_width,
                    };
                    let byte_set = match format_letter {
                        b'[' => read_byte_set(format_reader),
                        _ => None,
                    };
                    let left_bytes = &text_reader.text_bytes[text_reader.text_offset..];
                    let found_count = left_bytes
                        .iter()
                        .take(most_count)
                        .take_while(|&&text_byte| match byte_set {
                            Some((set_bytes, is_excluding)) => {
                                has_byte(set_bytes, text_byte) != is_excluding
                            }
                            None => !is_space(text_byte),
                        })
                        .count();
                    if byte_set.is_some() && found_count == 0 {
                        return Ok(false);
                    }
                    text_reader.text_offset += found_count;
                    ScannedValue::TextBytes(&left_bytes[..found_count])
                }
                b'f' | b'e' | b'E' | b'g' => match scan_float(text_reader, field_width) {
                    Some(float_number) => ScannedValue::FloatNumber(float_number),
                    None => return Ok(text_reader.is_ended()),
                },
                _ => match scan_whole(text_reader, (format_letter, field_width)) {
                    Some(scanned_number) => scanned_number,
                    None => return Ok(text_reader.is_ended()),
                },
            }
        };
        if is_left_out {
            give_field(place_index, None)?;
        } else {
            give_field(place_index, Some(scanned_value))?;
            place_index += 1;
        }
    }
    Ok(false)
}

/// How many bytes a number may take.
fn limit_width(field_width: usize) -> usize {
    match field_width {
        1..=NUMBER_SIZE => field_width,
        _ => NUMBER_SIZE,
    }
}

/// A whole number, as the letter of its field says; `None` without a digit.
fn scan_whole(
    text_reader: &mut ByteReader<'_>,
    (format_letter, field_width): (u8, usize),
) -> Option<ScannedValue<'static>> {
    let mut base_number: u64 = match format_letter {
        b'i' => 0,
        b'o' => 8,
        b'x' | b'X' => 16,
        _ => 10,
    };
    let mut left_width = limit_width(field_width);
    let is_negative = text_reader.peek_byte() == b'-';
    if matches!(text_reader.peek_byte(), b'-' | b'+') {
        text_reader.text_offset += 1;
        left_width -= 1;
    }
    if format_letter == b'd'
        && left_width > SAFE_DIGITS
        && let Some(short_number) = text_reader.read_short_number()
    {
        return Some(ScannedValue::WholeNumber(if is_negative {
            -short_number
        } else {
            short_number
        }));
    }
    let mut has_digit = false;
    let mut is_too_large = false;
    let mut read_number = 0u64;
    // `0x`: PHP takes it only with no sign before it.
    let is_signed = left_width < limit_width(field_width);
    if left_width > 0 && text_reader.peek_byte() == b'0' && matches!(base_number, 0 | 16) {
        text_reader.text_offset += 1;
        left_width -= 1;
        has_digit = true;
        if left_width > 0 && !is_signed && matches!(text_reader.peek_byte(), b'x' | b'X') {
            let next_byte = text_reader
                .text_bytes
                .get(text_reader.text_offset + 1)
                .copied()
                .unwrap_or(0);
            if left_width > 1 && next_byte.is_ascii_hexdigit() {
                text_reader.text_offset += 1;
                left_width -= 1;
                base_number = 16;
            } else {
                left_width = 0;
            }
        } else if base_number == 0 {
            base_number = 8;
        }
    } else if base_number == 0 {
        base_number = 10;
    }
    while left_width > 0
        && let Some(digit_number) = (text_reader.peek_byte() as char).to_digit(base_number as u32)
    {
        let grown_number = read_number
            .checked_mul(base_number)
            .and_then(|grown_number| grown_number.checked_add(digit_number.into()));
        is_too_large |= grown_number.is_none();
        read_number = grown_number.unwrap_or(u64::MAX);
        has_digit = true;
        text_reader.text_offset += 1;
        left_width -= 1;
    }
    if !has_digit {
        return None;
    }
    if format_letter == b'u' {
        let given_number = if is_negative && !is_too_large {
            read_number.wrapping_neg()
        } else {
            read_number
        };
        return Some(match i64::try_from(given_number) {
            Ok(whole_number) => ScannedValue::WholeNumber(whole_number),
            Err(_) => ScannedValue::LargeNumber(given_number),
        });
    }
    Some(ScannedValue::WholeNumber(if is_negative {
        0i64.checked_sub_unsigned(read_number).unwrap_or(i64::MIN)
    } else {
        i64::try_from(read_number).unwrap_or(i64::MAX)
    }))
}

/// A float; `None` without a digit before its exponent.
fn scan_float(text_reader: &mut ByteReader<'_>, field_width: usize) -> Option<f64> {
    let start_offset = text_reader.text_offset;
    let end_offset = start_offset + limit_width(field_width);
    let mut accept_byte = |is_taken: fn(u8) -> bool| {
        let is_accepted = text_reader.text_offset < end_offset && is_taken(text_reader.peek_byte());
        text_reader.text_offset += usize::from(is_accepted);
        is_accepted
    };
    let is_digit = |text_byte: u8| text_byte.is_ascii_digit();
    let is_sign = |text_byte: u8| matches!(text_byte, b'+' | b'-');
    accept_byte(is_sign);
    let mut has_digit = false;
    while accept_byte(is_digit) {
        has_digit = true;
    }
    if accept_byte(|text_byte| text_byte == b'.') {
        while accept_byte(is_digit) {
            has_digit = true;
        }
    }
    if !has_digit {
        return None;
    }
    if accept_byte(|text_byte| matches!(text_byte, b'e' | b'E')) {
        let is_signed = accept_byte(is_sign);
        let mut has_exponent = false;
        while accept_byte(is_digit) {
            has_exponent = true;
        }
        if !has_exponent {
            // The `e` belongs to what follows.
            text_reader.text_offset -= 1 + usize::from(is_signed);
        }
    }
    let number_bytes = &text_reader.text_bytes[start_offset..text_reader.text_offset];
    core::str::from_utf8(number_bytes).ok()?.parse().ok()
}
