//! The calls of PHP's functions that build an array of others (epic 21,
//! story 2) that need no conversion, no warning and no message, as
//! `quick_arrays.rs` has those of story 1: arrays with no element taken
//! out and no reference, whose keys are the places of a list or short
//! strings that start with a letter. Each gives `None` for any other call,
//! with nothing done, and `array_builders.rs` does it.
//!
//! Each function is one copy for all who call it: they work on whole
//! arrays, so a call costs little next to that.

use crate::array_blocks::{
    ArrayKey, ArrayValue, ArrayView, ElementRun, MOST_COMPARED_ITEMS, NO_NEXT_KEY, NewItems,
    find_first_places, is_flat_array, keeps_list,
};
use crate::array_items::{ItemValue, lend_spare};
use crate::key_texts::{MOST_PACKED_KEY, join_key_word, pack_key_bytes};
use crate::quick_arrays::list_quick_keys;
use crate::value_rules::*;

/// The most arrays of one call that are looked at here.
const MOST_MERGED_ARRAYS: usize = 4;

/// The most keys written in one call that are joined with an array.
#[allow(dead_code)]
pub const MOST_WRITTEN_PAIRS: usize = 8;

/// The greatest number [`pack_long_number`] takes.
const MOST_PACKED_NUMBER: u32 = 99_999_999;

/// The most levels of arrays in arrays that are joined here.
const MOST_JOINED_LEVELS: u32 = 16;

/// A call of a function that builds an array; `None` also for one this
/// file has nothing for. The array and no value: the functions here, which
/// are calls of their own, give it in a register then.
#[inline(always)]
pub fn build_quick_array<'value>(
    function_number: i64,
    argument_count: u32,
    read_item: impl Fn(u32) -> &'value ItemValue,
) -> Option<ArrayValue> {
    let read_array = |argument_index: u32| read_item(argument_index).view_array();
    let read_flag = |argument_index: u32| {
        if argument_index < argument_count {
            read_boolean(read_item(argument_index))
        } else {
            Some(false)
        }
    };
    match (function_number, argument_count) {
        (MERGE_FUNCTION | REPLACE_ITEMS_FUNCTION, 2) => {
            let given_views = [read_array(0)?, read_array(1)?];
            join_arrays(&given_views, function_number == REPLACE_ITEMS_FUNCTION)
        }
        (MERGE_DEEP_FUNCTION | REPLACE_DEEP_FUNCTION, 2) => join_over_spare(
            (read_array(0)?, read_array(1)?),
            function_number == MERGE_DEEP_FUNCTION,
        ),
        (MERGE_FUNCTION | REPLACE_ITEMS_FUNCTION, 3) => {
            let given_views = [read_array(0)?, read_array(1)?, read_array(2)?];
            join_arrays(&given_views, function_number == REPLACE_ITEMS_FUNCTION)
        }
        (MERGE_FUNCTION | REPLACE_ITEMS_FUNCTION, 4) => {
            let given_views = [
                read_array(0)?,
                read_array(1)?,
                read_array(2)?,
                read_array(3)?,
            ];
            join_arrays(&given_views, function_number == REPLACE_ITEMS_FUNCTION)
        }
        (COMBINE_FUNCTION, 2) => combine_items(read_array(0)?, read_array(1)?),
        (FILL_KEYS_FUNCTION, 2) => {
            let filled_item = read_plain(read_item(1))?;
            fill_item_keys(read_array(0)?, filled_item)
        }
        (FLIP_ARRAY_FUNCTION, 1) => flip_items(read_array(0)?),
        (FILL_LIST_FUNCTION, 3) => fill_items(
            read_item(0).view_integer()?,
            read_item(1).view_integer()?,
            read_plain(read_item(2))?,
        ),
        (PAD_ARRAY_FUNCTION, 3) => pad_items(
            read_array(0)?,
            read_item(1).view_integer()?,
            read_plain(read_item(2))?,
        ),
        (SLICE_ARRAY_FUNCTION, 2..=4) => {
            let length = if argument_count == 2 {
                None
            } else {
                match read_item(2).view_integer() {
                    Some(length) => Some(length),
                    None if matches!(read_item(2).view_value(), ValueView::NullValue)
                        && !read_item(2).is_unset() =>
                    {
                        None
                    }
                    None => return None,
                }
            };
            slice_items(
                read_array(0)?,
                (read_item(1).view_integer()?, length),
                read_flag(3)?,
            )
        }
        (CHUNK_ARRAY_FUNCTION, 2) => split_items(read_array(0)?, read_item(1).view_integer()?),
        (REVERSE_ARRAY_FUNCTION, 1 | 2) => reverse_items(read_array(0)?, read_flag(1)?),
        (UNIQUE_VALUES_FUNCTION, 1) => find_unique_items(read_array(0)?),
        (CHANGE_CASE_FUNCTION, 1) => change_item_keys(read_array(0)?, false),
        (CHANGE_CASE_FUNCTION, 2) => {
            change_item_keys(read_array(0)?, read_item(1).view_integer()? != 0)
        }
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

/// A value to put in an array as it is.
#[inline(always)]
fn read_plain(item_value: &ItemValue) -> Option<&ItemValue> {
    (!item_value.is_unset() && !item_value.is_reference()).then_some(item_value)
}

/// `array_merge` and `array_replace` of arrays that each have an element.
#[inline(never)]
fn join_arrays(given_views: &[ArrayView<'_>], replaces_numbers: bool) -> Option<ArrayValue> {
    debug_assert!(given_views.len() <= MOST_MERGED_ARRAYS);
    let (&first_view, later_views) = given_views.split_first()?;
    let first_items = first_view.read_whole_items()?;
    if let Some(first_keys) = first_view.read_packed_keys() {
        if replaces_numbers && first_view.find_pointer_place() != 0 {
            return None;
        }
        let mut most_count = first_items.len();
        for later_view in later_views {
            most_count += later_view.read_whole_items()?.len();
            later_view.read_packed_keys()?;
        }
        return ArrayValue::create_merged_table(
            most_count,
            (first_keys, first_items),
            find_joined_next(first_view, replaces_numbers),
            later_views.iter().filter_map(|later_view| {
                Some((
                    later_view.read_packed_keys()?,
                    later_view.read_place_items(),
                ))
            }),
            |_, later_item| Some(later_item.clone()),
        );
    }
    if !replaces_numbers {
        let mut item_count = 0;
        for given_view in given_views {
            item_count += given_view.read_whole_items()?.len();
            if !given_view.has_numbers_alone() {
                return None;
            }
        }
        let item_runs = given_views
            .iter()
            .map(|given_view| given_view.read_place_items());
        return ArrayValue::create_merged_list(item_count, item_runs);
    }
    if !first_view.is_list() || first_view.find_pointer_place() != 0 {
        return None;
    }
    for later_view in later_views {
        // A list with places that hold nothing is what `[5 => 'a']` makes.
        if later_view.has_references()
            || !later_view.has_numbers_alone()
            || walk_places(*later_view).any(|(list_place, _)| list_place >= first_items.len())
        {
            return None;
        }
    }
    let place_changes = later_views
        .iter()
        .flat_map(|later_view| walk_places(*later_view));
    ArrayValue::copy_changed_list(first_view, place_changes, |_, later_item| {
        Some(later_item.clone())
    })
}

/// `$list = array_merge($list, $other)` and `array_merge($other, $list)`
/// (`comes_first`), in the list's own block: `None`, with nothing done, when
/// it has no room for the others, something else uses it, or one of the two
/// is another kind of array.
#[allow(dead_code)]
#[inline(always)]
pub fn join_own_list(
    own_item: &mut ItemValue,
    given_item: &ItemValue,
    comes_first: bool,
) -> Option<ItemValue> {
    let given_view = given_item.view_array()?;
    let given_items = given_view.read_whole_items()?;
    (given_view.has_numbers_alone()
        && own_item
            .find_array_mut()?
            .join_in_place(given_items, comes_first))
    .then(|| core::mem::replace(own_item, ItemValue::NO_VALUE))
}

/// One of the joins with elements written in the call
/// ([`is_written_join`]): of the array that is the first of `given_items`
/// and what comes after it there: values, or each after its key. A key
/// whose bit is set in `part_bits` is the end of one whose text, in the
/// order of the keys, comes after all of those. The result takes the place of what is in
/// `target_item`, in its block when it can, and nothing is left in the
/// others. `false`, with nothing done, when it needs a warning, or is of
/// other arrays than this file's functions take.
#[allow(dead_code)]
#[inline(always)]
pub fn join_written_items(
    function_number: i64,
    target_item: &mut ItemValue,
    given_items: &mut [ItemValue],
    part_bits: u8,
) -> bool {
    let joined_item = lend_spare(target_item, || {
        let (array_item, written_items) = given_items.split_first_mut()?;
        let first_view = array_item.view_array()?;
        let joined_array = match function_number {
            MERGE_LISTED_JOIN => join_written_values(first_view, written_items),
            _ => join_written_keys(
                first_view,
                written_items,
                part_bits,
                function_number == REPLACE_KEYED_JOIN,
            ),
        }?;
        Some(ItemValue::create_array(joined_array))
    });
    let Some(joined_item) = joined_item else {
        return false;
    };
    target_item.write_over(joined_item);
    // The array, which most often something else uses too, and the keys: a
    // number has nothing to let go of.
    let Some((array_item, written_items)) = given_items.split_first_mut() else {
        return true;
    };
    drop(core::mem::replace(array_item, ItemValue::NO_VALUE).take_array());
    for given_item in written_items {
        if given_item.is_block() {
            given_item.write_over(ItemValue::NO_VALUE);
        }
    }
    true
}

/// `array_merge` of an array and values with no key.
#[inline(never)]
fn join_written_values(
    first_view: ArrayView<'_>,
    written_items: &mut [ItemValue],
) -> Option<ArrayValue> {
    let first_items = first_view.read_whole_items()?;
    if !first_view.has_numbers_alone()
        || !written_items
            .iter()
            .all(|item_value| read_plain(item_value).is_some())
    {
        return None;
    }
    ArrayValue::create_longer_list(first_items, written_items)
}

/// `array_merge` or `array_replace` (`replaces_numbers`) of an array and
/// values, each after its key.
#[inline(never)]
fn join_written_keys(
    first_view: ArrayView<'_>,
    written_items: &mut [ItemValue],
    part_bits: u8,
    replaces_numbers: bool,
) -> Option<ArrayValue> {
    let first_items = first_view.read_whole_items()?;
    if replaces_numbers && first_view.find_pointer_place() != 0 {
        return None;
    }
    let pair_end = written_items
        .len()
        .checked_sub(part_bits.count_ones() as usize)?;
    let (written_items, text_items) = written_items.split_at_mut(pair_end);
    let written_pairs = written_items.as_chunks_mut::<2>().0;
    let mut key_words = [0; MOST_WRITTEN_PAIRS];
    let key_words = key_words.get_mut(..written_pairs.len())?;
    let Some(first_keys) = first_view.read_packed_keys() else {
        if !replaces_numbers || !first_view.is_list() || part_bits != 0 {
            return None;
        }
        for (key_word, [key_item, value_item]) in key_words.iter_mut().zip(&*written_pairs) {
            read_plain(value_item)?;
            *key_word = key_item.view_integer()? as u64;
            if *key_word >= first_items.len() as u64 {
                return None;
            }
        }
        return ArrayValue::copy_written_list(first_view, key_words, written_pairs);
    };
    let mut text_items = text_items.iter();
    for (key_index, [key_item, value_item]) in written_pairs.iter().enumerate() {
        read_plain(value_item)?;
        key_words[key_index] = if part_bits >> key_index & 1 != 0 {
            join_key_parts(text_items.next()?, key_item)?
        } else {
            key_item.read_letter_word()?
        };
    }
    ArrayValue::create_written_table(
        (first_keys, first_items),
        find_joined_next(first_view, replaces_numbers),
        key_words,
        written_pairs,
    )
}

/// The word of the key a text and what comes after it make, joined, when a
/// table keeps it in itself: the text is one
/// [`ItemValue::read_letter_word`] takes, and the end a whole number of 0
/// to 99,999,999 or a string.
#[inline(always)]
fn join_key_parts(text_item: &ItemValue, end_item: &ItemValue) -> Option<u64> {
    let text_word = text_item.read_letter_word()?;
    let text_length = usize::from(text_word as u8 / 2);
    let (end_number, end_length) = match end_item.view_integer() {
        Some(number_value) => {
            let short_number = u32::try_from(number_value).ok()?;
            if short_number > MOST_PACKED_NUMBER {
                return None;
            }
            pack_long_number(short_number)
        }
        None => {
            let ValueView::TextBytes(end_bytes) = end_item.view_value() else {
                return None;
            };
            (pack_key_bytes(end_bytes) >> 8, end_bytes.len())
        }
    };
    let key_length = text_length + end_length;
    (key_length <= MOST_PACKED_KEY)
        .then(|| join_key_word(text_word >> 8 | end_number << (8 * text_length), key_length))
}

/// The next key of a table made of another and of what comes after it:
/// that of the first one in a copy of it, and none in a new array.
#[inline(always)]
fn find_joined_next(first_view: ArrayView<'_>, is_copy: bool) -> i64 {
    if is_copy {
        first_view.find_next_key()
    } else {
        NO_NEXT_KEY
    }
}

/// [`join_deeply`] of the arrays given to the function: in the blocks of
/// the array its result takes the place of, when that one is like it.
#[inline(never)]
fn join_over_spare(
    given_views: (ArrayView<'_>, ArrayView<'_>),
    merges_values: bool,
) -> Option<ArrayValue> {
    if let Some(spare_item) = ItemValue::take_spare_item()
        && let Some(spare_array) = spare_item.find_array_mut()
        && is_flat_array(given_views.0)
        && is_flat_array(given_views.1)
        && spare_array
            .renew_deeply::<false>(given_views, merges_values, |inner_views, merges_values| {
                join_deeply(inner_views, merges_values, 1)
            })
            .is_some()
    {
        return core::mem::replace(spare_item, ItemValue::NO_VALUE)
            .take_array()
            .ok();
    }
    join_deeply(given_views, merges_values, 0)
}

/// `array_merge_recursive` (`merges_values`) and `array_replace_recursive`
/// of two arrays, and of two arrays at one key of them, `outer_count`
/// levels down. Without references no array is inside itself.
#[inline(never)]
fn join_deeply(
    (first_view, later_view): (ArrayView<'_>, ArrayView<'_>),
    merges_values: bool,
    outer_count: u32,
) -> Option<ArrayValue> {
    let first_items = first_view.read_whole_items()?;
    // Of the first array PHP makes a copy, but for a merge of two arrays
    // given to the function.
    let is_copy = !merges_values || outer_count != 0;
    if outer_count == MOST_JOINED_LEVELS || is_copy && first_view.find_pointer_place() != 0 {
        return None;
    }
    if let Some(first_keys) = first_view.read_packed_keys() {
        let later_items = later_view.read_whole_items()?;
        let later_keys = later_view.read_packed_keys()?;
        return ArrayValue::create_merged_table(
            first_items.len() + later_items.len(),
            (first_keys, first_items),
            find_joined_next(first_view, is_copy),
            core::iter::once((later_keys, later_items)),
            |held_item, later_item| {
                if merges_values {
                    merge_two_items((held_item, later_item), outer_count)
                } else {
                    replace_item((held_item, later_item), outer_count)
                }
            },
        );
    }
    if !merges_values {
        if !first_view.is_list()
            || later_view.has_references()
            || !later_view.has_numbers_alone()
            || walk_places(later_view).any(|(list_place, _)| list_place >= first_items.len())
        {
            return None;
        }
        return ArrayValue::copy_changed_list(
            first_view,
            walk_places(later_view),
            |held_item, later_item| replace_item((held_item, later_item), outer_count),
        );
    }
    let later_items = later_view.read_whole_items()?;
    if !later_view.has_numbers_alone()
        || !first_view.has_numbers_alone()
        || is_copy && !first_view.ends_as_list()
    {
        return None;
    }
    ArrayValue::create_joined_list(
        (first_items.len(), NewItems::CopiedItems(first_items)),
        (later_items.len(), NewItems::CopiedItems(later_items)),
    )
}

/// What `array_replace_recursive` makes of two values at one key.
#[inline(always)]
fn replace_item(
    (held_item, later_item): (&ItemValue, &ItemValue),
    outer_count: u32,
) -> Option<ItemValue> {
    match (held_item.view_array(), later_item.view_array()) {
        (Some(held_view), Some(later_view)) => {
            join_deeply((held_view, later_view), false, outer_count + 1)
                .map(ItemValue::create_array)
        }
        _ => Some(later_item.clone()),
    }
}

/// What `array_merge_recursive` makes of two values at one key: a value
/// that is no array is as a list of it alone.
#[inline(always)]
fn merge_two_items(
    (held_item, later_item): (&ItemValue, &ItemValue),
    outer_count: u32,
) -> Option<ItemValue> {
    let held_items = match held_item.view_array() {
        Some(held_view) => {
            if let Some(later_view) = later_item.view_array() {
                return join_deeply((held_view, later_view), true, outer_count + 1)
                    .map(ItemValue::create_array);
            }
            if !held_view.ends_as_list() || held_view.find_pointer_place() != 0 {
                return None;
            }
            held_view.read_whole_items()?
        }
        None => core::slice::from_ref(held_item),
    };
    let later_items = match later_item.view_array() {
        Some(later_view) if later_view.has_numbers_alone() => later_view.read_whole_items()?,
        Some(_) => return None,
        None => core::slice::from_ref(later_item),
    };
    ArrayValue::create_joined_list(
        (held_items.len(), NewItems::CopiedItems(held_items)),
        (later_items.len(), NewItems::CopiedItems(later_items)),
    )
    .map(ItemValue::create_array)
}

/// The elements of an array whose keys are whole numbers alone, each with
/// its key as the place of a list: none has the one of a key below 0.
#[inline(always)]
fn walk_places(array_view: ArrayView<'_>) -> impl Iterator<Item = (usize, &ItemValue)> {
    let place_items = array_view.read_place_items();
    place_items
        .iter()
        .enumerate()
        .filter(|(_, item_value)| !item_value.is_unset())
        .map(move |(place_index, item_value)| {
            let list_place = match array_view.find_place_key(place_index) {
                ArrayKey::WholeNumber(key_number) => key_number as usize,
                ArrayKey::TextKey(_) => usize::MAX,
            };
            (list_place, item_value)
        })
}

/// `array_combine`.
#[inline(never)]
fn combine_items(keys_view: ArrayView<'_>, values_view: ArrayView<'_>) -> Option<ArrayValue> {
    let key_items = keys_view.read_whole_items()?;
    let value_items = values_view.read_whole_items()?;
    if key_items.len() != value_items.len() {
        return None;
    }
    ArrayValue::create_keyed_table(key_items, NewItems::CopiedItems(value_items))
}

/// `array_fill_keys`.
#[inline(never)]
fn fill_item_keys(keys_view: ArrayView<'_>, item_value: &ItemValue) -> Option<ArrayValue> {
    let key_items = keys_view.read_whole_items()?;
    ArrayValue::create_keyed_table(key_items, NewItems::RepeatedItem(item_value))
}

/// `array_flip`.
#[inline(never)]
fn flip_items(array_view: ArrayView<'_>) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    if array_view.is_list() {
        return ArrayValue::create_keyed_table(place_items, NewItems::PlaceNumbers);
    }
    // The list of the keys is this call's own: it takes no other's place.
    ItemValue::take_spare_item();
    let key_list = list_quick_keys(array_view)?;
    let key_items = key_list.view_array()?.read_whole_items()?;
    ArrayValue::create_keyed_table(place_items, NewItems::CopiedItems(key_items))
}

/// `array_fill` of one value at least.
#[inline(never)]
fn fill_items(first_key: i64, item_count: i64, item_value: &ItemValue) -> Option<ArrayValue> {
    let filled_count = usize::try_from(item_count)
        .ok()
        .filter(|&count| count > 0)?;
    let is_list = (0..item_count).contains(&first_key);
    ArrayValue::create_numbered(
        first_key,
        filled_count,
        is_list,
        NewItems::RepeatedItem(item_value),
    )
}

/// `array_pad` of an array it adds to.
#[inline(never)]
fn pad_items(
    array_view: ArrayView<'_>,
    wanted_count: i64,
    item_value: &ItemValue,
) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    let whole_count = wanted_count.unsigned_abs() as usize;
    if whole_count <= place_items.len() || !array_view.has_numbers_alone() {
        return None;
    }
    let own_items = (place_items.len(), NewItems::CopiedItems(place_items));
    let added_items = (
        whole_count - place_items.len(),
        NewItems::RepeatedItem(item_value),
    );
    let (first_items, last_items) = if wanted_count < 0 {
        (added_items, own_items)
    } else {
        (own_items, added_items)
    };
    ArrayValue::create_joined_list(first_items, last_items)
}

/// `array_slice` that gives one element at least.
#[inline(never)]
fn slice_items(
    array_view: ArrayView<'_>,
    (offset, length): (i64, Option<i64>),
    keeps_numbers: bool,
) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    let ElementRun {
        first_element,
        element_count,
    } = ElementRun::create_run(place_items.len(), offset, length);
    if element_count == 0 {
        return None;
    }
    let run_items = NewItems::CopiedItems(&place_items[first_element..][..element_count]);
    if !array_view.has_numbers_alone() {
        let key_words = &array_view.read_packed_keys()?[first_element..][..element_count];
        ArrayValue::create_packed_table(element_count, |key_index| key_words[key_index], run_items)
    } else if !keeps_numbers || array_view.is_list() && first_element == 0 {
        ArrayValue::create_item_list(element_count, run_items)
    } else if array_view.is_list() {
        let is_list = keeps_list(first_element, element_count);
        ArrayValue::create_numbered(first_element as i64, element_count, is_list, run_items)
    } else {
        None
    }
}

/// `array_chunk` whose keys are not kept.
#[inline(never)]
fn split_items(array_view: ArrayView<'_>, chunk_size: i64) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    let chunk_size = usize::try_from(chunk_size).ok().filter(|&size| size > 0)?;
    ArrayValue::create_chunk_list(place_items, chunk_size.min(place_items.len()))
}

/// `array_reverse`.
#[inline(never)]
fn reverse_items(array_view: ArrayView<'_>, keeps_numbers: bool) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    let item_count = place_items.len();
    let turned_items = NewItems::ReversedItems(place_items);
    if !array_view.has_numbers_alone() {
        let key_words = array_view.read_packed_keys()?;
        ArrayValue::create_packed_table(
            item_count,
            |key_index| key_words[item_count - 1 - key_index],
            turned_items,
        )
    } else if !keeps_numbers || array_view.is_list() && item_count == 1 {
        ArrayValue::create_item_list(item_count, turned_items)
    } else if array_view.is_list() {
        ArrayValue::create_turned(place_items)
    } else {
        None
    }
}

/// `array_unique` with no flags.
#[inline(never)]
fn find_unique_items(array_view: ArrayView<'_>) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    if place_items.len() < 2 {
        return None;
    }
    let mut first_places = [0; MOST_COMPARED_ITEMS + 1];
    let found_count = find_first_places(place_items, &mut first_places)?;
    let first_places = &first_places[..found_count];
    if array_view.is_list() {
        ArrayValue::create_picked_list(place_items, first_places)
    } else {
        let key_words = array_view.read_packed_keys()?;
        ArrayValue::create_packed_table(
            found_count,
            |key_index| key_words[usize::from(first_places[key_index])],
            NewItems::PickedItems(place_items, first_places),
        )
    }
}

/// `array_change_key_case`.
#[inline(never)]
fn change_item_keys(array_view: ArrayView<'_>, is_upper: bool) -> Option<ArrayValue> {
    let place_items = array_view.read_whole_items()?;
    let key_words = array_view.read_packed_keys()?;
    let new_items = NewItems::CopiedItems(place_items);
    if is_upper {
        ArrayValue::create_changed_table(key_words, change_word_case::<true>, new_items)
    } else {
        ArrayValue::create_changed_table(key_words, change_word_case::<false>, new_items)
    }
}

/// The word of a packed key with its letters A to Z made a to z, or the
/// other way: the lowest byte, its length, is below them all.
#[inline(always)]
fn change_word_case<const IS_UPPER: bool>(key_word: u64) -> u64 {
    const HIGH_BITS: u64 = 0x8080_8080_8080_8080;
    let first_letter = if IS_UPPER { b'a' } else { b'A' };
    let repeat_byte = |byte_value: u8| u64::from_ne_bytes([byte_value; 8]);
    let low_bits = key_word & !HIGH_BITS;
    // The high bit of each byte from the first letter on, and past the
    // last: none is carried to the next byte.
    let from_first = low_bits + repeat_byte(0x80 - first_letter);
    let past_last = low_bits + repeat_byte(0x7F - (first_letter + 25));
    let letter_bits = from_first & !past_last & !key_word & HIGH_BITS;
    key_word ^ (letter_bits >> 2)
}

#[cfg(test)]
mod tests {
    use super::change_word_case;
    use crate::key_texts::pack_key_bytes;

    #[test]
    fn changes_letters_alone() {
        for byte_value in 0..=u8::MAX {
            let key_bytes = [b'x', byte_value, b'@', byte_value, b'Z'];
            let key_word = pack_key_bytes(&key_bytes);
            let changed_words = [
                (
                    change_word_case::<true>(key_word),
                    key_bytes.to_ascii_uppercase(),
                ),
                (
                    change_word_case::<false>(key_word),
                    key_bytes.to_ascii_lowercase(),
                ),
            ];
            for (changed_word, changed_bytes) in changed_words {
                assert_eq!(changed_word, pack_key_bytes(&changed_bytes));
            }
        }
    }
}
