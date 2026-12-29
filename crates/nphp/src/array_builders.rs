//! PHP's functions that build an array of others, and those that change
//! the array a variable has (epic 21, story 2), with PHP's conversions,
//! warnings and errors: `array_functions.rs` calls them, for both modes.
//! What they do to an array's places is in `array_edits.rs`.

use crate::array_blocks::{ArrayFailure, ArrayKey, ArrayValue, ArrayView, ElementRun};
use crate::array_functions::{
    ArrayCall, GivenItem, create_key_item, create_whole, fail_memory, find_function_item,
};
use crate::array_items::{ItemValue, allocate_bytes, create_text_key, release_bytes};
use crate::own_arguments::ArgumentReader;
use crate::php_messages::{ArrayNotice, NoticeList, ValueNotice};
use crate::value_rules::*;
use crate::value_sorts::{TEXT_SORT, compare_sorted, sort_values};

/// PHP's `HT_MAX_SIZE`: the most elements `array_pad` makes an array of.
const MOST_PADDED_COUNT: i64 = 0x4000_0000;
/// The most values `array_fill` gives: PHP counts them in 31 bits.
const MOST_FILLED_COUNT: i64 = i32::MAX as i64;
/// The longest key that changes its letters with no memory asked for.
const SHORT_KEY_SIZE: usize = 128;

type BuildResult<GivenValue> = Result<GivenValue, FunctionFailure<'static>>;
/// Gives a copy of a value of a call, for an array to have; `None` past a
/// memory limit.
pub type CopyItem<'call> = &'call dyn Fn(u32) -> Option<ItemValue>;

/// A call of one of these functions.
struct BuildCall<'call, ReadArgument> {
    reader: &'call ArgumentReader<'call, ReadArgument>,
    copy_item: CopyItem<'call>,
}

/// The arrays a walk of arrays inside arrays is in, which PHP marks.
struct WalkedArray<'outer> {
    block_address: u64,
    outer_array: Option<&'outer WalkedArray<'outer>>,
}

impl WalkedArray<'_> {
    fn is_inside(walked_array: Option<&WalkedArray<'_>>, array_view: ArrayView<'_>) -> bool {
        core::iter::successors(walked_array, |walked_array| walked_array.outer_array)
            .any(|walked_array| walked_array.block_address == array_view.find_address())
    }
}

/// The error of an array that can't get another element.
#[cold]
fn fail_array(array_failure: ArrayFailure) -> FunctionFailure<'static> {
    match array_failure {
        ArrayFailure::MemoryShortage => fail_memory(),
        ArrayFailure::NextKeyTaken => {
            FunctionFailure::OperationFailed(OperationFailure::NextKeyTaken)
        }
    }
}

fn give_array(array_result: Result<ArrayValue, ArrayFailure>) -> GivenItem {
    array_result
        .map(ItemValue::create_array)
        .map_err(fail_array)
}

/// The array, once it is built of elements that may be references.
fn give_built(array_value: ArrayValue) -> GivenItem {
    Ok(ItemValue::create_array(array_value))
}

/// A value of a function's own, as the key it is: what is no whole number
/// is made a string first.
fn find_value_key<'text>(
    value_view: ValueView<'text>,
    value_buffer: &'text mut ValueBuffer,
    notice_list: &NoticeList,
) -> ArrayKey<'text> {
    match value_view {
        ValueView::IntegerNumber(key_number) => ArrayKey::WholeNumber(key_number),
        _ => find_text_key(format_value(value_view, value_buffer, notice_list)),
    }
}

/// An array to put `room_count` elements in whose keys are the values of
/// another one's: a table at once when the first is a string.
fn create_keyed(keys_view: ArrayView<'_>, room_count: usize) -> BuildResult<ArrayValue> {
    let first_item = keys_view
        .walk_places(0)
        .next()
        .map(|place_index| &keys_view.read_place_items()[place_index]);
    let is_table = first_item.is_some_and(|first_item| match first_item.view_value() {
        ValueView::TextBytes(key_bytes) => matches!(find_text_key(key_bytes), ArrayKey::TextKey(_)),
        _ => false,
    });
    ArrayValue::create_growing(is_table, room_count).map_err(fail_array)
}

fn write_value_key(
    array_value: &mut ArrayValue,
    array_key: ArrayKey<'_>,
    item_value: ItemValue,
) -> BuildResult<()> {
    let key_text = match array_key {
        ArrayKey::TextKey(key_bytes) => Some(create_text_key(key_bytes).ok_or_else(fail_memory)?),
        ArrayKey::WholeNumber(_) => None,
    };
    array_value
        .write_key_item(array_key, key_text.as_ref(), item_value)
        .map_err(fail_array)
}

/// A call of a function that builds an array.
pub fn build_array<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    function_number: i64,
    reader: &ArgumentReader<'_, ReadArgument>,
    copy_item: CopyItem<'_>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let build_call = BuildCall { reader, copy_item };
    match function_number {
        MERGE_FUNCTION | MERGE_DEEP_FUNCTION => {
            build_call.merge_arrays(function_number == MERGE_DEEP_FUNCTION)
        }
        REPLACE_ITEMS_FUNCTION | REPLACE_DEEP_FUNCTION => {
            build_call.replace_items(function_number == REPLACE_DEEP_FUNCTION)
        }
        COMBINE_FUNCTION => build_call.combine_arrays(give_notices),
        FILL_LIST_FUNCTION => build_call.fill_array(),
        FILL_KEYS_FUNCTION => build_call.fill_keys(give_notices),
        PAD_ARRAY_FUNCTION => build_call.pad_array(),
        FLIP_ARRAY_FUNCTION => build_call.flip_array(give_notices),
        SLICE_ARRAY_FUNCTION => build_call.slice_array(),
        CHUNK_ARRAY_FUNCTION => build_call.split_array(),
        REVERSE_ARRAY_FUNCTION => build_call.reverse_array(),
        UNIQUE_VALUES_FUNCTION => build_call.find_unique(give_notices),
        CHANGE_CASE_FUNCTION => build_call.change_key_case(),
        _ => unreachable!("a function that builds an array"),
    }
}

impl<'value, ReadArgument: Fn(u32) -> ValueView<'value>> BuildCall<'_, ReadArgument> {
    fn has_argument(&self, argument_index: u32) -> bool {
        argument_index < self.reader.argument_count
    }

    fn find_flag(&self, argument_index: u32) -> BuildResult<bool> {
        Ok(self.has_argument(argument_index) && self.reader.find_boolean(argument_index)?)
    }

    /// A copy of a value the call was given.
    fn copy_value(&self, argument_index: u32) -> GivenItem {
        (self.copy_item)(argument_index).ok_or_else(fail_memory)
    }

    /// PHP's ValueError for a value: what it says after the parameter.
    #[cold]
    fn refuse_rule(
        &self,
        argument_index: u32,
        rule_text: &'static str,
    ) -> FunctionFailure<'static> {
        FunctionFailure::ArrayCall(ArrayCallFailure::RefusedArgument(
            self.reader.find_spot(argument_index),
            rule_text,
        ))
    }

    fn give_notices(&self, give_notices: &mut dyn FnMut(&NoticeList)) {
        if self.reader.notice_list.has_notices() {
            give_notices(self.reader.notice_list);
        }
    }

    /// How many elements the arrays of the call have, each of which must be
    /// one.
    fn count_given(&self) -> BuildResult<usize> {
        (0..self.reader.argument_count).try_fold(0, |given_count, argument_index| {
            let array_view = self.reader.find_array(argument_index)?;
            Ok(given_count + array_view.count_elements())
        })
    }

    /// `array_merge(...$arrays)` and `array_merge_recursive`.
    fn merge_arrays(&self, is_deep: bool) -> GivenItem {
        let whole_count = self.count_given()?;
        let argument_count = self.reader.argument_count;
        if argument_count == 0 {
            return give_built(ArrayValue::create_empty());
        }
        let first_view = self.reader.find_array(0)?;
        if argument_count == 2 {
            let second_view = self.reader.find_array(1)?;
            let whole_view = if first_view.count_elements() == 0 {
                Some(second_view)
            } else {
                (second_view.count_elements() == 0).then_some(first_view)
            };
            if let Some(whole_view) = whole_view.filter(|whole_view| whole_view.merges_whole()) {
                return give_built(whole_view.share_array());
            }
        }
        // PHP makes a table where the first array is one, or is the empty
        // array itself.
        let is_table = !first_view.is_list() || first_view.is_new_empty();
        let mut later_count = whole_count - first_view.count_elements();
        let mut merged_array =
            if is_table && !first_view.merges_whole() || first_view.is_new_empty() {
                ArrayValue::create_growing(is_table, whole_count).map_err(fail_array)?
            } else {
                ArrayValue::create_empty()
            };
        merged_array
            .add_spread(first_view, later_count)
            .map_err(fail_array)?;
        for argument_index in 1..argument_count {
            let other_view = self.reader.find_array(argument_index)?;
            later_count -= other_view.count_elements();
            if is_deep {
                merge_deeply(&mut merged_array, other_view, None)?;
            } else {
                merged_array
                    .add_spread(other_view, later_count)
                    .map_err(fail_array)?;
            }
        }
        // PHP's is always a new array.
        merged_array.split_unequal_copy().map_err(fail_array)?;
        give_built(merged_array)
    }

    /// `array_replace($array, ...$replacements)` and
    /// `array_replace_recursive`.
    fn replace_items(&self, is_deep: bool) -> GivenItem {
        self.count_given()?;
        let mut new_array = self.reader.find_array(0)?.share_array();
        new_array.renew_old_empty().map_err(fail_array)?;
        for argument_index in 1..self.reader.argument_count {
            let other_view = self.reader.find_array(argument_index)?;
            if is_deep {
                replace_deeply(&mut new_array, other_view, None)?;
            } else {
                new_array
                    .add_places(other_view, other_view.walk_places(0), true)
                    .map_err(fail_array)?;
            }
        }
        new_array.split_unequal_copy().map_err(fail_array)?;
        give_built(new_array)
    }

    /// `array_combine($keys, $values)`.
    fn combine_arrays(&self, give_notices: &mut dyn FnMut(&NoticeList)) -> GivenItem {
        let keys_view = self.reader.find_array(0)?;
        let values_view = self.reader.find_array(1)?;
        let element_count = keys_view.count_elements();
        if element_count != values_view.count_elements() {
            return Err(self.refuse_rule(
                0,
                "and argument #2 ($values) must have the same number of elements",
            ));
        }
        let mut new_array = create_keyed(keys_view, element_count)?;
        for (key_place, value_place) in keys_view.walk_places(0).zip(values_view.walk_places(0)) {
            let mut value_buffer = ValueBuffer::default();
            let key_view = keys_view.read_place_items()[key_place].view_value();
            let array_key = find_value_key(key_view, &mut value_buffer, self.reader.notice_list);
            self.give_notices(give_notices);
            let item_value = values_view.read_place_items()[value_place].copy_item();
            write_value_key(&mut new_array, array_key, item_value)?;
        }
        give_built(new_array)
    }

    /// `array_fill($start_index, $count, $value)`.
    fn fill_array(&self) -> GivenItem {
        let first_key = self.reader.find_integer(0, "int")?;
        let item_count = self.reader.find_integer(1, "int")?;
        if item_count < 0 {
            return Err(self.reader.refuse_value(1, "be greater than or equal to 0"));
        }
        if item_count == 0 {
            return give_built(ArrayValue::create_empty());
        }
        if item_count > MOST_FILLED_COUNT {
            return Err(self.refuse_rule(1, "is too large"));
        }
        if first_key > i64::MAX - item_count + 1 {
            return Err(fail_array(ArrayFailure::NextKeyTaken));
        }
        give_array(ArrayValue::create_repeated(
            first_key,
            item_count as usize,
            self.copy_value(2)?,
        ))
    }

    /// `array_fill_keys($keys, $value)`.
    fn fill_keys(&self, give_notices: &mut dyn FnMut(&NoticeList)) -> GivenItem {
        let keys_view = self.reader.find_array(0)?;
        let item_value = self.copy_value(1)?;
        let mut new_array = create_keyed(keys_view, keys_view.count_elements())?;
        for key_place in keys_view.walk_places(0) {
            let mut value_buffer = ValueBuffer::default();
            let key_view = keys_view.read_place_items()[key_place].view_value();
            let array_key = find_value_key(key_view, &mut value_buffer, self.reader.notice_list);
            self.give_notices(give_notices);
            write_value_key(&mut new_array, array_key, item_value.clone())?;
        }
        give_built(new_array)
    }

    /// `array_pad($array, $length, $value)`.
    fn pad_array(&self) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let wanted_count = self.reader.find_integer(1, "int")?;
        if !(-MOST_PADDED_COUNT..=MOST_PADDED_COUNT).contains(&wanted_count) {
            return Err(self
                .reader
                .refuse_value(1, "not exceed the maximum allowed array size"));
        }
        let whole_count = wanted_count.unsigned_abs() as usize;
        let Some(added_count) = whole_count
            .checked_sub(array_view.count_elements())
            .filter(|&added_count| added_count > 0)
        else {
            return give_built(array_view.share_array());
        };
        let is_front = wanted_count < 0;
        let is_table = !is_front && array_view.starts_with_text();
        let mut new_array =
            ArrayValue::create_growing(is_table, whole_count).map_err(fail_array)?;
        let item_value = self.copy_value(2)?;
        let add_padding = |new_array: &mut ArrayValue| {
            (0..added_count).try_for_each(|_| new_array.append_item(item_value.clone()))
        };
        if is_front {
            add_padding(&mut new_array).map_err(fail_array)?;
        }
        for place_index in array_view.walk_places(0) {
            // As it is: a reference nothing else uses stays one.
            let item_value = array_view.read_place_items()[place_index].clone();
            new_array
                .add_place((array_view, place_index), false, item_value)
                .map_err(fail_array)?;
        }
        if !is_front {
            add_padding(&mut new_array).map_err(fail_array)?;
        }
        give_built(new_array)
    }

    /// `array_flip($array)`.
    fn flip_array(&self, give_notices: &mut dyn FnMut(&NoticeList)) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let mut new_array = create_keyed(array_view, array_view.count_elements())?;
        for place_index in array_view.walk_places(0) {
            let array_key = match array_view.read_place_items()[place_index].view_value() {
                ValueView::IntegerNumber(key_number) => ArrayKey::WholeNumber(key_number),
                ValueView::TextBytes(key_bytes) => find_text_key(key_bytes),
                _ => {
                    self.reader
                        .notice_list
                        .add_notice(ValueNotice::ArrayCall(ArrayNotice::UnflippedValue));
                    self.give_notices(give_notices);
                    continue;
                }
            };
            let key_item = create_key_item(array_view, place_index)?;
            write_value_key(&mut new_array, array_key, key_item)?;
        }
        give_built(new_array)
    }

    /// `array_slice($array, $offset, $length, $preserve_keys)`.
    fn slice_array(&self) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let offset = self.reader.find_integer(1, "int")?;
        let length = if self.has_argument(2) {
            self.reader.find_optional_integer(2)?
        } else {
            None
        };
        let keeps_numbers = self.find_flag(3)?;
        let element_run = ElementRun::create_run(array_view.count_elements(), offset, length);
        let first_place = array_view
            .find_element_place(element_run.first_element)
            .filter(|_| element_run.element_count > 0);
        let Some(first_place) = first_place else {
            return give_built(ArrayValue::create_empty());
        };
        let is_table = array_view.find_place_text(first_place).is_some();
        let mut new_array =
            ArrayValue::create_growing(is_table, element_run.element_count).map_err(fail_array)?;
        let taken_places = array_view
            .walk_places(first_place)
            .take(element_run.element_count);
        new_array
            .add_places(array_view, taken_places, keeps_numbers)
            .map_err(fail_array)?;
        give_built(new_array)
    }

    /// `array_chunk($array, $length, $preserve_keys)`.
    fn split_array(&self) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let chunk_size = self.reader.find_integer(1, "int")?;
        let keeps_keys = self.find_flag(2)?;
        if chunk_size < 1 {
            return Err(self.reader.refuse_value(1, "be greater than 0"));
        }
        let element_count = array_view.count_elements();
        if element_count == 0 {
            return give_built(ArrayValue::create_empty());
        }
        let chunk_size = (chunk_size as u64).min(element_count as u64) as usize;
        let chunk_count = element_count.div_ceil(chunk_size);
        let mut chunk_list = ArrayValue::create_growing(false, chunk_count).map_err(fail_array)?;
        let mut later_places = array_view.walk_places(0).peekable();
        while let Some(&first_place) = later_places.peek() {
            let is_table = keeps_keys && array_view.find_place_text(first_place).is_some();
            let mut new_chunk =
                ArrayValue::create_growing(is_table, chunk_size).map_err(fail_array)?;
            for place_index in later_places.by_ref().take(chunk_size) {
                let item_value = array_view.read_place_items()[place_index].copy_item();
                if keeps_keys {
                    new_chunk.add_place((array_view, place_index), true, item_value)
                } else {
                    new_chunk.append_element(item_value)
                }
                .map_err(fail_array)?;
            }
            chunk_list
                .append_item(ItemValue::create_array(new_chunk))
                .map_err(fail_array)?;
        }
        give_built(chunk_list)
    }

    /// `array_reverse($array, $preserve_keys)`.
    fn reverse_array(&self) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let keeps_numbers = self.find_flag(1)?;
        let element_count = array_view.count_elements();
        let find_last = || {
            (0..array_view.count_places())
                .rev()
                .find(|&place_index| array_view.find_place_value(place_index).is_some())
        };
        // Keys that go down are a table's, but for one alone.
        let is_table = element_count > 1 && array_view.is_list() && keeps_numbers
            || find_last()
                .is_some_and(|last_place| array_view.find_place_text(last_place).is_some());
        let mut new_array =
            ArrayValue::create_growing(is_table, element_count).map_err(fail_array)?;
        let place_items = (0..array_view.count_places())
            .rev()
            .filter(|&place_index| array_view.find_place_value(place_index).is_some());
        new_array
            .add_places(array_view, place_items, keeps_numbers)
            .map_err(fail_array)?;
        give_built(new_array)
    }

    /// `array_unique($array, $flags)`.
    fn find_unique(&self, give_notices: &mut dyn FnMut(&NoticeList)) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let sort_flags = if self.has_argument(1) {
            self.reader.find_integer(1, "int")?
        } else {
            TEXT_SORT
        };
        if array_view.count_elements() <= 1 {
            return give_built(array_view.share_array());
        }
        if sort_flags != TEXT_SORT {
            return self.sort_unique(array_view, sort_flags, give_notices);
        }
        let mut seen_texts = ArrayValue::create_empty();
        let mut new_array = ArrayValue::create_empty();
        for place_index in array_view.walk_places(0) {
            let item_value = &array_view.read_place_items()[place_index];
            let mut value_buffer = ValueBuffer::default();
            let item_text = format_value(
                item_value.view_value(),
                &mut value_buffer,
                self.reader.notice_list,
            );
            let text_key = ArrayKey::TextKey(item_text);
            if seen_texts.find_view().find_key_place(text_key).is_none() {
                let key_text = create_text_key(item_text).ok_or_else(fail_memory)?;
                seen_texts
                    .insert_item(text_key, Some(key_text), ItemValue::NULL_VALUE)
                    .and_then(|_| {
                        new_array.add_place((array_view, place_index), true, item_value.copy_item())
                    })
                    .map_err(fail_array)?;
            }
            self.give_notices(give_notices);
        }
        give_built(new_array)
    }

    /// `array_unique` with flags of its own: the values are sorted, and of
    /// those that are equal then only the first of the array stays.
    fn sort_unique(
        &self,
        array_view: ArrayView<'_>,
        sort_flags: i64,
        give_notices: &mut dyn FnMut(&NoticeList),
    ) -> GivenItem {
        let mut new_array = array_view.share_array();
        new_array.leave_end().map_err(fail_array)?;
        let place_items = array_view.read_place_items();
        let mut compare_places = |first_place: u32, second_place: u32| {
            let value_order = compare_sorted(
                sort_flags,
                place_items[first_place as usize].view_value(),
                place_items[second_place as usize].view_value(),
                self.reader.notice_list,
            );
            self.give_notices(give_notices);
            value_order
        };
        let mut sorted_places = PlaceList::create_list(array_view.count_elements())?;
        for (sorted_place, place_index) in sorted_places
            .find_places()
            .iter_mut()
            .zip(array_view.walk_places(0))
        {
            *sorted_place = place_index as u32;
        }
        let sorted_places = sorted_places.find_places();
        sort_values(sorted_places, &mut |first_place, second_place| {
            compare_places(first_place, second_place) > 0
        });
        let mut last_kept = sorted_places[0];
        for &sorted_place in &sorted_places[1..] {
            if compare_places(last_kept, sorted_place) != 0 {
                last_kept = sorted_place;
                continue;
            }
            let removed_place = last_kept.max(sorted_place);
            last_kept = last_kept.min(sorted_place);
            new_array
                .remove_item(array_view.find_place_key(removed_place as usize))
                .map_err(fail_array)?;
        }
        new_array.split_unequal_copy().map_err(fail_array)?;
        give_built(new_array)
    }

    /// `array_change_key_case($array, $case)`.
    fn change_key_case(&self) -> GivenItem {
        let array_view = self.reader.find_array(0)?;
        let is_upper = self.has_argument(1) && self.reader.find_integer(1, "int")? != 0;
        let mut new_array =
            ArrayValue::create_growing(array_view.starts_with_text(), array_view.count_elements())
                .map_err(fail_array)?;
        for place_index in array_view.walk_places(0) {
            let item_value = array_view.read_place_items()[place_index].copy_item();
            let is_changed = |key_byte: &u8| {
                if is_upper {
                    key_byte.is_ascii_lowercase()
                } else {
                    key_byte.is_ascii_uppercase()
                }
            };
            match array_view.find_place_key(place_index) {
                ArrayKey::TextKey(key_bytes) if key_bytes.iter().any(is_changed) => {
                    let mut change_bytes = |new_bytes: &mut [u8]| {
                        new_bytes.copy_from_slice(key_bytes);
                        if is_upper {
                            new_bytes.make_ascii_uppercase();
                        } else {
                            new_bytes.make_ascii_lowercase();
                        }
                        write_value_key(
                            &mut new_array,
                            ArrayKey::TextKey(new_bytes),
                            item_value.clone(),
                        )
                    };
                    if key_bytes.len() <= SHORT_KEY_SIZE {
                        change_bytes(&mut [0; SHORT_KEY_SIZE][..key_bytes.len()])?;
                    } else {
                        let mut long_bytes = ByteBlock::create_block(key_bytes.len())?;
                        change_bytes(long_bytes.find_bytes())?;
                    }
                }
                _ => new_array
                    .add_place((array_view, place_index), true, item_value)
                    .map_err(fail_array)?,
            }
        }
        give_built(new_array)
    }
}

/// Memory for a call alone, let go of when it is done.
struct ByteBlock {
    block_address: *mut u8,
    byte_count: usize,
}

impl ByteBlock {
    /// At least one byte, each 0.
    fn create_block(byte_count: usize) -> BuildResult<ByteBlock> {
        let block_address = allocate_bytes(byte_count);
        if block_address.is_null() {
            return Err(fail_memory());
        }
        // Safety: the memory just given.
        unsafe { block_address.write_bytes(0, byte_count) };
        Ok(ByteBlock {
            block_address,
            byte_count,
        })
    }

    fn find_bytes(&mut self) -> &mut [u8] {
        // Safety: the block's memory, which was written.
        unsafe { core::slice::from_raw_parts_mut(self.block_address, self.byte_count) }
    }
}

impl Drop for ByteBlock {
    fn drop(&mut self) {
        // Safety: the memory [`Self::create_block`] asked for.
        unsafe { release_bytes(self.block_address, self.byte_count) };
    }
}

/// The places of an array, to sort.
struct PlaceList(ByteBlock);

impl PlaceList {
    fn create_list(place_count: usize) -> BuildResult<PlaceList> {
        ByteBlock::create_block(place_count * size_of::<u32>()).map(PlaceList)
    }

    fn find_places(&mut self) -> &mut [u32] {
        // Safety: memory for as many numbers, each written; what is asked
        // for is aligned for any value.
        unsafe {
            core::slice::from_raw_parts_mut(
                self.0.block_address as *mut u32,
                self.0.byte_count / size_of::<u32>(),
            )
        }
    }
}

/// `array_merge_recursive`: adds the elements of another array. Where both
/// have a string key, its values go into one array.
fn merge_deeply(
    merged_array: &mut ArrayValue,
    other_view: ArrayView<'_>,
    walked_array: Option<&WalkedArray<'_>>,
) -> BuildResult<()> {
    for place_index in other_view.walk_places(0) {
        let other_item = &other_view.read_place_items()[place_index];
        let array_key = other_view.find_place_key(place_index);
        let own_place = match array_key {
            ArrayKey::TextKey(_) => merged_array.find_own_place(array_key).map_err(fail_array)?,
            ArrayKey::WholeNumber(_) => None,
        };
        let Some(own_place) = own_place else {
            merged_array
                .add_place((other_view, place_index), false, other_item.copy_item())
                .map_err(fail_array)?;
            continue;
        };
        let held_address = match merged_array.find_place_mut(own_place).view_value() {
            ValueView::ArrayItems(held_view) => {
                if WalkedArray::is_inside(walked_array, held_view) {
                    return Err(FunctionFailure::ArrayCall(ArrayCallFailure::FoundRecursion));
                }
                Some(held_view.find_address())
            }
            _ => None,
        };
        let (held_item, was_reference) = merged_array.take_element(own_place);
        let mut inner_array = match held_item.take_array() {
            Ok(inner_array) => inner_array,
            // PHP makes an array of the value itself: of `null` an empty
            // one, to which it adds the `null` when that was no reference.
            Err(held_item) if was_reference && held_item.view_value() == ValueView::NullValue => {
                ArrayValue::create_empty()
            }
            Err(held_item) => {
                let mut new_list = ArrayValue::create_empty();
                new_list.append_item(held_item).map_err(fail_array)?;
                new_list
            }
        };
        match other_item.view_value() {
            ValueView::ArrayItems(inner_view) => {
                let inner_walk = held_address.map(|block_address| WalkedArray {
                    block_address,
                    outer_array: walked_array,
                });
                merge_deeply(
                    &mut inner_array,
                    inner_view,
                    inner_walk.as_ref().or(walked_array),
                )?;
            }
            _ => inner_array
                .append_item(other_item.see_through().clone())
                .map_err(fail_array)?,
        }
        *merged_array.find_place_mut(own_place) = ItemValue::create_array(inner_array);
    }
    Ok(())
}

/// `array_replace_recursive`: writes the elements of another array over
/// those of their keys; where both are arrays, the same inside them.
fn replace_deeply(
    new_array: &mut ArrayValue,
    other_view: ArrayView<'_>,
    walked_array: Option<&WalkedArray<'_>>,
) -> BuildResult<()> {
    for place_index in other_view.walk_places(0) {
        let other_item = &other_view.read_place_items()[place_index];
        let array_key = other_view.find_place_key(place_index);
        let own_place = match other_item.view_value() {
            ValueView::ArrayItems(_) => new_array.find_view().find_key_place(array_key),
            _ => None,
        };
        let own_item =
            own_place.map(|own_place| &new_array.find_view().read_place_items()[own_place]);
        let (Some(own_place), Some(own_item), ValueView::ArrayItems(inner_view)) =
            (own_place, own_item, other_item.view_value())
        else {
            new_array
                .add_place((other_view, place_index), true, other_item.copy_item())
                .map_err(fail_array)?;
            continue;
        };
        let ValueView::ArrayItems(own_view) = own_item.view_value() else {
            new_array
                .add_place((other_view, place_index), true, other_item.copy_item())
                .map_err(fail_array)?;
            continue;
        };
        let has_same_reference = match (own_item.view_reference(), other_item.view_reference()) {
            (Some(own_value), Some(other_value)) => {
                own_value.is_same_reference(other_value) && own_value.count_uses() % 2 != 0
            }
            _ => false,
        };
        if has_same_reference
            || WalkedArray::is_inside(walked_array, own_view)
            || WalkedArray::is_inside(walked_array, inner_view)
        {
            return Err(FunctionFailure::ArrayCall(ArrayCallFailure::FoundRecursion));
        }
        new_array.make_own().map_err(fail_array)?;
        let Ok(mut inner_array) = new_array.take_element(own_place).0.take_array() else {
            unreachable!("the element was an array");
        };
        // PHP marks the copy, not the array it shares with others.
        inner_array.make_own().map_err(fail_array)?;
        let own_walk = WalkedArray {
            block_address: inner_array.find_view().find_address(),
            outer_array: walked_array,
        };
        let inner_walk = WalkedArray {
            block_address: inner_view.find_address(),
            outer_array: Some(&own_walk),
        };
        replace_deeply(&mut inner_array, inner_view, Some(&inner_walk))?;
        *new_array.find_place_mut(own_place) = ItemValue::create_array(inner_array);
    }
    Ok(())
}

/// A call of a function that changes the array a variable has: the values
/// after the first are read as those of any function, and `changed_array`
/// is the variable's own, or the type it has instead. `wants_result`:
/// whether anything looks at what the function gives.
pub fn change_array<'value>(
    array_call: ArrayCall,
    changed_array: Result<&mut ArrayValue, &'static str>,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
    copy_item: CopyItem<'_>,
    wants_result: bool,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let notice_list = NoticeList::default();
    let own_function = find_function_item(array_call.function_number);
    own_function.check_count(array_call.argument_count)?;
    let argument_reader = ArgumentReader {
        own_function,
        argument_count: array_call.argument_count,
        is_strict: array_call.is_strict,
        read_argument,
        notice_list: &notice_list,
    };
    let changed_array = changed_array.map_err(|type_name| {
        FunctionFailure::WrongType(argument_reader.find_spot(0), "array", type_name)
    })?;
    let given_item = run_array_change(
        array_call,
        changed_array,
        &argument_reader,
        copy_item,
        wants_result,
    );
    if notice_list.has_notices() {
        give_notices(&notice_list);
    }
    given_item
}

/// The values of `...$values` as they are before the array changes: one of
/// them may be a reference to that array. `None` without memory.
#[cold]
#[inline(never)]
pub fn settle_listed(listed_array: &mut ArrayValue) -> Option<()> {
    let listed_view = listed_array.find_view();
    if !listed_view.has_references() {
        return Some(());
    }
    let mut settled_array = ArrayValue::create_growing(false, listed_view.count_elements()).ok()?;
    for listed_item in listed_view.read_place_items() {
        settled_array
            .append_item(listed_item.see_through().clone())
            .ok()?;
    }
    *listed_array = settled_array;
    Some(())
}

/// For `array_push($array, ...$values)` with a string among the keys of
/// `$values`: PHP takes it for a parameter's name.
pub const LISTED_NAME_FAILURE: FunctionFailure<'static> =
    FunctionFailure::MissingForm("an argument given by its name (a string key)");

/// A call of one of them with a copy of an array, by `call_user_func`:
/// PHP warns, and nothing sees what changes.
#[cold]
#[inline(never)]
pub fn change_copy<'value>(
    array_call: ArrayCall,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
    copy_item: CopyItem<'_>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let notice_list = NoticeList::default();
    let OperationFailure::ValueByReference(argument_spot) =
        refuse_plain_value(array_call.function_number)
    else {
        unreachable!("the error of a value given by reference")
    };
    notice_list.add_notice(ValueNotice::ArrayCall(ArrayNotice::GivenCopy(
        argument_spot,
    )));
    give_notices(&notice_list);
    let mut copied_item = copy_item(0).ok_or_else(fail_memory)?;
    let changed_array = match copied_item.find_array_mut() {
        Some(changed_array) => Ok(changed_array),
        None => Err(find_given_name(read_argument(0))),
    };
    change_array(
        array_call,
        changed_array,
        read_argument,
        copy_item,
        true,
        give_notices,
    )
}

fn run_array_change<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    array_call: ArrayCall,
    changed_array: &mut ArrayValue,
    reader: &ArgumentReader<'_, ReadArgument>,
    copy_item: CopyItem<'_>,
    wants_result: bool,
) -> GivenItem {
    let copy_value = |argument_index: u32| copy_item(argument_index).ok_or_else(fail_memory);
    let count_changed = |changed_array: &ArrayValue| {
        Ok(create_whole(
            changed_array.find_view().count_elements() as i64
        ))
    };
    match array_call.function_number {
        PUSH_VALUES_FUNCTION => {
            for argument_index in 1..array_call.argument_count {
                changed_array
                    .append_item(copy_value(argument_index)?)
                    .map_err(fail_array)?;
            }
            count_changed(changed_array)
        }
        POP_VALUE_FUNCTION | SHIFT_VALUE_FUNCTION => {
            let taken_item = if array_call.function_number == POP_VALUE_FUNCTION {
                changed_array.take_last()
            } else {
                changed_array.take_first()
            };
            taken_item
                .map(|taken_item| taken_item.unwrap_or(ItemValue::NULL_VALUE))
                .map_err(fail_array)
        }
        UNSHIFT_VALUES_FUNCTION => {
            let new_count = array_call.argument_count as usize - 1;
            changed_array
                .add_front(new_count, |value_index| copy_item(value_index as u32 + 1))
                .map_err(fail_array)?;
            count_changed(changed_array)
        }
        SPLICE_ARRAY_FUNCTION => {
            let offset = reader.find_integer(1, "int")?;
            let length = if array_call.argument_count > 2 {
                reader.find_optional_integer(2)?
            } else {
                None
            };
            let element_count = changed_array.find_view().count_elements();
            let element_run = ElementRun::create_run(element_count, offset, length);
            let new_item = if array_call.argument_count > 3 {
                copy_value(3)?
            } else {
                ItemValue::NULL_VALUE
            };
            let removed_array = match new_item.view_value() {
                ValueView::NullValue => {
                    changed_array.replace_run(element_run, (0, core::iter::empty()), wants_result)
                }
                ValueView::ArrayItems(new_view) => {
                    let new_places = new_view.walk_places(0);
                    let new_items = new_places
                        .map(|place_index| new_view.read_place_items()[place_index].clone());
                    changed_array.replace_run(
                        element_run,
                        (new_view.count_elements(), new_items),
                        wants_result,
                    )
                }
                _ => changed_array.replace_run(
                    element_run,
                    (1, core::iter::once(new_item.clone())),
                    wants_result,
                ),
            };
            give_array(
                removed_array
                    .map(|removed_array| removed_array.unwrap_or_else(ArrayValue::create_empty)),
            )
        }
        _ => unreachable!("a function that changes an array"),
    }
}
