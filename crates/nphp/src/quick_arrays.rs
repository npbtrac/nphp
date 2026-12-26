//! The calls of PHP's functions on arrays (`array_functions.rs`) that need
//! no conversion, no warning and no message, as nearly every call: an
//! array where the function wants one, a whole number or a string where it
//! wants a key. Written once for both modes. A call that isn't such a one
//! gives `None`, with nothing done, and [`call_array_function`] does it: also
//! one that gives or reads elements of an array that may have references.
//!
//! [`call_array_function`]: crate::array_functions::call_array_function

use core::mem::MaybeUninit;

use crate::array_blocks::{
    ArrayKey, ArrayValue, ArrayView, ListFiller, MOST_COUNTED_ITEMS, RowKey, TableFiller,
    ValueCounter, is_text_hash,
};
use crate::array_functions::{
    create_byte_range, create_float_range, find_next_match, has_list_keys, pick_places,
};
use crate::array_items::{ItemValue, TextStart};
use crate::array_looks::call_array_look;
use crate::item_scans::{add_numbers, find_number_stop};
use crate::key_texts::{find_kept_key, is_packed_word, share_kept_key};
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
pub fn read_plain_key(item_value: &ItemValue) -> Option<ArrayKey<'_>> {
    match item_value.view_value() {
        ValueView::IntegerNumber(key_number) => Some(ArrayKey::WholeNumber(key_number)),
        ValueView::TextBytes(key_bytes) => Some(find_text_key(key_bytes)),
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
    let (key_words, key_hashes) = array_view.read_key_rows()?;
    let mut list_filler = ListFiller::create_filler(element_count)?;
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
    let mut counts_table: Option<TableFiller> = None;
    // How many of the values are the same nobody knows yet, but for a list
    // that is counted at once.
    let has_more = place_items.len() > MOST_COUNTED_ITEMS;
    if has_more {
        // A value past the first may leave them to the ordinary way: the
        // value the call's target has stays until then.
        ItemValue::take_spare_item();
    }
    for counted_items in place_items.chunks(MOST_COUNTED_ITEMS) {
        match value_counter.count_items::<IS_TEXT>(counted_items) {
            Some(key_count) if !has_more => {
                counts_table = Some(value_counter.create_table::<IS_TEXT>(key_count)?);
            }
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
    let mut row_key = RowKey::create_key(read_plain_key(column_item)?);
    let mut list_filler = ListFiller::create_filler(array_view.count_elements())?;
    let mut row_items = array_view.read_place_items().iter();
    loop {
        // The rows like the last one, then one that isn't.
        let row_place = row_key.read_place();
        let other_item = loop {
            let row_item = row_items.next();
            let Some(column_value) = row_item.and_then(|row_item| row_place.find_same(row_item))
            else {
                break row_item;
            };
            // Safety: at most one for each element.
            unsafe { list_filler.add_item(column_value.clone()) };
        };
        let Some(other_item) = other_item else {
            break;
        };
        if let Some(row_view) = other_item.view_array()
            && let Some(column_value) = row_key.find_value(row_view)
        {
            // Safety: as above.
            unsafe { list_filler.add_item(column_value.clone()) };
        }
    }
    Some(ItemValue::create_array(list_filler.finish_list()))
}

/// How many rows are read before their values are put in the table.
const GATHERED_ROWS: usize = 64;

/// The keys and the values of some rows, all whole numbers or all packed
/// strings: they are read in one loop and written in another, each with
/// few enough numbers for the processor's registers. 1 KiB on the stack
/// while a function runs, of which only the rows there are is written.
struct GatheredRows {
    keyed_items: [MaybeUninit<(u64, *const ItemValue)>; GATHERED_ROWS],
    row_count: usize,
    has_texts: bool,
    /// How many rows there are in all.
    most_count: usize,
}

impl GatheredRows {
    /// Takes the value of a row whose key is `key_item`; `None` past a
    /// memory limit, and for a key that is neither a whole number but 0,
    /// which a list may start with, nor a string
    /// [`ItemValue::read_letter_word`] takes.
    ///
    /// # Safety
    /// The values stay where they are until the last are written. At most
    /// [`GATHERED_ROWS`] are taken before [`Self::write_rows`].
    #[inline(always)]
    unsafe fn take_row(
        &mut self,
        table_filler: &mut Option<TableFiller>,
        (column_value, key_item): (&ItemValue, &ItemValue),
    ) -> Option<()> {
        let (key_word, is_text) = match key_item.read_letter_word() {
            Some(key_word) => (key_word, true),
            None => match key_item.view_integer()? {
                0 => return None,
                key_number => (key_number as u64, false),
            },
        };
        // Safety: the caller's promise.
        unsafe {
            if self.has_texts != is_text {
                self.write_rows(table_filler, false)?;
                self.has_texts = is_text;
            }
            self.keyed_items
                .get_unchecked_mut(self.row_count)
                .write((key_word, column_value));
        }
        self.row_count += 1;
        Some(())
    }

    /// Puts the values of the rows in the table, which is made with the
    /// first of them. `is_last` says that these are all the rows: nothing
    /// is then left that could leave the array to the ordinary way.
    ///
    /// # Safety
    /// As [`Self::take_row`].
    #[inline(always)]
    unsafe fn write_rows(
        &mut self,
        table_filler: &mut Option<TableFiller>,
        is_last: bool,
    ) -> Option<()> {
        if self.row_count == 0 {
            return Some(());
        }
        if table_filler.is_none() {
            if !is_last {
                // The value the call's target has stays until then.
                ItemValue::take_spare_item();
            }
            *table_filler = Some(TableFiller::create_filler(self.most_count)?);
        }
        let table_filler = table_filler.as_mut()?;
        // Safety: that many were written, and the caller's promise.
        unsafe {
            let keyed_items =
                core::slice::from_raw_parts(self.keyed_items.as_ptr().cast(), self.row_count);
            self.row_count = 0;
            if self.has_texts {
                table_filler.set_items::<true>(keyed_items)
            } else {
                table_filler.set_items::<false>(keyed_items)
            }
        }
    }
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
    let mut row_column = RowKey::create_key(read_plain_key(column_item)?);
    let mut index_column = RowKey::create_key(read_plain_key(index_item)?);
    let mut table_filler = None;
    let mut gathered_rows = GatheredRows {
        keyed_items: [const { MaybeUninit::uninit() }; GATHERED_ROWS],
        row_count: 0,
        has_texts: true,
        most_count: array_view.count_elements(),
    };
    let place_items = array_view.read_place_items();
    let is_last = place_items.len() <= GATHERED_ROWS;
    for some_items in place_items.chunks(GATHERED_ROWS) {
        let mut row_items = some_items.iter();
        loop {
            // The rows like the last one, then one that isn't.
            let (column_place, index_place) = (row_column.read_place(), index_column.read_place());
            let other_item = loop {
                let row_item = row_items.next();
                let Some((column_value, key_item)) = row_item
                    .and_then(|row_item| column_place.find_same_pair(index_place, row_item))
                else {
                    break row_item;
                };
                // Safety: the values are the array's, which stays; one for
                // each of the chunk's.
                unsafe { gathered_rows.take_row(&mut table_filler, (column_value, key_item))? };
            };
            let Some(other_item) = other_item else {
                break;
            };
            let Some(row_view) = other_item.view_array() else {
                continue;
            };
            let Some(column_value) = row_column.find_value(row_view) else {
                continue;
            };
            let key_item = index_column.find_value(row_view)?;
            // Safety: as above.
            unsafe { gathered_rows.take_row(&mut table_filler, (column_value, key_item))? };
        }
        // Safety: as above.
        unsafe { gathered_rows.write_rows(&mut table_filler, is_last)? };
    }
    let given_array = match table_filler {
        Some(table_filler) => table_filler.finish_table()?,
        None => ArrayValue::create_empty(),
    };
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
