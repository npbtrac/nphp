//! What a script asks of an array that a function on arrays would make, and
//! that nothing else reads (epic 21, story 1): `array_keys($items)[3]`,
//! `count(range(1, 50))`. It is worked out from what the function was
//! given, and the array is not made. `looked_results.rs` finds, when a
//! script is compiled, the results that are only looked into, and writes
//! these calls: first one that says whether the array can be left out, and
//! gives a number that stands for it, then one for each look. A call gives
//! `null` when it can't tell: the function is then called, with its warnings
//! and its errors, and the look is an ordinary one.
//!
//! Nothing a result was made from changes before the last look into it:
//! the compiler checks that.

use crate::array_blocks::{ArrayView, RowKey, find_last_row, find_row_places, read_plain_key};
use crate::array_items::{ItemValue, TextStart};
use crate::item_scans::{add_numbers, count_number};
use crate::key_texts::{MOST_PACKED_KEY, join_key_word};
use crate::quick_arrays::{create_quick_key, find_quick_match};
use crate::value_rules::*;

/// The most elements of a range that is left out.
const MOST_PLANNED_COUNT: u64 = u16::MAX as u64;
/// The largest step of one.
const MOST_PLANNED_STEP: i64 = (1 << 14) - 1;

/// A range that is left out, in one whole number: how many elements it
/// has, its step, whether they are letters, and the first.
#[derive(Clone, Copy)]
struct PlannedRange {
    element_count: u16,
    signed_step: i16,
    is_letters: bool,
    start_number: i32,
}

impl PlannedRange {
    fn pack_number(self) -> i64 {
        let step_bits = (self.signed_step << 1) as u16 | u16::from(self.is_letters);
        i64::from(self.start_number) << 32
            | i64::from(step_bits) << 16
            | i64::from(self.element_count)
    }

    fn read_number(packed_number: i64) -> PlannedRange {
        let step_bits = (packed_number >> 16) as i16;
        PlannedRange {
            element_count: packed_number as u16,
            signed_step: step_bits >> 1,
            is_letters: step_bits & 1 != 0,
            start_number: (packed_number >> 32) as i32,
        }
    }

    /// The place `key_item` names, when there is one.
    fn find_place(self, key_item: &ItemValue) -> Option<i64> {
        key_item
            .view_integer()
            .filter(|&key_number| (0..i64::from(self.element_count)).contains(&key_number))
    }

    /// The number at a place the range has.
    fn find_number(self, place_number: i64) -> i64 {
        i64::from(self.start_number) + i64::from(self.signed_step) * place_number
    }
}

/// A call of the look `function_number`, which its caller knows when it is
/// built, with its values, `argument_count` of them.
#[inline(always)]
pub fn call_array_look<'value>(
    function_number: i64,
    argument_count: u32,
    read_item: impl Fn(u32) -> &'value ItemValue,
) -> ItemValue {
    let given_item = match function_number {
        PLAN_KEYS_LOOK => read_item(0).view_array().and_then(plan_keys),
        PLAN_VALUES_LOOK => read_item(0)
            .view_array()
            .filter(|array_view| !array_view.has_references())
            .and_then(plan_keys),
        PLAN_COUNTS_LOOK => plan_counts(read_item(0)),
        PLAN_MATCHES_LOOK => plan_matches(
            read_item(0),
            read_item(1),
            (argument_count == 3).then(|| read_item(2)),
        ),
        PLAN_COLUMN_LOOK => plan_column(read_item(0), read_item(1)),
        PLAN_ROWS_LOOK => plan_rows(read_item(0), read_item(1), read_item(2)),
        PLAN_RANGE_LOOK => plan_range(
            read_item(0),
            read_item(1),
            (argument_count == 3).then(|| read_item(2)),
        ),
        PLAN_FLOATS_LOOK => plan_float_numbers(read_item(0), read_item(1), read_item(2))
            .map(ItemValue::create_integer),
        COUNT_RESULT_LOOK => count_result(read_item(0), u32::MAX),
        COUNT_RANGE_LOOK => count_result(read_item(0), u32::from(u16::MAX)),
        SUM_COUNTS_LOOK => sum_counts(read_item(0)),
        KEEP_ARRAY_LOOK => read_item(0)
            .view_array()
            .map(|array_view| ItemValue::create_array(array_view.share_array())),
        JOINED_KEY_LOOK => {
            has_joined_key(read_item(0), read_item(1), read_item(2)).map(ItemValue::create_boolean)
        }
        READ_KEYS_LOOK | READ_VALUES_LOOK | READ_COUNTS_LOOK | READ_COLUMN_LOOK
        | READ_ROWS_LOOK => {
            let (result_item, source_item, key_item) = (read_item(0), read_item(1), read_item(2));
            match result_item.view_integer() {
                Some(planned_number) => source_item.view_array().and_then(|array_view| {
                    if function_number == READ_COUNTS_LOOK {
                        return read_count(array_view, key_item);
                    }
                    if function_number == READ_ROWS_LOOK {
                        return read_row(array_view, planned_number, key_item);
                    }
                    let place_index = usize::try_from(key_item.view_integer()?).ok()?;
                    if function_number == READ_KEYS_LOOK {
                        return (place_index < array_view.count_places())
                            .then(|| create_quick_key(array_view, place_index))?;
                    }
                    let place_item = array_view.find_place_value(place_index)?;
                    if function_number == READ_COLUMN_LOOK {
                        let column_place = (planned_number >> 32) as usize;
                        return place_item
                            .view_array()?
                            .find_place_value(column_place)
                            .cloned();
                    }
                    Some(place_item.clone())
                }),
                None => read_made(result_item, key_item),
            }
        }
        READ_RANGE_LOOK | READ_FLOATS_LOOK => {
            let result_item = read_item(0);
            let key_item = read_item(argument_count - 1);
            match result_item.view_integer() {
                Some(planned_number) => {
                    let planned_range = PlannedRange::read_number(planned_number);
                    planned_range.find_place(key_item).and_then(|place_number| {
                        if function_number == READ_FLOATS_LOOK {
                            read_float(planned_range, read_item(1), place_number)
                                .map(ItemValue::create_number)
                        } else {
                            read_range(planned_range, place_number)
                        }
                    })
                }
                None => read_made(result_item, key_item),
            }
        }
        _ => None,
    };
    given_item.unwrap_or(ItemValue::NULL_VALUE)
}

/// [`call_array_look`] of the looks at ranges, when all it is given and
/// all it gives is numbers: in a few instructions, with nothing to let go
/// of. `None` for anything else.
#[cfg(not(nphp_runtime))]
#[inline(always)]
pub fn look_at_numbers<'value>(
    function_number: i64,
    argument_count: u32,
    read_item: impl Fn(u32) -> &'value ItemValue,
) -> Option<NumberValue> {
    let first_number = read_item(0).view_integer()?;
    let planned_range = PlannedRange::read_number(first_number);
    let whole_number = match function_number {
        PLAN_RANGE_LOOK => {
            let number_step = if argument_count == 3 {
                read_item(2).view_integer()?
            } else {
                1
            };
            plan_numbers(
                [first_number, read_item(1).view_integer()?],
                number_step,
                false,
            )?
        }
        PLAN_FLOATS_LOOK => plan_float_numbers(read_item(0), read_item(1), read_item(2))?,
        COUNT_RANGE_LOOK => i64::from(planned_range.element_count),
        READ_RANGE_LOOK if !planned_range.is_letters => {
            planned_range.find_number(planned_range.find_place(read_item(1))?)
        }
        READ_FLOATS_LOOK => {
            return read_float(
                planned_range,
                read_item(1),
                planned_range.find_place(read_item(2))?,
            );
        }
        _ => return None,
    };
    Some(NumberValue::IntegerNumber(whole_number))
}

/// Whether [`look_at_numbers`] knows a look.
#[cfg(not(nphp_runtime))]
pub const fn is_number_look(function_number: i64) -> bool {
    matches!(
        function_number,
        PLAN_RANGE_LOOK | PLAN_FLOATS_LOOK | COUNT_RANGE_LOOK | READ_RANGE_LOOK | READ_FLOATS_LOOK
    )
}

/// An element of a result that is the array: its call could not be left
/// out.
#[inline(never)]
fn read_made(result_item: &ItemValue, key_item: &ItemValue) -> Option<ItemValue> {
    result_item
        .view_array()?
        .find_item(read_plain_key(key_item)?)
        .cloned()
}

#[inline(always)]
fn plan_keys(array_view: ArrayView<'_>) -> Option<ItemValue> {
    let element_count = array_view.count_elements();
    (element_count == 0 || array_view.is_filled_whole())
        .then(|| ItemValue::create_integer(element_count as i64))
}

/// `array_count_values` of whole numbers alone, or of short strings alone
/// that start with a letter: how many values there are.
#[inline(always)]
fn plan_counts(source_item: &ItemValue) -> Option<ItemValue> {
    let place_items = source_item.view_array()?.read_place_items();
    let is_plain = match place_items.first() {
        Some(first_item) if first_item.view_integer().is_some() => {
            add_numbers(place_items).0 == place_items.len()
        }
        _ => place_items
            .iter()
            .all(|place_item| place_item.read_settled_word().is_some()),
    };
    is_plain.then(|| ItemValue::create_integer(place_items.len() as i64))
}

/// How many of the values are `key_item`; `None` for none.
#[inline(always)]
fn read_count(array_view: ArrayView<'_>, key_item: &ItemValue) -> Option<ItemValue> {
    let place_items = array_view.read_place_items();
    let value_count = if let Some(wanted_number) = key_item.view_integer() {
        place_items
            .iter()
            .filter(|place_item| place_item.view_integer() == Some(wanted_number))
            .count()
    } else {
        let wanted_word = key_item.read_letter_word()?;
        place_items
            .iter()
            .filter(|place_item| place_item.read_settled_word() == Some(wanted_word))
            .count()
    };
    (value_count != 0).then(|| ItemValue::create_integer(value_count as i64))
}

/// How many keys `array_keys($array, $value)` has.
#[inline(always)]
fn plan_matches(
    source_item: &ItemValue,
    needle_item: &ItemValue,
    strict_item: Option<&ItemValue>,
) -> Option<ItemValue> {
    let array_view = source_item.view_array()?;
    let is_exact = match strict_item.map(ItemValue::view_value) {
        None => false,
        Some(ValueView::BooleanValue(is_exact)) => is_exact,
        Some(_) => return None,
    };
    let (mut match_count, mut next_place) = match needle_item.view_integer() {
        Some(needle_number) if !array_view.has_references() => {
            count_number(array_view.read_place_items(), needle_number)
        }
        _ => (0, 0),
    };
    while let Some(found_place) = find_quick_match(array_view, needle_item, is_exact, next_place) {
        match_count += 1;
        next_place = found_place + 1;
    }
    Some(ItemValue::create_integer(match_count as i64))
}

/// `array_column($array, $column_key)` of rows that all have the column at
/// one place: that place, and how many there are.
#[inline(always)]
fn plan_column(source_item: &ItemValue, column_item: &ItemValue) -> Option<ItemValue> {
    let array_view = source_item.view_array()?;
    if array_view.has_references() {
        return None;
    }
    let place_items = array_view.read_place_items();
    let [column_place] = find_row_places(place_items, [RowKey::create_key(column_item)?])?;
    let place_bits = i64::from(i32::try_from(column_place).ok()?) << 32;
    Some(ItemValue::create_integer(
        place_bits | place_items.len() as i64,
    ))
}

/// The place of the column in [`plan_rows`]'s number when the whole row is
/// asked for.
const WHOLE_ROW_PLACE: usize = u16::MAX as usize;

/// `array_column($array, $column_key, $index_key)` of rows that all have
/// both at the same places, and only whole numbers, or only strings, as the
/// index, which give no warning: the index's place, and the column's in
/// the lowest 16 bits. Nothing in the rows is a reference, so nothing else
/// can change them.
#[inline(always)]
fn plan_rows(
    source_item: &ItemValue,
    column_item: &ItemValue,
    index_item: &ItemValue,
) -> Option<ItemValue> {
    let array_view = source_item.view_array()?;
    if array_view.has_references() {
        return None;
    }
    let place_items = array_view.read_place_items();
    let index_key = RowKey::create_key(index_item)?;
    let (index_place, column_place) = match column_item.view_value() {
        ValueView::NullValue => {
            let [index_place] = find_row_places(place_items, [index_key])?;
            (index_place, WHOLE_ROW_PLACE)
        }
        _ => {
            let row_keys = [index_key, RowKey::create_key(column_item)?];
            let [index_place, column_place] = find_row_places(place_items, row_keys)?;
            (index_place, column_place)
        }
    };
    // The first row's index: those of the others are of the same type.
    let first_index = place_items
        .first()?
        .view_array()?
        .find_place_value(index_place)?;
    let is_plain = first_index.view_integer().is_some() || first_index.view_text().is_some();
    if !is_plain || index_place.max(column_place) > WHOLE_ROW_PLACE {
        return None;
    }
    Some(ItemValue::create_integer(
        (index_place << 16 | column_place) as i64,
    ))
}

/// The column of the last row whose index is `key_item`, in the rows
/// [`plan_rows`] looked at.
#[inline(always)]
fn read_row(
    array_view: ArrayView<'_>,
    planned_number: i64,
    key_item: &ItemValue,
) -> Option<ItemValue> {
    let index_place = (planned_number >> 16) as usize;
    let column_place = planned_number as usize & WHOLE_ROW_PLACE;
    let place_items = array_view.read_place_items();
    // The indexes of all rows are of the first one's type.
    let first_index = place_items
        .first()?
        .view_array()?
        .find_place_value(index_place)?;
    if first_index.read_type() != key_item.read_type() {
        return None;
    }
    // Safety: the array was held since [`plan_rows`] gave the place.
    let found_row = unsafe {
        if let Some(wanted_number) = key_item.view_integer() {
            find_last_row(place_items, index_place, |row_index| {
                row_index.view_integer().unwrap_unchecked() == wanted_number
            })?
        } else {
            // One that begins with a digit may be a whole number as a key.
            let wanted_text = key_item
                .view_text()
                .filter(|wanted_text| wanted_text.first().is_some_and(|&byte| byte > b'9'))?;
            let text_start = TextStart::read_start(key_item)?;
            find_last_row(place_items, index_place, |row_index| {
                let index_text = row_index.view_text().unwrap_unchecked();
                text_start.may_stop(row_index) && index_text == wanted_text
            })?
        }
    };
    if column_place == WHOLE_ROW_PLACE {
        return Some(found_row.clone());
    }
    found_row
        .view_array()?
        .find_place_value(column_place)
        .cloned()
}

#[inline(always)]
fn plan_range(
    start_item: &ItemValue,
    end_item: &ItemValue,
    step_item: Option<&ItemValue>,
) -> Option<ItemValue> {
    let number_step = match step_item {
        Some(step_item) => step_item.view_integer()?,
        None => 1,
    };
    let read_letter = |text_item: &ItemValue| match text_item.view_text() {
        Some(&[letter_byte @ b'A'..=b'z']) => Some(i64::from(letter_byte)),
        _ => None,
    };
    let (start_number, last_number, is_letters) =
        match (start_item.view_integer(), end_item.view_integer()) {
            (Some(start_number), Some(last_number)) => (start_number, last_number, false),
            _ if number_step == 1 => (read_letter(start_item)?, read_letter(end_item)?, true),
            _ => return None,
        };
    plan_numbers([start_number, last_number], number_step, is_letters)
        .map(ItemValue::create_integer)
}

/// The [`PlannedRange`] between two numbers, in one.
#[inline(always)]
fn plan_numbers(
    [start_number, last_number]: [i64; 2],
    number_step: i64,
    is_letters: bool,
) -> Option<i64> {
    let number_distance = start_number.abs_diff(last_number);
    if !(1..=MOST_PLANNED_STEP).contains(&number_step) {
        return None;
    }
    let step_count = number_distance / number_step as u64;
    if step_count >= MOST_PLANNED_COUNT || (step_count == 0 && number_distance != 0) {
        return None;
    }
    let signed_step = if start_number <= last_number {
        number_step
    } else {
        -number_step
    };
    let planned_range = PlannedRange {
        element_count: step_count as u16 + 1,
        signed_step: signed_step as i16,
        is_letters,
        start_number: i32::try_from(start_number).ok()?,
    };
    Some(planned_range.pack_number())
}

/// The element at a place the range has.
#[inline(always)]
fn read_range(planned_range: PlannedRange, place_number: i64) -> Option<ItemValue> {
    let range_number = planned_range.find_number(place_number);
    if planned_range.is_letters {
        return ItemValue::create_character(range_number as u8);
    }
    Some(ItemValue::create_integer(range_number))
}

/// `range` of whole numbers with a step that is a float with something
/// after its point, as `create_float_range` makes it.
#[inline(always)]
fn plan_float_numbers(
    start_item: &ItemValue,
    end_item: &ItemValue,
    step_item: &ItemValue,
) -> Option<i64> {
    let (start_number, last_number) = (start_item.view_integer()?, end_item.view_integer()?);
    let ValueView::FloatNumber(float_step) = step_item.view_value() else {
        return None;
    };
    // Every number below is then one a float has.
    let start_number = i32::try_from(start_number).ok()?;
    let last_number = i32::try_from(last_number).ok()?;
    let float_distance = f64::from(start_number.abs_diff(last_number));
    if !(float_step > 0.0 && float_step <= float_distance) || float_step == float_step as i64 as f64
    {
        return None;
    }
    let step_count = float_distance / float_step;
    // Where halves are rounded up, a last number past the end is left out:
    // the ordinary way does that.
    if step_count >= MOST_PLANNED_COUNT as f64
        || (step_count as u32 as f64) * float_step > float_distance
        || step_count - f64::from(step_count as u32) >= 0.5
    {
        return None;
    }
    let planned_range = PlannedRange {
        element_count: step_count as u16 + 1,
        signed_step: if start_number <= last_number { 1 } else { -1 },
        is_letters: false,
        start_number,
    };
    Some(planned_range.pack_number())
}

#[inline(always)]
fn read_float(
    planned_range: PlannedRange,
    step_item: &ItemValue,
    place_number: i64,
) -> Option<NumberValue> {
    let ValueView::FloatNumber(float_step) = step_item.view_value() else {
        return None;
    };
    let step_distance = place_number as f64 * float_step;
    let start_float = f64::from(planned_range.start_number);
    Some(NumberValue::FloatNumber(if planned_range.signed_step < 0 {
        start_float - step_distance
    } else {
        start_float + step_distance
    }))
}

/// How many elements a result has: in the lowest bits of a number that
/// stands for it.
#[inline(always)]
fn count_result(result_item: &ItemValue, count_mask: u32) -> Option<ItemValue> {
    let element_count = match result_item.view_integer() {
        Some(planned_number) => i64::from(planned_number as u32 & count_mask),
        None => result_item.view_array()?.count_elements() as i64,
    };
    Some(ItemValue::create_integer(element_count))
}

/// The total of what `array_count_values` gives: how many values it was
/// given.
#[inline(always)]
fn sum_counts(result_item: &ItemValue) -> Option<ItemValue> {
    let value_total = match result_item.view_integer() {
        Some(planned_number) => planned_number,
        None => {
            // Fewer than an array has places.
            let place_items = result_item.view_array()?.read_place_items();
            place_items.iter().filter_map(ItemValue::view_integer).sum()
        }
    };
    Some(ItemValue::create_integer(value_total))
}

/// The longest string written in the script that a number is joined to for
/// [`JOINED_KEY_LOOK`].
#[cfg(not(nphp_runtime))]
pub const MOST_JOINED_LOOK: usize = 24;

/// Whether the array has the key that is the text joined with the number.
/// The text begins with a letter or any other byte past the digits, so the
/// key is never a whole number.
#[inline(always)]
pub fn has_joined_key(
    text_item: &ItemValue,
    number_item: &ItemValue,
    array_item: &ItemValue,
) -> Option<bool> {
    let array_view = array_item.view_array()?;
    let right_number = number_item.view_integer()?;
    let text_word = text_item.read_letter_word().unwrap_or(0);
    let text_length = (text_word as u8 >> 1) as usize;
    // Four digits at once, and no jump on how many there are, which the
    // processor could not guess.
    if (0..10_000).contains(&right_number) && (1..=MOST_PACKED_KEY - 4).contains(&text_length) {
        let digit_pairs = (right_number as u64 / 100) | ((right_number as u64 % 100) << 16);
        let high_digits = (digit_pairs * 103) >> 10 & 0x000F_000F;
        let four_digits = (high_digits | (digit_pairs - high_digits * 10) << 8) | 0x3030_3030;
        let left_out = usize::from(right_number < 10)
            + usize::from(right_number < 100)
            + usize::from(right_number < 1000);
        let digit_word = four_digits >> (8 * left_out);
        let key_word = join_key_word(
            text_word >> 8 | digit_word << (8 * text_length),
            text_length + 4 - left_out,
        );
        return Some(array_view.has_word_key(key_word));
    }
    has_long_key(text_item, right_number, array_view)
}

/// [`has_joined_key`] by the key's bytes.
#[inline(never)]
fn has_long_key(
    text_item: &ItemValue,
    right_number: i64,
    array_view: ArrayView<'_>,
) -> Option<bool> {
    // The text has 24 bytes at most, a number 20.
    let mut key_bytes = [0; 44];
    let mut key_start = key_bytes.len();
    let mut left_number = right_number.unsigned_abs();
    loop {
        key_start -= 1;
        key_bytes[key_start] = b'0' + (left_number % 10) as u8;
        left_number /= 10;
        if left_number == 0 {
            break;
        }
    }
    if right_number < 0 {
        key_start -= 1;
        key_bytes[key_start] = b'-';
    }
    let text_bytes = text_item.view_text()?;
    let text_start = key_start.checked_sub(text_bytes.len())?;
    key_bytes[text_start..key_start].copy_from_slice(text_bytes);
    let found_item = array_view.find_text_quickly(&key_bytes[text_start..]);
    Some(found_item.is_some())
}
