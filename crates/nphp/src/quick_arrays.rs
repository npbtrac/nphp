//! The calls of PHP's functions on arrays (`array_functions.rs`) that need
//! no conversion, no warning and no message, as nearly every call: an
//! array where the function wants one, a whole number or a string where it
//! wants a key. Written once for both modes. A call that isn't such a one
//! gives `None`, with nothing done, and [`call_array_function`] does it: also
//! one that gives or reads elements of an array that may have references.
//!
//! [`call_array_function`]: crate::array_functions::call_array_function

use crate::array_blocks::{
    ArrayKey, ArrayValue, ArrayView, ItemRun, LikeRows, ListFiller, MOST_COUNTED_ITEMS, RowKey,
    TableFiller, ValueCounter, is_text_hash,
};
use crate::array_functions::{
    fill_byte_range, fill_float_range, find_next_match, has_list_keys, pick_places,
};
use crate::array_items::{ItemValue, TextStart};
use crate::array_looks::call_array_look;
use crate::item_scans::{add_numbers, find_number_stop, has_text_blocks};
use crate::key_texts::{find_kept_key, is_packed_word, read_kept_address, share_kept_key};
use crate::quick_builds::build_quick_array;
use crate::value_rules::*;

/// A call of the function `function_number`, which its caller knows when it
/// is built. `read_item` gives the values, `argument_count` of them, where
/// a variable with no value is never an ordinary one; `pick_index` gives a
/// number from 0 to the one it gets, at random.
#[inline(always)]
pub fn call_quick_array<'value>(
    function_number: i64,
    argument_count: u32,
    read_item: impl Fn(u32) -> &'value ItemValue,
    pick_index: impl FnMut(usize) -> usize,
) -> Option<ItemValue> {
    if is_array_look(function_number) {
        return Some(call_array_look(function_number, argument_count, read_item));
    }
    match (function_number, argument_count) {
        (IN_ARRAY_FUNCTION | NAMED_SEARCH_FUNCTION | SEARCH_FUNCTION, 2 | 3) => {
            let array_view = read_item(1).view_array()?;
            let is_exact = argument_count == 3 && read_boolean(read_item(2))?;
            if read_item(0).is_unset() {
                return None;
            }
            let found_place = find_quick_match(array_view, read_item(0), is_exact, 0);
            match found_place {
                Some(place_index) if function_number == SEARCH_FUNCTION => {
                    create_quick_key(array_view, place_index)
                }
                _ => Some(ItemValue::create_boolean(found_place.is_some())),
            }
        }
        (HAS_KEY_FUNCTION | KEY_EXISTS_FUNCTION | NAMED_KEY_FUNCTION, 2) => {
            let array_view = read_item(1).view_array()?;
            read_item(0)
                .is_key_of(array_view)
                .map(ItemValue::create_boolean)
        }
        (LIST_KEYS_FUNCTION, 1) => list_quick_keys(read_item(0).view_array()?),
        (LIST_KEYS_FUNCTION, 2 | 3) => {
            let is_exact = argument_count == 3 && read_boolean(read_item(2))?;
            if read_item(1).is_unset() {
                return None;
            }
            list_quick_matches(read_item(0).view_array()?, read_item(1), is_exact)
        }
        (LIST_VALUES_FUNCTION, 1) => list_quick_values(read_item(0).view_array()?),
        (
            FIRST_KEY_FUNCTION | LAST_KEY_FUNCTION | FIRST_VALUE_FUNCTION | LAST_VALUE_FUNCTION,
            1,
        ) => {
            let array_view = read_item(0).view_array()?;
            if array_view.has_references() {
                return None;
            }
            let place_items = array_view.read_place_items();
            let place_index =
                if matches!(function_number, FIRST_KEY_FUNCTION | FIRST_VALUE_FUNCTION) {
                    0
                } else {
                    place_items.len().checked_sub(1)?
                };
            let end_item = place_items
                .get(place_index)
                .filter(|item_value| !item_value.is_unset())?;
            if matches!(function_number, FIRST_KEY_FUNCTION | LAST_KEY_FUNCTION) {
                create_quick_key(array_view, place_index)
            } else {
                Some(end_item.clone())
            }
        }
        (IS_LIST_FUNCTION, 1) => Some(ItemValue::create_boolean(has_list_keys(
            read_item(0).view_array()?,
        ))),
        (COUNT_VALUES_FUNCTION, 1) => count_quick_values(read_item(0).view_array()?),
        (SUM_FUNCTION | PRODUCT_FUNCTION, 1) => join_quick_numbers(
            read_item(0).view_array()?,
            function_number == PRODUCT_FUNCTION,
        ),
        (COLUMN_FUNCTION, 2) => collect_quick_column(read_item(0).view_array()?, read_item(1)),
        (COLUMN_FUNCTION, 3) => {
            index_quick_column(read_item(0).view_array()?, read_item(1), read_item(2))
        }
        (PICK_KEYS_FUNCTION, 1 | 2) => {
            let array_view = read_item(0).view_array()?;
            let wanted_count = if argument_count == 2 {
                read_item(1).view_integer()?
            } else {
                1
            };
            pick_quick_keys(array_view, wanted_count, pick_index)
        }
        (RANGE_FUNCTION, 2 | 3) => create_quick_range(
            read_item(0),
            read_item(1),
            (argument_count == 3).then(|| read_item(2)),
        ),
        _ => build_quick_array(function_number, argument_count, read_item)
            .map(ItemValue::create_array),
    }
}

#[inline(always)]
fn read_boolean(item_value: &ItemValue) -> Option<bool> {
    match item_value.view_value() {
        ValueView::BooleanValue(boolean_value) => Some(boolean_value),
        _ => None,
    }
}

/// The key at a place that has an element; `None` past a memory limit.
#[inline(always)]
pub fn create_quick_key(array_view: ArrayView<'_>, place_index: usize) -> Option<ItemValue> {
    if array_view.is_list() {
        return Some(ItemValue::create_integer(place_index as i64));
    }
    match array_view.find_place_text(place_index) {
        // As both modes count places: from 1.
        Some(key_text) => key_text
            .read_text(place_index + 1)
            .map(ItemValue::create_text),
        None => match array_view.find_place_key(place_index) {
            ArrayKey::WholeNumber(key_number) => Some(ItemValue::create_integer(key_number)),
            ArrayKey::TextKey(_) => None,
        },
    }
}

/// The first place from `first_place` on whose element is the value.
#[inline(always)]
pub fn find_quick_match(
    array_view: ArrayView<'_>,
    needle_item: &ItemValue,
    is_exact: bool,
    first_place: usize,
) -> Option<usize> {
    let place_items = array_view.read_place_items();
    if let Some(needle_number) = needle_item.view_integer() {
        if cfg!(not(nphp_runtime)) && array_view.has_references() {
            // `find_number_stop` takes a reference for a whole number.
            return find_next_match(place_items, needle_item.view_value(), is_exact, first_place);
        }
        let later_items = place_items.get(first_place..)?;
        let place_index = first_place + find_number_stop(later_items, needle_number);
        let stop_item = place_items.get(place_index)?;
        if stop_item.view_integer().is_some() {
            return Some(place_index);
        }
        return find_past_other(place_items, needle_number, is_exact, place_index);
    }
    let needle_view = needle_item.view_value();
    let mut place_index = first_place;
    if let Some(needle_bytes) = needle_item.view_text()
        && (is_exact || is_word_text(needle_bytes))
        && let Some(needle_start) = TextStart::read_start(needle_item)
    {
        while place_index < place_items.len() {
            place_index += needle_start.find_text_stop(&place_items[place_index..]);
            let stop_item = place_items.get(place_index)?;
            let is_found = match stop_item.view_text() {
                Some(item_bytes) => is_same_bytes(item_bytes, needle_bytes),
                None => find_next_match(
                    &place_items[..=place_index],
                    needle_view,
                    is_exact,
                    place_index,
                )
                .is_some(),
            };
            if is_found {
                return Some(place_index);
            }
            place_index += 1;
        }
        return None;
    }
    find_next_match(place_items, needle_view, is_exact, first_place)
}

/// [`find_quick_match`] of a whole number, from a place on whose element is
/// a value of another type.
#[inline(never)]
fn find_past_other(
    place_items: &[ItemValue],
    needle_number: i64,
    is_exact: bool,
    other_place: usize,
) -> Option<usize> {
    let mut place_index = other_place;
    while place_index < place_items.len() {
        // The next few are looked at one after the other.
        let last_place = place_items.len().min(place_index + 8);
        let few_match = find_next_match(
            &place_items[..last_place],
            ValueView::IntegerNumber(needle_number),
            is_exact,
            place_index,
        );
        if few_match.is_some() {
            return few_match;
        }
        place_index = last_place + find_number_stop(&place_items[last_place..], needle_number);
        if place_items.get(place_index)?.view_integer().is_some() {
            return Some(place_index);
        }
    }
    None
}

/// `array_keys($array)`.
#[inline(always)]
pub fn list_quick_keys(array_view: ArrayView<'_>) -> Option<ItemValue> {
    let element_count = array_view.count_elements();
    if element_count == 0 {
        return Some(ItemValue::create_array(ArrayValue::create_empty()));
    }
    if !array_view.is_filled_whole() {
        return None;
    }
    if array_view.is_list() {
        return ArrayValue::create_run_list(
            element_count,
            ItemRun::create_numbers(0, 1),
            ItemValue::create_integer,
        )
        .map(ItemValue::create_array);
    }
    let (key_words, key_hashes) = array_view.read_key_rows()?;
    // The call's target often has a list of the same strings, which then
    // stays: no use of them is given up and taken again.
    let mut spare_item = ItemValue::take_spare_item();
    if array_view.lacks_number_keys()
        && let Some(spare_item) = spare_item.as_deref_mut()
        && let Some(same_list) = ArrayValue::renew_list(spare_item, element_count, |place_items| {
            let text_addresses = (1..).zip(key_words).map(read_kept_address);
            has_text_blocks(place_items, text_addresses)
        })
    {
        return Some(ItemValue::create_array(same_list));
    }
    let mut list_filler = ListFiller::create_over(spare_item, element_count)?;
    for (place_index, (&key_word, &key_hash)) in key_words.iter().zip(key_hashes).enumerate() {
        // As both modes count places: from 1. What is kept is known by the
        // word, as only that of a packed string is.
        let key_item = if !is_text_hash(key_hash) {
            ItemValue::create_integer(key_word as i64)
        } else if let Some(key_text) = find_kept_key(place_index + 1, key_word) {
            ItemValue::create_text(key_text)
        } else if is_packed_word(key_word)
            && let Some(key_text) = share_kept_key(place_index + 1, key_word)
        {
            ItemValue::create_text(key_text)
        } else {
            create_quick_key(array_view, place_index)?
        };
        // Safety: one for each element.
        unsafe { list_filler.add_item(key_item) };
    }
    Some(ItemValue::create_array(list_filler.finish_list()))
}

/// `array_keys($array, $value)`.
#[inline(always)]
fn list_quick_matches(
    array_view: ArrayView<'_>,
    needle_item: &ItemValue,
    is_exact: bool,
) -> Option<ItemValue> {
    let mut key_list = ArrayValue::create_empty();
    let mut next_place = 0;
    while let Some(found_place) = find_quick_match(array_view, needle_item, is_exact, next_place) {
        key_list
            .append_item(create_quick_key(array_view, found_place)?)
            .ok()?;
        next_place = found_place + 1;
    }
    Some(ItemValue::create_array(key_list))
}

/// `array_values($array)`.
#[inline(always)]
fn list_quick_values(array_view: ArrayView<'_>) -> Option<ItemValue> {
    let element_count = array_view.count_elements();
    if element_count == 0 || !array_view.is_filled_whole() || array_view.has_references() {
        return None;
    }
    if array_view.is_list() {
        return (array_view.find_next_key() == element_count as i64)
            .then(|| ItemValue::create_array(array_view.share_array()));
    }
    ArrayValue::copy_items(array_view.read_place_items()).map(ItemValue::create_array)
}

/// `array_count_values` of whole numbers alone, or of short strings alone
/// that start with a letter.
#[inline(always)]
fn count_quick_values(array_view: ArrayView<'_>) -> Option<ItemValue> {
    let place_items = array_view.read_place_items();
    let first_item = place_items.first()?;
    let has_numbers = first_item.view_integer().is_some();
    // A table whose first key is 0 may be a list.
    if first_item.view_integer() == Some(0)
        || !has_numbers && first_item.read_letter_word().is_none()
    {
        return None;
    }
    let counts_table = if has_numbers {
        count_quick_words::<false>(place_items)
    } else {
        count_quick_words::<true>(place_items)
    };
    counts_table.map(ItemValue::create_array)
}

/// The counts of the words the values have; `None` when one has none.
/// `IS_TEXT` is [`ValueCounter::count_items`]'s.
#[inline(always)]
fn count_quick_words<const IS_TEXT: bool>(place_items: &[ItemValue]) -> Option<ArrayValue> {
    let mut value_counter = ValueCounter::create_counter();
    if place_items.len() <= MOST_COUNTED_ITEMS
        && let Some(key_count) = value_counter.count_items::<IS_TEXT>(place_items)
    {
        return value_counter.create_table::<IS_TEXT>(key_count);
    }
    count_many_words::<IS_TEXT>(&mut value_counter, place_items)
}

/// [`count_quick_words`] of more values than are counted at once, or of
/// some that differ and share a position of the counter.
#[cold]
#[inline(never)]
fn count_many_words<const IS_TEXT: bool>(
    value_counter: &mut ValueCounter,
    place_items: &[ItemValue],
) -> Option<ArrayValue> {
    let mut counts_table: Option<TableFiller> = None;
    // A value past the first may leave them to the ordinary way: the value
    // the call's target has stays until then.
    ItemValue::take_spare_item();
    for counted_items in place_items.chunks(MOST_COUNTED_ITEMS) {
        match value_counter.count_items::<IS_TEXT>(counted_items) {
            Some(key_count) => {
                for key_index in 0..key_count {
                    // Safety: below what it gave.
                    let (key_word, word_count) =
                        unsafe { value_counter.read_count::<IS_TEXT>(key_index) };
                    add_word_count::<IS_TEXT>(&mut counts_table, key_word, word_count)?;
                }
            }
            None => {
                for item_value in counted_items {
                    let key_word = if IS_TEXT {
                        item_value.read_letter_word()?
                    } else {
                        item_value.view_integer()? as u64
                    };
                    add_word_count::<IS_TEXT>(&mut counts_table, key_word, 1)?;
                }
            }
        }
    }
    counts_table?.finish_table()
}

/// Adds to the count a word has in a table, which is made with the first.
#[inline(never)]
fn add_word_count<const IS_TEXT: bool>(
    counts_table: &mut Option<TableFiller>,
    key_word: u64,
    word_count: i64,
) -> Option<()> {
    /// The room a table starts with: one with more keys grows.
    const FIRST_COUNT_ROOM: usize = 64;
    if counts_table.is_none() {
        *counts_table = Some(TableFiller::create_filler(FIRST_COUNT_ROOM)?);
    }
    let table_filler = counts_table.as_mut()?;
    let table_key = table_filler.hash_key::<IS_TEXT>(key_word);
    match table_filler.find_item(table_key) {
        Ok(held_count) => held_count.add_whole(word_count),
        Err(index_position) => {
            let count_item = ItemValue::create_integer(word_count);
            if !table_filler.add_item(table_key, index_position, count_item) {
                return None;
            }
        }
    }
    Some(())
}

/// `array_sum` or `array_product` of whole numbers and floats.
#[inline(always)]
fn join_quick_numbers(array_view: ArrayView<'_>, is_product: bool) -> Option<ItemValue> {
    let place_items = array_view.read_place_items();
    let (mut place_index, mut whole_total) = (0, 1);
    if is_product {
        while let Some(item_number) = place_items
            .get(place_index)
            .and_then(ItemValue::view_integer)
        {
            whole_total = i64::checked_mul(whole_total, item_number)?;
            place_index += 1;
        }
    } else {
        (place_index, whole_total) = add_numbers(place_items);
    }
    let Some(stop_item) = place_items.get(place_index) else {
        return Some(ItemValue::create_integer(whole_total));
    };
    // A whole number that takes the total past them, or maybe a reference
    // to one.
    if stop_item.view_integer().is_some() || array_view.has_references() {
        return None;
    }
    let mut float_total = whole_total as f64;
    for item_value in &place_items[place_index..] {
        let item_float = match item_value.view_value() {
            ValueView::FloatNumber(item_float) => item_float,
            ValueView::IntegerNumber(item_number) => item_number as f64,
            _ => return None,
        };
        if is_product {
            float_total *= item_float;
        } else {
            float_total += item_float;
        }
    }
    Some(ItemValue::create_number(NumberValue::FloatNumber(
        float_total,
    )))
}

/// `array_column($array, $column_key)`, with a key that is a whole number or
/// a string.
#[inline(always)]
fn collect_quick_column(array_view: ArrayView<'_>, column_item: &ItemValue) -> Option<ItemValue> {
    if array_view.has_references() {
        return None;
    }
    let column_key = RowKey::create_key(column_item)?;
    let mut list_filler = ListFiller::create_filler(array_view.count_elements())?;
    let mut row_items = array_view.read_place_items();
    while let Some((first_item, later_items)) = row_items.split_first() {
        if let Some(like_rows) = LikeRows::find_like(first_item, [column_key]) {
            // Safety: at most one for each element. The first is taken.
            let taken_count = unsafe { list_filler.add_column(row_items, &like_rows) };
            row_items = &row_items[taken_count..];
            continue;
        }
        if let Some(row_view) = first_item.view_array()
            && let Some(column_value) = column_key.find_value(row_view)
        {
            // Safety: as above.
            unsafe { list_filler.add_copy(column_value) };
        }
        row_items = later_items;
    }
    Some(ItemValue::create_array(list_filler.finish_list()))
}

/// `array_column($array, $column_key, $index_key)` of rows that are arrays
/// with a whole number or a short string that starts with a letter at the
/// index's key.
#[inline(always)]
fn index_quick_column(
    array_view: ArrayView<'_>,
    column_item: &ItemValue,
    index_item: &ItemValue,
) -> Option<ItemValue> {
    if array_view.has_references() {
        return None;
    }
    let row_keys = [
        RowKey::create_key(column_item)?,
        RowKey::create_key(index_item)?,
    ];
    // The value the call's target has stays until all rows are read: one
    // with another key leaves the array to the ordinary way.
    let spare_item = ItemValue::take_spare_item();
    let mut table_filler = TableFiller::create_filler(array_view.count_elements())?;
    let mut row_items = array_view.read_place_items();
    while let Some((first_item, later_items)) = row_items.split_first() {
        if let Some(like_rows) = LikeRows::find_like(first_item, row_keys) {
            let [_, first_key] = like_rows.read_row(first_item)?;
            // Safety: there is room for all the rows.
            let taken_count = unsafe {
                if first_key.view_integer().is_none() {
                    table_filler.add_rows::<true>(row_items, &like_rows)
                } else {
                    table_filler.add_rows::<false>(row_items, &like_rows)
                }
            };
            row_items = &row_items[taken_count..];
            if taken_count == 0 {
                while let Some((row_item, later_items)) = row_items.split_first()
                    && let Some(row_values) = like_rows.read_row(row_item)
                {
                    table_filler.add_row(row_values)?;
                    row_items = later_items;
                }
            }
            continue;
        }
        row_items = later_items;
        let Some(row_view) = first_item.view_array() else {
            continue;
        };
        let Some(column_value) = row_keys[0].find_value(row_view) else {
            continue;
        };
        let key_item = row_keys[1].find_value(row_view)?;
        table_filler.add_row([column_value, key_item])?;
    }
    let given_array = table_filler.finish_table()?;
    if let Some(spare_item) = spare_item {
        ArrayValue::release_spare(spare_item);
    }
    Some(ItemValue::create_array(given_array))
}

/// `array_rand` of an array with no empty place.
#[inline(always)]
fn pick_quick_keys(
    array_view: ArrayView<'_>,
    wanted_count: i64,
    mut pick_index: impl FnMut(usize) -> usize,
) -> Option<ItemValue> {
    let element_count = array_view.count_elements();
    if element_count == 0 || !array_view.is_filled_whole() {
        return None;
    }
    if wanted_count == 1 {
        return create_quick_key(array_view, pick_index(element_count - 1));
    }
    if wanted_count <= 0 || wanted_count > element_count as i64 {
        return None;
    }
    pick_places(array_view, wanted_count as usize, pick_index).ok()
}

/// `range` of whole numbers, of numbers with a step that is a float, or of
/// two letters.
#[inline(always)]
fn create_quick_range(
    start_item: &ItemValue,
    end_item: &ItemValue,
    step_item: Option<&ItemValue>,
) -> Option<ItemValue> {
    // Whole numbers first, as nearly every call has: with no more looked at
    // than their types.
    if let Some(start_number) = start_item.view_integer()
        && let Some(last_number) = end_item.view_integer()
        && let Some(number_step) = step_item.map_or(Some(1), ItemValue::view_integer)
    {
        if number_step <= 0 {
            return None;
        }
        return create_whole_run(start_number, last_number, number_step);
    }
    create_other_range(start_item, end_item, step_item).map(ItemValue::create_array)
}

/// [`create_quick_range`] of the rest: apart from it, so that whole numbers
/// need less kept over the call that makes their list.
#[inline(never)]
fn create_other_range(
    start_item: &ItemValue,
    end_item: &ItemValue,
    step_item: Option<&ItemValue>,
) -> Option<ArrayValue> {
    if let Some(start_number) = start_item.view_integer() {
        return create_float_run(start_number, end_item.view_integer()?, step_item?);
    }
    if step_item.is_some_and(|step_item| step_item.view_integer() != Some(1)) {
        return None;
    }
    match (start_item.view_text()?, end_item.view_text()?) {
        (&[start_byte @ b'A'..=b'z'], &[last_byte @ b'A'..=b'z']) => {
            fill_byte_range(start_byte, last_byte, 1)
        }
        _ => None,
    }
}

/// `range` of whole numbers with a step above 0.
#[inline(always)]
fn create_whole_run(start_number: i64, last_number: i64, number_step: i64) -> Option<ItemValue> {
    let number_distance = start_number.abs_diff(last_number);
    // A division of 32 bits takes half the time.
    let step_count = if (number_distance | number_step as u64) >> 32 == 0 {
        u64::from(number_distance as u32 / number_step as u32)
    } else {
        number_distance / number_step as u64
    };
    if step_count >= MOST_RANGE_COUNT - 1 || (step_count == 0 && number_distance != 0) {
        return None;
    }
    let signed_step = if start_number <= last_number {
        number_step
    } else {
        -number_step
    };
    ArrayValue::create_run_list(
        step_count as usize + 1,
        ItemRun::create_numbers(start_number, signed_step),
        ItemValue::create_integer,
    )
    .map(ItemValue::create_array)
}

/// The farthest two whole numbers are for [`create_float_run`]: more than
/// PHP's longest range of steps of 1.
const MOST_FLOAT_DISTANCE: f64 = (1_u64 << 40) as f64;

/// `range` of whole numbers with a step that is a float.
#[inline(always)]
fn create_float_run(
    start_number: i64,
    last_number: i64,
    step_item: &ItemValue,
) -> Option<ArrayValue> {
    let ValueView::FloatNumber(float_step) = step_item.view_value() else {
        return None;
    };
    let (start_float, last_float) = (start_number as f64, last_number as f64);
    let float_distance = (start_float - last_float).abs();
    if !(float_step > 0.0 && float_step <= float_distance && float_distance <= MOST_FLOAT_DISTANCE)
    {
        return None;
    }
    // Safety: no more than the distance, which an `i64` holds.
    let whole_step = unsafe { float_step.to_int_unchecked::<i64>() };
    // A step with nothing after its point gives whole numbers.
    if float_step == whole_step as f64 {
        return None;
    }
    fill_float_range(start_float, last_float, float_step)
}
