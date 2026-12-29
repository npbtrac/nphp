//! The calls most scripts make of `sprintf`, `number_format`, `sscanf`,
//! `print_r` and `var_export` (epic 20, story 2), written once for both
//! modes: with values of the right types, a short string and nothing to
//! warn about. Everything else, and every error, is left to
//! `text_functions.rs`: [`call_quick_text`] gives nothing then, and has
//! done nothing.

use crate::array_blocks::ArrayValue;
use crate::array_items::{ItemValue, KeyBlock};
use crate::number_functions::round_places;
use crate::own_arguments::OwnCall;
use crate::text_formats::{TEN_WHOLE_POWERS, scale_exactly};
use crate::text_maker::copy_short_bytes;
use crate::text_scans::{ByteReader, has_byte, is_space, read_byte_set};
use crate::value_rules::*;
use core::mem::MaybeUninit;

/// How many bytes a string made here has at most.
const ROOM_SIZE: usize = 512;
/// How many bytes are written at once, some of them past the end.
const WRITTEN_STEP: usize = 16;
/// How many values [`scan_quickly`] reads at most.
/// (with their count, no more than a new list has room for).
const MOST_SCANNED: usize = 7;
/// No number of so many digits is too large.
const SAFE_DIGITS: usize = 18;
/// From here on a float's digits after the point are not all exact.
const EXACT_LIMIT: f64 = 4_503_599_627_370_496.0;

/// What the call gives; `None` when it needs what only
/// [`crate::text_functions::call_text_function`] does. `make_text` makes
/// the string a function gives.
#[inline(always)]
pub(crate) fn call_quick_text<'value>(
    text_call: OwnCall,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    make_text: impl FnOnce(&[u8]) -> Option<ItemValue>,
) -> Option<ItemValue> {
    if is_part_function(text_call.function_number) {
        // A compiled program tried its own entry of the function already
        // (`runtime/texts_runtime.rs`).
        #[cfg(nphp_runtime)]
        return None;
        #[cfg(not(nphp_runtime))]
        return crate::text_parts::run_part_quickly(
            (text_call.function_number, text_call.argument_count),
            read_argument,
            make_text,
        );
    }
    match (text_call.function_number, text_call.argument_count) {
        (FORMAT_TEXT_FUNCTION, 1..) => {
            format_quickly(text_call.argument_count, read_argument, make_text)
        }
        (FORMAT_NUMBER_FUNCTION, 1..=4) => {
            format_number_quickly(text_call.argument_count, read_argument, make_text)
        }
        (SCAN_TEXT_FUNCTION, 2) => scan_quickly(read_argument(0), read_argument(1), None),
        (SCAN_VARIABLES_FUNCTION, 3) => match read_argument(2) {
            ValueView::IntegerNumber(variable_count) => {
                scan_quickly(read_argument(0), read_argument(1), Some(variable_count))
            }
            _ => None,
        },
        (PRINT_VALUE_FUNCTION | EXPORT_VALUE_FUNCTION, 2) => match read_argument(1) {
            ValueView::BooleanValue(true) => print_quickly(
                read_argument(0),
                text_call.function_number == EXPORT_VALUE_FUNCTION,
                make_text,
            ),
            _ => None,
        },
        _ => None,
    }
}

/// A string made on the stack.
struct QuickText {
    room_bytes: [MaybeUninit<u8>; ROOM_SIZE],
    used_count: usize,
}

/// How wide a field is, and what fills it.
struct FieldShape {
    field_width: usize,
    has_zeros: bool,
    is_left: bool,
}

impl QuickText {
    #[inline(always)]
    fn create_text() -> QuickText {
        QuickText {
            room_bytes: [MaybeUninit::uninit(); ROOM_SIZE],
            used_count: 0,
        }
    }

    /// Where the next `byte_count` bytes go, with [`WRITTEN_STEP`] more
    /// after them that may be written; `None` without the room.
    #[inline(always)]
    fn take_room(&mut self, byte_count: usize) -> Option<*mut u8> {
        if byte_count > ROOM_SIZE - WRITTEN_STEP - self.used_count {
            return None;
        }
        // Safety: inside the room.
        let start_place = unsafe {
            self.room_bytes
                .as_mut_ptr()
                .cast::<u8>()
                .add(self.used_count)
        };
        self.used_count += byte_count;
        Some(start_place)
    }

    #[inline(always)]
    fn push_byte(&mut self, pushed_byte: u8) -> Option<()> {
        let start_place = self.take_room(1)?;
        // Safety: there is room for it.
        unsafe { start_place.write(pushed_byte) };
        Some(())
    }

    #[inline(always)]
    fn push_bytes(&mut self, pushed_bytes: &[u8]) -> Option<()> {
        let start_place = self.take_room(pushed_bytes.len())?;
        // Safety: there is room for them.
        unsafe { copy_short_bytes(start_place, pushed_bytes) };
        Some(())
    }

    /// A number with a point before its last `decimal_count` digits, and
    /// zeros before it when it has too few.
    #[inline(always)]
    fn push_number(&mut self, whole_number: u64, decimal_count: usize) -> Option<()> {
        let digit_count = count_digits(whole_number).max(decimal_count + 1);
        let start_place = self.take_room(digit_count + usize::from(decimal_count > 0))?;
        // Safety: there is room for them.
        unsafe { write_number(start_place, whole_number, (digit_count, decimal_count)) };
        Some(())
    }

    /// A field of what `write_body` writes, `body_length` bytes, after a
    /// `-` when it `is_negative`.
    #[inline(always)]
    fn push_field(
        &mut self,
        field_shape: &FieldShape,
        (is_negative, body_length): (bool, usize),
        write_body: impl FnOnce(*mut u8),
    ) -> Option<()> {
        let written_length = body_length + usize::from(is_negative);
        let padding_count = field_shape.field_width.saturating_sub(written_length);
        let mut write_place = self.take_room(written_length + padding_count)?;
        // Safety: there is room for all of them, and for one step more.
        unsafe {
            if padding_count > 0 && !field_shape.is_left {
                if is_negative && field_shape.has_zeros {
                    write_place.write(b'-');
                    write_place = write_place.add(1);
                }
                write_repeated(
                    write_place,
                    if field_shape.has_zeros { b'0' } else { b' ' },
                    padding_count,
                );
                write_place = write_place.add(padding_count);
            }
            if is_negative && (padding_count == 0 || field_shape.is_left || !field_shape.has_zeros)
            {
                write_place.write(b'-');
                write_place = write_place.add(1);
            }
            write_body(write_place);
            if padding_count > 0 && field_shape.is_left {
                write_repeated(write_place.add(body_length), b' ', padding_count);
            }
        }
        Some(())
    }

    #[inline(always)]
    fn find_bytes(&self) -> &[u8] {
        // Safety: the bytes before `used_count` were written.
        unsafe {
            core::slice::from_raw_parts(self.room_bytes.as_ptr().cast::<u8>(), self.used_count)
        }
    }
}

/// How many digits a number has: 1 for 0. As many as its bits tell, or one
/// more.
#[inline(always)]
fn count_digits(whole_number: u64) -> usize {
    let bit_count = 64 - (whole_number | 1).leading_zeros() as usize;
    let least_count = (bit_count * 1233) >> 12;
    least_count + usize::from(whole_number >= DIGIT_LIMITS[least_count % DIGIT_LIMITS.len()])
}

/// The least number with one digit more than its index; every number has
/// one digit.
const DIGIT_LIMITS: [u64; 32] = {
    let mut limit_items = [u64::MAX; 32];
    let mut ten_power = 1;
    let mut digit_index = 1;
    limit_items[0] = 0;
    while digit_index < 20 {
        ten_power *= 10;
        limit_items[digit_index] = ten_power;
        digit_index += 1;
    }
    limit_items
};

/// "00" to "99".
const DIGIT_PAIRS: [[u8; 2]; 100] = {
    let mut pair_items = [[0; 2]; 100];
    let mut pair_index = 0;
    while pair_index < pair_items.len() {
        pair_items[pair_index] = [
            b'0' + (pair_index / 10) as u8,
            b'0' + (pair_index % 10) as u8,
        ];
        pair_index += 1;
    }
    pair_items
};

/// The last `digit_count` digits of a number, with zeros before them.
///
/// # Safety
/// There is room for as many bytes.
#[inline(always)]
unsafe fn write_digits(start_place: *mut u8, mut left_number: u64, digit_count: usize) {
    let mut left_count = digit_count;
    // Safety: each write is before the one after it, down to the first.
    unsafe {
        while left_count > 1 {
            left_count -= 2;
            let pair_index = (left_number % 100) as usize;
            left_number /= 100;
            start_place
                .add(left_count)
                .cast::<[u8; 2]>()
                .write(DIGIT_PAIRS[pair_index]);
        }
        if left_count > 0 {
            start_place.write(b'0' + (left_number % 10) as u8);
        }
    }
}

/// `digit_count` digits of a number, with a point before the last
/// `decimal_count` when there are any.
///
/// # Safety
/// There is room for them all, and there are more digits than decimals.
#[inline(always)]
unsafe fn write_number(
    start_place: *mut u8,
    whole_number: u64,
    (digit_count, decimal_count): (usize, usize),
) {
    let Some(&ten_power) = TEN_WHOLE_POWERS.get(decimal_count) else {
        return;
    };
    let whole_count = digit_count - decimal_count;
    // Safety: the caller's promise.
    unsafe {
        if decimal_count == 0 {
            return write_digits(start_place, whole_number, digit_count);
        }
        write_digits(start_place, whole_number / ten_power, whole_count);
        start_place.add(whole_count).write(b'.');
        write_digits(
            start_place.add(whole_count + 1),
            whole_number % ten_power,
            decimal_count,
        );
    }
}

/// A byte `byte_count` times.
///
/// # Safety
/// There is room for as many bytes and [`WRITTEN_STEP`] more.
#[inline(always)]
unsafe fn write_repeated(start_place: *mut u8, repeated_byte: u8, byte_count: usize) {
    let mut written_count = 0;
    while written_count < byte_count {
        // Safety: the caller's promise.
        unsafe {
            start_place
                .add(written_count)
                .cast::<[u8; WRITTEN_STEP]>()
                .write([repeated_byte; WRITTEN_STEP]);
        }
        written_count += WRITTEN_STEP;
    }
}

/// `sprintf` with `%s`, `%d`, `%x`, `%f`, a width, zeros before a number,
/// `-` and digits after the point.
#[inline(always)]
fn format_quickly<'value>(
    argument_count: u32,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    make_text: impl FnOnce(&[u8]) -> Option<ItemValue>,
) -> Option<ItemValue> {
    let ValueView::TextBytes(format_bytes) = read_argument(0) else {
        return None;
    };
    let mut quick_text = QuickText::create_text();
    let mut next_index = 1;
    let mut left_bytes = format_bytes.iter();
    while let Some(&format_byte) = left_bytes.next() {
        if format_byte != b'%' {
            quick_text.push_byte(format_byte)?;
            continue;
        }
        let mut next_byte = *left_bytes.next()?;
        if next_byte == b'%' {
            quick_text.push_byte(b'%')?;
            continue;
        }
        let mut field_shape = FieldShape {
            field_width: 0,
            has_zeros: false,
            is_left: false,
        };
        let mut precision = None;
        if next_byte < b'A' {
            field_shape.is_left = next_byte == b'-';
            field_shape.has_zeros = next_byte == b'0';
            if field_shape.is_left || field_shape.has_zeros {
                next_byte = *left_bytes.next()?;
            }
            // Of `-0`, the zero is no part of the width.
            if field_shape.is_left && next_byte == b'0' {
                return None;
            }
            while next_byte.is_ascii_digit() {
                field_shape.field_width =
                    field_shape.field_width * 10 + usize::from(next_byte - b'0');
                if field_shape.field_width >= ROOM_SIZE {
                    return None;
                }
                next_byte = *left_bytes.next()?;
            }
            if next_byte == b'.' {
                let digit_number = left_bytes.next()?.wrapping_sub(b'0');
                if digit_number > 9 {
                    return None;
                }
                precision = Some(usize::from(digit_number));
                next_byte = *left_bytes.next()?;
            }
        }
        if next_index >= argument_count {
            return None;
        }
        let value_view = read_argument(next_index);
        next_index += 1;
        match (next_byte, value_view, precision) {
            (b's', ValueView::TextBytes(text_bytes), None) => {
                quick_text.push_field(&field_shape, (false, text_bytes.len()), |write_place| {
                    // Safety: there is room for them.
                    unsafe { copy_short_bytes(write_place, text_bytes) }
                })?;
            }
            // Zeros would go before the sign.
            (b's', ValueView::IntegerNumber(_), None) if field_shape.has_zeros => return None,
            (b'd' | b's', ValueView::IntegerNumber(integer_value), None) => {
                let size_number = integer_value.unsigned_abs();
                let digit_count = count_digits(size_number);
                quick_text.push_field(
                    &field_shape,
                    (integer_value < 0, digit_count),
                    // Safety: there is room for them.
                    |write_place| unsafe { write_digits(write_place, size_number, digit_count) },
                )?;
            }
            (b'x', ValueView::IntegerNumber(integer_value), None) => {
                let digit_count = ((67 - (integer_value | 1).leading_zeros()) / 4) as usize;
                quick_text.push_field(&field_shape, (false, digit_count), |write_place| {
                    for digit_index in 0..digit_count {
                        let digit_shift = 4 * (digit_count - 1 - digit_index);
                        let digit_number = (integer_value >> digit_shift) as usize & 0xF;
                        // Safety: there is room for them.
                        unsafe {
                            write_place
                                .add(digit_index)
                                .write(b"0123456789abcdef"[digit_number]);
                        }
                    }
                })?;
            }
            (b'f' | b'F', ValueView::FloatNumber(_) | ValueView::IntegerNumber(_), _) => {
                let float_value = match value_view {
                    ValueView::FloatNumber(float_value) => float_value,
                    ValueView::IntegerNumber(integer_value) => integer_value as f64,
                    _ => return None,
                };
                if !float_value.is_finite() {
                    return None;
                }
                let decimal_count = precision.unwrap_or(6);
                let scaled_number = scale_exactly(float_value.abs(), decimal_count)?;
                let digit_count = count_digits(scaled_number).max(decimal_count + 1);
                quick_text.push_field(
                    &field_shape,
                    (
                        float_value < 0.0,
                        digit_count + usize::from(decimal_count > 0),
                    ),
                    // Safety: there is room for them.
                    |write_place| unsafe {
                        write_number(write_place, scaled_number, (digit_count, decimal_count));
                    },
                )?;
            }
            _ => return None,
        }
    }
    make_text(quick_text.find_bytes())
}

/// `number_format` with up to 15 digits after the point.
#[inline(always)]
fn format_number_quickly<'value>(
    argument_count: u32,
    read_argument: impl Fn(u32) -> ValueView<'value>,
    make_text: impl FnOnce(&[u8]) -> Option<ItemValue>,
) -> Option<ItemValue> {
    let decimal_count = if argument_count > 1 {
        match read_argument(1) {
            ValueView::IntegerNumber(decimal_count @ 0..=15) => decimal_count as usize,
            _ => return None,
        }
    } else {
        0
    };
    let find_separator = |argument_index: u32, usual_bytes: &'static [u8]| {
        if argument_index >= argument_count {
            return Some(usual_bytes);
        }
        match read_argument(argument_index) {
            ValueView::TextBytes(text_bytes) => Some(text_bytes),
            _ => None,
        }
    };
    let point_bytes = find_separator(2, b".")?;
    let group_bytes = find_separator(3, b",")?;
    let (is_negative, whole_number, fraction_number) = match read_argument(0) {
        ValueView::IntegerNumber(integer_value) => {
            (integer_value < 0, integer_value.unsigned_abs(), 0)
        }
        ValueView::FloatNumber(float_value) => {
            let rounded_number = round_places(float_value.abs(), decimal_count as u32)?;
            // (NAN is not below it.)
            if !matches!(
                rounded_number.partial_cmp(&EXACT_LIMIT),
                Some(core::cmp::Ordering::Less)
            ) {
                return None;
            }
            // The float nearest to `rounded_number / ten_power`, which PHP
            // prints, has the same digits up to there.
            let ten_power = TEN_WHOLE_POWERS[decimal_count];
            let scaled_number = rounded_number as u64;
            (
                float_value < 0.0 && scaled_number != 0,
                scaled_number / ten_power,
                scaled_number % ten_power,
            )
        }
        _ => return None,
    };
    let mut quick_text = QuickText::create_text();
    if is_negative {
        quick_text.push_byte(b'-')?;
    }
    if group_bytes.is_empty() || whole_number < 1000 {
        quick_text.push_number(whole_number, 0)?;
    } else {
        let digit_count = count_digits(whole_number);
        let mut digit_bytes = [0u8; 24];
        // Safety: 20 digits at most.
        unsafe { write_digits(digit_bytes.as_mut_ptr(), whole_number, digit_count) };
        let first_count = (digit_count - 1) % 3 + 1;
        quick_text.push_bytes(&digit_bytes[..first_count])?;
        for digit_group in digit_bytes[first_count..digit_count].as_chunks::<3>().0 {
            quick_text.push_bytes(group_bytes)?;
            quick_text.push_bytes(digit_group)?;
        }
    }
    if decimal_count > 0 {
        quick_text.push_bytes(point_bytes)?;
        let start_place = quick_text.take_room(decimal_count)?;
        // Safety: there is room for them.
        unsafe { write_digits(start_place, fraction_number, decimal_count) };
    }
    make_text(quick_text.find_bytes())
}

/// `print_r` or `var_export` of a number or a string, given as a string.
#[inline(always)]
fn print_quickly(
    value_view: ValueView<'_>,
    is_export: bool,
    make_text: impl FnOnce(&[u8]) -> Option<ItemValue>,
) -> Option<ItemValue> {
    let mut quick_text = QuickText::create_text();
    match value_view {
        // PHP's code for the least number is another.
        ValueView::IntegerNumber(integer_value) if integer_value != i64::MIN => {
            if integer_value < 0 {
                quick_text.push_byte(b'-')?;
            }
            quick_text.push_number(integer_value.unsigned_abs(), 0)?;
        }
        ValueView::TextBytes(text_bytes) if !is_export => quick_text.push_bytes(text_bytes)?,
        ValueView::TextBytes(text_bytes) => {
            if text_bytes
                .iter()
                .any(|&text_byte| matches!(text_byte, b'\'' | b'\\' | 0))
            {
                return None;
            }
            quick_text.push_byte(b'\'')?;
            quick_text.push_bytes(text_bytes)?;
            quick_text.push_byte(b'\'')?;
        }
        _ => return None,
    }
    make_text(quick_text.find_bytes())
}

/// `sscanf` of a string that has all the format asks for, with `%d`, `%s`
/// and `%[...]`. The list starts with how many were read when the
/// call gives variables, `variable_count` of them.
#[inline(always)]
fn scan_quickly(
    text_view: ValueView<'_>,
    format_view: ValueView<'_>,
    variable_count: Option<i64>,
) -> Option<ItemValue> {
    let (ValueView::TextBytes(text_bytes), ValueView::TextBytes(format_bytes)) =
        (text_view, format_view)
    else {
        return None;
    };
    let mut format_reader = ByteReader::create_whole(format_bytes);
    let mut text_reader = ByteReader::create_whole(text_bytes);
    let mut found_items = [const { MaybeUninit::<ScannedPart<'_>>::uninit() }; MOST_SCANNED];
    let mut found_count = 0;
    while !format_reader.is_ended() {
        let format_byte = format_reader.read_byte();
        if is_space(format_byte) {
            text_reader.skip_spaces();
            continue;
        }
        if format_byte != b'%' {
            // A zero byte ends both for PHP; here it is as well no byte.
            if format_byte == 0 || text_reader.read_byte() != format_byte {
                return None;
            }
            continue;
        }
        let format_letter = format_reader.read_byte();
        let byte_set = match format_letter {
            b'd' | b's' => {
                text_reader.skip_spaces();
                None
            }
            b'[' => Some(read_byte_set(&mut format_reader)?),
            _ => return None,
        };
        let scanned_part = if format_letter == b'd' {
            ScannedPart::WholeNumber(read_whole(&mut text_reader)?)
        } else {
            let start_offset = text_reader.text_offset;
            loop {
                let text_byte = text_reader.peek_byte();
                let is_taken = match byte_set {
                    Some((set_bytes, is_excluding)) => {
                        has_byte(set_bytes, text_byte) != is_excluding
                    }
                    None => !is_space(text_byte),
                };
                if !is_taken || text_reader.is_ended() {
                    break;
                }
                if text_byte == 0 {
                    return None;
                }
                text_reader.text_offset += 1;
            }
            if text_reader.text_offset == start_offset {
                return None;
            }
            ScannedPart::TextBytes(&text_bytes[start_offset..text_reader.text_offset])
        };
        found_items.get_mut(found_count)?.write(scanned_part);
        found_count += 1;
    }
    let mut value_list = ArrayValue::create_list_room()?;
    if let Some(variable_count) = variable_count {
        if variable_count != found_count as i64 {
            return None;
        }
        value_list
            .append_item(ItemValue::create_integer(variable_count))
            .ok()?;
    }
    for found_item in &found_items[..found_count] {
        // Safety: as many were written.
        let value_item = match unsafe { found_item.assume_init() } {
            ScannedPart::WholeNumber(whole_number) => ItemValue::create_integer(whole_number),
            ScannedPart::TextBytes(found_bytes) => {
                ItemValue::create_text(KeyBlock::copy_bytes(found_bytes)?)
            }
        };
        value_list.append_item(value_item).ok()?;
    }
    Some(ItemValue::create_array(value_list))
}

/// What a field read.
#[derive(Clone, Copy)]
enum ScannedPart<'text> {
    WholeNumber(i64),
    TextBytes(&'text [u8]),
}

/// The number that is next, when it has up to [`SAFE_DIGITS`].
#[inline(always)]
fn read_whole(text_reader: &mut ByteReader<'_>) -> Option<i64> {
    let first_byte = text_reader.peek_byte();
    let is_negative = first_byte == b'-';
    if is_negative || first_byte == b'+' {
        text_reader.text_offset += 1;
    }
    let start_offset = text_reader.text_offset;
    let mut read_number = 0i64;
    loop {
        let digit_number = text_reader.peek_byte().wrapping_sub(b'0');
        if digit_number > 9 {
            break;
        }
        read_number = read_number
            .wrapping_mul(10)
            .wrapping_add(digit_number.into());
        text_reader.text_offset += 1;
    }
    let digit_count = text_reader.text_offset - start_offset;
    (1..=SAFE_DIGITS)
        .contains(&digit_count)
        .then_some(if is_negative {
            -read_number
        } else {
            read_number
        })
}
