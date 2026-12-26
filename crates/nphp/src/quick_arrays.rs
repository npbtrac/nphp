//! The calls of PHP's functions on arrays (`array_functions.rs`) that need
//! no conversion, no warning and no message, as nearly every call: an
//! array where the function wants one, a whole number or a string where it
//! wants a key. Written once for both modes. A call that isn't such a one
//! gives `None`, with nothing done, and [`call_array_function`] does it.
//!
//! [`call_array_function`]: crate::array_functions::call_array_function

use crate::array_blocks::{ArrayKey, ArrayValue, ArrayView, ByteKey, TableFiller, TableKey};
use crate::array_functions::{
    create_byte_range, create_float_range, find_next_match, has_list_keys, pick_places,
};
use crate::array_items::{ItemValue, TextStart};
use crate::item_scans::{add_numbers, find_number_stop};
use crate::value_rules::*;

/// A call of the function `function_number`, which its caller knows when it
/// is built. `read_item` gives the values, `argument_count` of them;
/// `pick_index` a number from 0 to the one it gets, at random.
#[inline(always)]
pub fn call_quick_array<'value>(
    function_number: i64,
    argument_count: u32,
    read_item: impl Fn(u32) -> &'value ItemValue,
    pick_index: impl FnMut(usize) -> usize,
) -> Option<ItemValue> {
    match (function_number, argument_count) {
        (IN_ARRAY_FUNCTION | NAMED_SEARCH_FUNCTION | SEARCH_FUNCTION, 2 | 3) => {
            let array_view = read_item(1).view_array()?;
            let is_exact = argument_count == 3 && read_boolean(read_item(2))?;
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
            let array_key = read_plain_key(read_item(0))?;
            Some(ItemValue::create_boolean(
                array_view.find_key_place(array_key).is_some(),
            ))
        }
        (LIST_KEYS_FUNCTION, 1) => list_quick_keys(read_item(0).view_array()?),
        (LIST_KEYS_FUNCTION, 2 | 3) => {
            let is_exact = argument_count == 3 && read_boolean(read_item(2))?;
            list_quick_matches(read_item(0).view_array()?, read_item(1), is_exact)
        }
        (LIST_VALUES_FUNCTION, 1) => list_quick_values(read_item(0).view_array()?),
        (
            FIRST_KEY_FUNCTION | LAST_KEY_FUNCTION | FIRST_VALUE_FUNCTION | LAST_VALUE_FUNCTION,
            1,
        ) => {
            let array_view = read_item(0).view_array()?;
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
            read_item(0).view_array()?.read_place_items(),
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
        _ => None,
    }
}

#[inline(always)]
fn read_boolean(item_value: &ItemValue) -> Option<bool> {
    match item_value.view_value() {
        ValueView::BooleanValue(boolean_value) => Some(boolean_value),
        _ => None,
    }
}

/// A key that is a whole number or a string.
#[inline(always)]
fn read_plain_key(item_value: &ItemValue) -> Option<ArrayKey<'_>> {
    match item_value.view_value() {
        ValueView::IntegerNumber(key_number) => Some(ArrayKey::WholeNumber(key_number)),
        ValueView::TextBytes(key_bytes) => Some(find_text_key(key_bytes)),
        _ => None,
    }
}

/// The key at a place that has an element; `None` past a memory limit.
#[inline(always)]
fn create_quick_key(array_view: ArrayView<'_>, place_index: usize) -> Option<ItemValue> {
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
    let needle_view = needle_item.view_value();
    let mut place_index = first_place;
    if let Some(needle_number) = needle_item.view_integer() {
        while place_index < place_items.len() {
            place_index += find_number_stop(&place_items[place_index..], needle_number);
            let stop_item = place_items.get(place_index)?;
            if stop_item.view_integer().is_some() {
                return Some(place_index);
            }
            // A value of another type: the next few are looked at one
            // after the other.
            let last_place = place_items.len().min(place_index + 8);
            let few_match = find_next_match(
                &place_items[..last_place],
                needle_view,
                is_exact,
                place_index,
            );
            if few_match.is_some() {
                return few_match;
            }
            place_index = last_place;
        }
        return None;
    }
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

/// `array_keys($array)`.
#[inline(always)]
fn list_quick_keys(array_view: ArrayView<'_>) -> Option<ItemValue> {
    let element_count = array_view.count_elements();
    if element_count == 0 {
        return Some(ItemValue::create_array(ArrayValue::create_empty()));
    }
    if !array_view.is_filled_whole() {
        return None;
    }
    if array_view.is_list() {
        return ArrayValue::create_number_list(0, element_count, 1).map(ItemValue::create_array);
    }
    let mut place_index = 0;
    let key_list = ArrayValue::fill_list(element_count, || {
        let key_item = create_quick_key(array_view, place_index);
        place_index += 1;
        key_item
    })?;
    // Fewer: past a memory limit.
    (place_index == element_count && key_list.find_view().count_elements() == element_count)
        .then(|| ItemValue::create_array(key_list))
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
    if element_count == 0 || !array_view.is_filled_whole() {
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
    let mut table_filler = if first_item.view_integer().is_some_and(|number| number != 0)
        || first_item.read_letter_word().is_some()
    {
        TableFiller::create_filler(place_items.len())?
    } else {
        return None;
    };
    if first_item.view_integer().is_some() {
        for item_value in place_items {
            let table_key = table_filler.hash_number(item_value.view_integer()?);
            count_table_key(&mut table_filler, table_key)?;
        }
    } else {
        for item_value in place_items {
            let table_key = table_filler.hash_word(item_value.read_letter_word()?);
            count_table_key(&mut table_filler, table_key)?;
        }
    }
    table_filler.finish_table().map(ItemValue::create_array)
}

#[inline(always)]
fn count_table_key(table_filler: &mut TableFiller, table_key: TableKey) -> Option<()> {
    match table_filler.find_item(table_key) {
        Ok(counted_item) => {
            counted_item.add_one();
            Some(())
        }
        Err(index_position) => table_filler
            .add_item(table_key, index_position, ItemValue::create_integer(1))
            .then_some(()),
    }
}

/// `array_sum` or `array_product` of whole numbers and floats.
#[inline(always)]
fn join_quick_numbers(place_items: &[ItemValue], is_product: bool) -> Option<ItemValue> {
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
    // A whole number that takes the total past them.
    if stop_item.view_integer().is_some() {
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

/// The elements of rows at one key, most often at the same place in each.
struct RowColumn<'text> {
    column_key: ArrayKey<'text>,
    last_place: usize,
}

impl<'text> RowColumn<'text> {
    #[inline(always)]
    fn create_column(key_item: &'text ItemValue) -> Option<RowColumn<'text>> {
        Some(RowColumn {
            column_key: read_plain_key(key_item)?,
            last_place: 0,
        })
    }

    #[inline(always)]
    fn find_value<'row>(&mut self, row_view: ArrayView<'row>) -> Option<&'row ItemValue> {
        if let ArrayKey::TextKey(key_bytes) = self.column_key
            && !row_view.is_list()
        {
            if row_view.has_text_at(self.last_place, ByteKey::create_key(key_bytes)) {
                return row_view.find_place_value(self.last_place);
            }
            self.last_place = row_view.find_key_place(self.column_key)?;
            return row_view.find_place_value(self.last_place);
        }
        row_view.find_item(self.column_key)
    }
}

/// `array_column($array, $column_key)` of rows that are arrays.
#[inline(always)]
fn collect_quick_column(array_view: ArrayView<'_>, column_item: &ItemValue) -> Option<ItemValue> {
    let mut row_column = RowColumn::create_column(column_item)?;
    let mut row_items = array_view.read_place_items().iter();
    ArrayValue::fill_list(array_view.count_elements(), || {
        for row_item in row_items.by_ref() {
            if let Some(row_view) = row_item.view_array()
                && let Some(column_value) = row_column.find_value(row_view)
            {
                return Some(column_value.clone());
            }
        }
        None
    })
    .map(ItemValue::create_array)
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
    let mut row_column = RowColumn::create_column(column_item)?;
    let mut index_column = RowColumn::create_column(index_item)?;
    let mut table_filler = TableFiller::create_filler(array_view.count_elements())?;
    for row_item in array_view.read_place_items() {
        let Some(row_view) = row_item.view_array() else {
            continue;
        };
        let Some(column_value) = row_column.find_value(row_view) else {
            continue;
        };
        let key_item = index_column.find_value(row_view)?;
        let table_key = match key_item.read_letter_word() {
            Some(key_word) => table_filler.hash_word(key_word),
            None => match key_item.view_integer()? {
                // Such a table may be a list.
                0 => return None,
                key_number => table_filler.hash_number(key_number),
            },
        };
        match table_filler.find_item(table_key) {
            Ok(held_item) => held_item.write_over(column_value.clone()),
            Err(index_position) => {
                if !table_filler.add_item(table_key, index_position, column_value.clone()) {
                    return None;
                }
            }
        }
    }
    table_filler.finish_table().map(ItemValue::create_array)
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
    let step_view = match step_item {
        Some(step_item) => step_item.view_value(),
        None => ValueView::IntegerNumber(1),
    };
    let (start_view, end_view) = (start_item.view_value(), end_item.view_value());
    match (start_view, end_view, step_view) {
        (
            ValueView::IntegerNumber(start_number),
            ValueView::IntegerNumber(last_number),
            ValueView::IntegerNumber(number_step @ 1..),
        ) => {
            let number_distance = start_number.abs_diff(last_number);
            let step_count = number_distance / number_step as u64;
            if step_count >= MOST_RANGE_COUNT - 1 || (step_count == 0 && number_distance != 0) {
                return None;
            }
            let signed_step = if start_number <= last_number {
                number_step
            } else {
                -number_step
            };
            ArrayValue::create_number_list(start_number, step_count as usize + 1, signed_step)
                .map(ItemValue::create_array)
        }
        (
            ValueView::IntegerNumber(start_number),
            ValueView::IntegerNumber(last_number),
            ValueView::FloatNumber(float_step),
        ) => {
            let (start_float, last_float) = (start_number as f64, last_number as f64);
            let float_distance = (start_float - last_float).abs();
            // A step with nothing after its point gives whole numbers.
            if !(float_step > 0.0 && float_step <= float_distance)
                || float_step == float_step as i64 as f64
            {
                return None;
            }
            create_float_range(start_float, last_float, float_step).ok()
        }
        (
            ValueView::TextBytes(&[start_byte @ b'A'..=b'z']),
            ValueView::TextBytes(&[last_byte @ b'A'..=b'z']),
            ValueView::IntegerNumber(1),
        ) => create_byte_range(start_byte, last_byte, 1).ok(),
        _ => None,
    }
}
