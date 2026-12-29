//! Arrays PHP's functions make of the elements of others (epic 21,
//! story 2), written place by place with nothing asked about each: whole
//! runs of values, and keys that are all of one kind. What isn't such an
//! array gives `None`, with nothing done but the spare block looked at
//! ([`ItemValue::take_spare_item`]), and `array_edits.rs` makes it.
//!
//! A table of a few keys that are known to differ is left with no index
//! ([`UNMADE_INDEX`]): most of these arrays are read a few times and let go
//! of.

use super::array_fillers::{copy_key_words, has_apart_words, has_rising_words, has_unlike_words};
use super::*;
use crate::array_items::{FIRST_BLOCK_MARK, INTEGER_MARK, MARK_OFFSET};
use crate::item_scans::{
    FEWEST_WIDE_PLACES, copy_items_over, copy_marked_items, find_most_mark, move_item_bytes,
    write_run_over,
};
use crate::value_rules::float_power::has_fused_path;
use core::arch::x86_64::*;
use core::mem::MaybeUninit;

/// The most values [`find_first_places`] takes: one byte holds a place.
pub const MOST_COMPARED_ITEMS: usize = 255;
/// How many positions it has, a power of two: twice as many at least.
const PLACE_TABLE_SIZE: usize = 512;

/// The values a new array gets, none of which is a reference.
#[derive(Clone, Copy)]
pub enum NewItems<'item> {
    /// A copy of each of these.
    CopiedItems(&'item [ItemValue]),
    /// The last of these first.
    ReversedItems(&'item [ItemValue]),
    /// Those at some places of these.
    PickedItems(&'item [ItemValue], &'item [u8]),
    /// One value again and again.
    RepeatedItem(&'item ItemValue),
    /// 0, 1, 2 and so on.
    PlaceNumbers,
}

/// The values the block of a new array still has, of the one whose block it
/// is ([`ArrayValue::open_given`]): what writes the new ones lets go of
/// them, or [`Self::release_all`] does, before anything else is done.
#[must_use]
pub struct HeldItems {
    pub(super) held_count: usize,
    /// The value the old array was.
    pub(super) spare_item: Option<&'static mut ItemValue>,
}

impl HeldItems {
    /// Lets go of the values of some places, which have none then.
    ///
    /// # Safety
    /// They are the caller's, and among those that are held.
    pub(crate) unsafe fn release_places(&mut self, first_place: *mut ItemValue, count: usize) {
        // Safety: the caller's promise.
        let place_items = unsafe { core::slice::from_raw_parts_mut(first_place, count) };
        for held_item in place_items {
            if !held_item.is_block() {
                continue;
            }
            let held_item = core::mem::replace(held_item, ItemValue::NO_VALUE);
            // What the new array is made of may be in an array this one
            // had: that is kept until the new one takes its place.
            if held_item.view_array().is_some()
                && let Some(spare_item) = &mut self.spare_item
            {
                if spare_item.view_array().is_none() {
                    spare_item.write_over(ItemValue::create_array(ArrayValue::create_empty()));
                }
                if let Some(kept_list) = spare_item.find_array_mut() {
                    // Past the memory limit, which ends the script, it is
                    // not let go of.
                    let kept_item = core::mem::ManuallyDrop::new(held_item);
                    let _ = kept_list
                        .append_item(ItemValue::clone(&kept_item))
                        .map(|()| {
                            drop(core::mem::ManuallyDrop::into_inner(kept_item));
                        });
                }
            }
        }
    }

    /// Lets go of those from one place on.
    ///
    /// # Safety
    /// `item_start` is the first place of the block.
    #[inline(always)]
    unsafe fn release_rest(&mut self, item_start: *mut ItemValue, first_place: usize) {
        // Safety: the caller's promise; nothing reads them after.
        unsafe {
            let place_start = item_start.add(first_place);
            let place_count = self.held_count - first_place;
            match find_most_mark(core::slice::from_raw_parts(place_start, place_count)) {
                ..FIRST_BLOCK_MARK => {}
                FIRST_BLOCK_MARK => release_text_items(place_start, place_count),
                _ => self.release_places(place_start, place_count),
            }
        }
    }

    /// Lets go of all.
    ///
    /// # Safety
    /// As [`Self::release_rest`]'s.
    #[inline(always)]
    unsafe fn release_all(mut self, item_start: *mut ItemValue) {
        if self.held_count != 0 {
            // Safety: the caller's promise.
            unsafe { self.release_rest(item_start, 0) };
        }
    }
}

/// The form PHP's array has for some whole numbers as its keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NumberForm {
    /// 0, 1, 2 and so on: a list.
    PlainList,
    /// A list with places that hold nothing.
    HoledList,
    PlainTable,
}

impl NewItems<'_> {
    /// Writes the first `item_count` of them where there are none.
    ///
    /// # Safety
    /// The places are the caller's to write, and there are as many values.
    #[inline(always)]
    unsafe fn write_items(self, item_count: usize, first_place: *mut ItemValue) {
        // Safety: the caller's promise; a value is its bytes, with one use
        // more of its block when it has one.
        unsafe {
            match self {
                NewItems::CopiedItems(place_items) => {
                    let place_items = place_items.get_unchecked(..item_count);
                    if copy_marked_items(place_items, first_place) {
                        count_block_uses(place_items);
                    }
                }
                NewItems::ReversedItems(place_items) => {
                    let place_items = place_items.get_unchecked(place_items.len() - item_count..);
                    for (place_index, item_value) in place_items.iter().rev().enumerate() {
                        copy_item_bytes(
                            core::slice::from_ref(item_value),
                            first_place.add(place_index),
                        );
                    }
                    count_item_uses(place_items);
                }
                NewItems::PickedItems(place_items, picked_places) => {
                    for place_index in 0..item_count {
                        let picked_place = usize::from(*picked_places.get_unchecked(place_index));
                        copy_new_item(
                            place_items.get_unchecked(picked_place),
                            first_place.add(place_index),
                        );
                    }
                }
                NewItems::RepeatedItem(item_value) => {
                    let one_item = core::slice::from_ref(item_value);
                    for place_index in 0..item_count {
                        copy_item_bytes(one_item, first_place.add(place_index));
                    }
                    if item_value.is_block() && !item_value.count_text_uses(item_count as i32) {
                        for _ in 0..item_count {
                            item_value.count_use();
                        }
                    }
                }
                NewItems::PlaceNumbers => {
                    for place_index in 0..item_count {
                        first_place
                            .add(place_index)
                            .write(ItemValue::create_integer(place_index as i64));
                    }
                }
            }
        }
    }

    /// [`Self::write_items`] over the values a block still has, at its
    /// first places: in one pass when those are as many.
    ///
    /// # Safety
    /// As its own; `item_start` is the first place of the block.
    #[inline(always)]
    unsafe fn write_over(
        self,
        item_count: usize,
        item_start: *mut ItemValue,
        mut held_items: HeldItems,
    ) {
        // Safety: the caller's promise; the processor has AVX2 where that
        // is asked for.
        unsafe {
            if item_count < FEWEST_WIDE_PLACES
                || held_items.held_count < item_count
                || !has_fused_path()
            {
                held_items.release_all(item_start);
                return self.write_items(item_count, item_start);
            }
            match self {
                NewItems::CopiedItems(place_items) => {
                    let place_items = place_items.get_unchecked(..item_count);
                    if copy_items_over(place_items, item_start, &mut held_items) >= FIRST_BLOCK_MARK
                    {
                        count_block_uses(place_items);
                    }
                }
                NewItems::RepeatedItem(item_value) if !item_value.is_block() => {
                    write_run_over((item_value, 0), item_count, item_start, &mut held_items);
                }
                NewItems::PlaceNumbers => {
                    let first_number = ItemValue::create_integer(0);
                    write_run_over((&first_number, 1), item_count, item_start, &mut held_items);
                }
                _ => {
                    held_items.release_all(item_start);
                    return self.write_items(item_count, item_start);
                }
            }
            if held_items.held_count != item_count {
                held_items.release_rest(item_start, item_count);
            }
        }
    }

    fn create_item(self, item_index: usize) -> ItemValue {
        match self {
            NewItems::CopiedItems(place_items) => place_items[item_index].clone(),
            NewItems::ReversedItems(place_items) => {
                place_items[place_items.len() - 1 - item_index].clone()
            }
            NewItems::PickedItems(place_items, picked_places) => {
                place_items[usize::from(picked_places[item_index])].clone()
            }
            NewItems::RepeatedItem(item_value) => item_value.clone(),
            NewItems::PlaceNumbers => ItemValue::create_integer(item_index as i64),
        }
    }
}

/// One use more of the block of each value that has one.
#[inline(always)]
fn count_item_uses(place_items: &[ItemValue]) {
    if has_block_items(place_items) {
        count_block_uses(place_items);
    }
}

/// [`count_item_uses`] of values one of which has a block.
#[inline(always)]
fn count_block_uses(place_items: &[ItemValue]) {
    place_items
        .iter()
        .filter(|item_value| item_value.is_block())
        .for_each(ItemValue::count_use);
}

/// Writes a copy of a value where there is none.
///
/// # Safety
/// The place is the caller's to write.
#[inline(always)]
unsafe fn copy_new_item(item_value: &ItemValue, item_place: *mut ItemValue) {
    // Safety: the caller's promise.
    unsafe { copy_item_bytes(core::slice::from_ref(item_value), item_place) };
    if item_value.is_block() {
        item_value.count_use();
    }
}

/// Leaves the first `missing_count` places of a list without a value, four
/// a step, so that their number is seldom what a jump waits for: those of
/// the last step past them, among the `place_count` there are, are written
/// next.
///
/// # Safety
/// The places are the caller's to write.
#[inline(always)]
unsafe fn write_missing_items(
    item_start: *mut ItemValue,
    missing_count: usize,
    place_count: usize,
) {
    // Safety: the caller's promise.
    unsafe {
        let wide_count = missing_count.next_multiple_of(4);
        if wide_count > place_count {
            for place_index in 0..missing_count {
                item_start.add(place_index).write(ItemValue::NO_VALUE);
            }
            return;
        }
        for step_index in 0..wide_count / 4 {
            item_start
                .add(4 * step_index)
                .cast::<[ItemValue; 4]>()
                .write([ItemValue::NO_VALUE; 4]);
        }
    }
}

/// The values as the keys of a table, written to `key_places`: whether they
/// are strings, all of them, or whole numbers. `None` when one is neither,
/// or a string [`ItemValue::read_letter_word`] doesn't take.
#[inline(always)]
fn read_item_words(place_items: &[ItemValue], key_places: &mut [MaybeUninit<u64>]) -> Option<bool> {
    let first_item = place_items.first()?;
    if first_item.view_integer().is_none() {
        return ItemValue::read_letter_words(place_items, key_places).then_some(true);
    }
    // Safety: the processor has AVX2; as many places as values.
    let read_count = if place_items.len() >= 8 && key_places.len() >= place_items.len() {
        if !has_fused_path() {
            0
        } else {
            unsafe { read_numbers_widely(place_items, key_places)? }
        }
    } else {
        0
    };
    for (item_value, key_place) in place_items.iter().zip(key_places).skip(read_count) {
        key_place.write(item_value.view_integer()? as u64);
    }
    Some(false)
}

/// The whole numbers of the values, four a step, but for the last few: how
/// many it took, or `None` when one is no whole number.
///
/// # Safety
/// There are as many places; the processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn read_numbers_widely(
    place_items: &[ItemValue],
    key_places: &mut [MaybeUninit<u64>],
) -> Option<usize> {
    let mut differing_bits = _mm256_setzero_si256();
    let item_marks = _mm256_set1_epi64x(i64::from(INTEGER_MARK));
    let step_count = place_items.len() / 4;
    // Safety: the caller's promise.
    unsafe {
        for step_index in 0..step_count {
            let pair_start = place_items.as_ptr().add(4 * step_index).cast::<__m256i>();
            let first_pair = _mm256_loadu_si256(pair_start);
            let last_pair = _mm256_loadu_si256(pair_start.add(1));
            let low_lanes = _mm256_unpacklo_epi64(first_pair, last_pair);
            let high_lanes = _mm256_unpackhi_epi64(first_pair, last_pair);
            let (mark_lanes, number_lanes) = if MARK_OFFSET == 0 {
                (low_lanes, high_lanes)
            } else {
                (high_lanes, low_lanes)
            };
            differing_bits =
                _mm256_or_si256(differing_bits, _mm256_xor_si256(mark_lanes, item_marks));
            _mm256_storeu_si256(
                key_places.as_mut_ptr().add(4 * step_index).cast(),
                _mm256_permute4x64_epi64::<0b11_01_10_00>(number_lanes),
            );
        }
        // The rest of a type's 8 bytes says nothing.
        (_mm256_testz_si256(differing_bits, _mm256_set1_epi64x(0xFF)) != 0)
            .then_some(4 * step_count)
    }
}

/// The form of PHP's array for these keys, one after the other, when it was
/// made for `first_room` elements ([`ArrayValue::open_list_place`]).
#[inline(always)]
fn find_number_form(key_numbers: impl Iterator<Item = u64>, first_room: usize) -> NumberForm {
    let mut php_room = (first_room as u64).next_power_of_two().max(FIRST_PHP_ROOM);
    let mut next_place = 0;
    let mut number_form = NumberForm::PlainList;
    for (element_index, key_number) in key_numbers.enumerate() {
        if key_number == next_place {
            next_place += 1;
            php_room = php_room.max(if next_place > php_room {
                2 * php_room
            } else {
                0
            });
            continue;
        }
        let stays_list = key_number > next_place
            && (key_number < php_room
                || key_number / 2 < php_room && php_room / 2 < element_index as u64);
        if !stays_list {
            return NumberForm::PlainTable;
        }
        next_place = key_number + 1;
        php_room = php_room.max(next_place.next_power_of_two());
        number_form = NumberForm::HoledList;
    }
    number_form
}

/// Whether PHP's array for `item_count` elements stays packed when it gets
/// them at the keys from `first_key` on: when the first of them is in the
/// room it has from the start.
#[inline(always)]
pub fn keeps_list(first_key: usize, item_count: usize) -> bool {
    first_key == 0
        || (first_key as u64) < (item_count as u64).next_power_of_two().max(FIRST_PHP_ROOM)
}

impl TableFiller {
    /// Ends a table whose keys are all of one kind, with no two the same:
    /// they and the values are written, `key_count` of them, one at least.
    /// `next_key` is the header's.
    ///
    /// # Safety
    /// As many keys and values are written.
    #[inline(always)]
    unsafe fn finish_apart(mut self, key_count: usize, is_text: bool, next_key: i64) -> ArrayValue {
        if self.room_count <= MOST_BYTE_ROOM && (2..=MOST_COMPARED_KEYS).contains(&key_count) {
            if is_text {
                self.leave_index_unmade::<true>(key_count);
            } else {
                self.leave_index_unmade::<false>(key_count);
            }
        } else {
            let (key_start, hash_start, hash_seed) =
                (self.key_start, self.hash_start, self.hash_seed);
            let text_flag = if is_text { TEXT_KEY_FLAG } else { 0 };
            // Safety: the caller's promise; as [`hash_array_key`] does it.
            unsafe {
                let key_hashes = (0..key_count).map(|key_index| {
                    let word_hash = hash_key_word(hash_seed, *key_start.add(key_index));
                    let key_hash = word_hash & !TEXT_KEY_FLAG | text_flag;
                    *hash_start.add(key_index) = key_hash;
                    key_hash
                });
                fill_table_index(key_hashes, self.room_count, self.index_start);
            }
            forget_last_miss();
        }
        self.used_count = key_count as u32;
        self.next_key = next_key;
        self.key_marks = if is_text {
            TEXT_KEYS_MARK
        } else {
            NUMBER_KEYS_MARK
        };
        self.finish_full()
    }
}

/// One more than the greatest of the keys, as a header has it.
///
/// # Safety
/// As many keys are written.
#[inline(always)]
unsafe fn find_later_key(key_start: *const u64, key_count: usize) -> i64 {
    // Safety: the caller's promise.
    (0..key_count)
        .map(|key_index| unsafe { *key_start.add(key_index) } as i64)
        .fold(i64::MIN, i64::max)
        .saturating_add(1)
}

impl<'array> ArrayView<'array> {
    /// Whether it is a list whose next element goes after its last one.
    #[inline(always)]
    pub fn ends_as_list(self) -> bool {
        self.is_list() && self.find_next_key() == self.count_places() as i64
    }

    /// Its values, one at least, when each place has one and none is a
    /// reference.
    #[inline(always)]
    pub fn read_whole_items(self) -> Option<&'array [ItemValue]> {
        let array_header = self.find_header();
        (array_header.element_count == array_header.used_count
            && array_header.used_count != 0
            && !self.has_references())
        .then(|| self.read_place_items())
    }

    /// The words of its keys, when all are strings that are kept in the
    /// table itself, of a table of which [`Self::read_whole_items`] gives
    /// the values.
    #[inline(always)]
    pub fn read_packed_keys(self) -> Option<&'array [u64]> {
        if self.is_list() {
            return None;
        }
        let place_count = self.count_places();
        // Safety: each place in use has its key and its hash.
        unsafe {
            let key_words = core::slice::from_raw_parts(self.find_keys(), place_count);
            let has_texts = self.lacks_number_keys()
                || core::slice::from_raw_parts(self.find_hashes(), place_count)
                    .iter()
                    .all(|&key_hash| is_text_hash(key_hash));
            (has_texts && are_packed_words(key_words)).then_some(key_words)
        }
    }

    /// Whether each of its keys is a whole number, which some of PHP's
    /// functions number anew.
    #[inline(always)]
    pub fn has_numbers_alone(self) -> bool {
        self.is_list() || self.lacks_text_keys() || {
            // Safety: each place in use has its hash.
            let key_hashes =
                unsafe { core::slice::from_raw_parts(self.find_hashes(), self.count_places()) };
            !key_hashes.iter().any(|&key_hash| is_text_hash(key_hash))
        }
    }
}

impl ArrayValue {
    /// A list of values, one at least.
    #[inline(always)]
    pub fn create_item_list(item_count: usize, new_items: NewItems<'_>) -> Option<ArrayValue> {
        let (array_value, held_items) = ArrayValue::open_given(false, item_count)?;
        // Safety: a list of ours, with room for as many.
        unsafe {
            new_items.write_over(item_count, array_value.find_view().find_items(), held_items);
            array_value.write_counts(item_count, item_count);
        }
        Some(array_value)
    }

    /// # Safety
    /// A list of ours, whose first `place_count` places are written, with
    /// `element_count` values.
    #[inline(always)]
    unsafe fn write_counts(&self, place_count: usize, element_count: usize) {
        // Safety: the caller's promise.
        unsafe {
            let array_header = self.header_address.as_ptr();
            (*array_header).used_count = place_count as u32;
            (*array_header).element_count = element_count as u32;
            (*array_header).next_key = place_count as i64;
        }
    }

    /// A list of two runs of values, one at least in all.
    #[inline(always)]
    pub fn create_joined_list(
        (first_count, first_items): (usize, NewItems<'_>),
        (last_count, last_items): (usize, NewItems<'_>),
    ) -> Option<ArrayValue> {
        let (array_value, held_items) = ArrayValue::open_given(false, first_count + last_count)?;
        // Safety: a list of ours, with room for as many.
        unsafe {
            let item_start = array_value.find_view().find_items();
            first_items.write_over(first_count, item_start, held_items);
            last_items.write_items(last_count, item_start.add(first_count));
            array_value.write_counts(first_count + last_count, first_count + last_count);
        }
        Some(array_value)
    }

    /// The values of several arrays, one after the other in a list of
    /// `item_count`: how many each one adds is what it has.
    #[inline(always)]
    pub fn create_merged_list<'item>(
        item_count: usize,
        item_runs: impl Iterator<Item = &'item [ItemValue]>,
    ) -> Option<ArrayValue> {
        let array_value = ArrayValue::create_given(false, item_count)?;
        let mut written_count = 0;
        // Safety: a list of ours, with room for as many.
        unsafe {
            let item_start = array_value.find_view().find_items();
            for place_items in item_runs {
                NewItems::CopiedItems(place_items)
                    .write_items(place_items.len(), item_start.add(written_count));
                written_count += place_items.len();
            }
            debug_assert_eq!(item_count, written_count);
            array_value.write_counts(item_count, item_count);
        }
        Some(array_value)
    }

    /// The list as `array_merge` makes one of it and of other values, which
    /// come before its own (`comes_first`) or after them: `false`, with
    /// nothing done, when it is no list used once with room for them.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn join_in_place(&mut self, given_items: &[ItemValue], comes_first: bool) -> bool {
        let array_header = self.find_view().find_header();
        let own_count = array_header.used_count as usize;
        let item_count = own_count + given_items.len();
        if item_count > array_header.room_count as usize || !self.is_quick_list() {
            return false;
        }
        // Safety: a list of the caller's own, with room for as many; the
        // values are another array's, as this one is used once.
        unsafe {
            let item_start = self.find_view().find_items();
            let mut given_start = item_start.add(own_count);
            if comes_first {
                move_item_bytes(item_start, item_start.add(given_items.len()), own_count);
                given_start = item_start;
            }
            NewItems::CopiedItems(given_items).write_items(given_items.len(), given_start);
            self.write_list_end(item_count as u32, find_room_marks(item_count as u32));
        }
        true
    }

    /// The values in lists of `chunk_size`, but for the last one, which may
    /// have fewer: a list of those.
    #[inline(always)]
    pub fn create_chunk_list(place_items: &[ItemValue], chunk_size: usize) -> Option<ArrayValue> {
        let chunk_count = place_items.len().div_ceil(chunk_size);
        let mut spare_item = ItemValue::take_spare_item();
        if let Some(spare_item) = spare_item.as_deref_mut()
            && let Some(same_list) =
                ArrayValue::renew_chunk_list(spare_item, chunk_count, place_items, chunk_size)
        {
            return Some(same_list);
        }
        let mut list_filler = ListFiller::create_over(spare_item, chunk_count)?;
        for chunk_items in place_items.chunks(chunk_size) {
            let chunk_list = ArrayValue::create_item_list(
                chunk_items.len(),
                NewItems::CopiedItems(chunk_items),
            )?;
            // Safety: the header of a list of ours, for which PHP has the
            // same room as for the others; as many as the list is made for.
            unsafe {
                (*chunk_list.header_address.as_ptr()).key_marks =
                    find_room_marks(chunk_size as u32);
                list_filler.add_item(ItemValue::create_array(chunk_list));
            }
        }
        Some(list_filler.finish_list())
    }

    /// [`Self::create_chunk_list`] in the blocks of the one a value is, as
    /// in a loop that makes one after the other: `None`, with nothing done,
    /// when it is no such list of as many, each full, as long as the new
    /// one and with no string.
    #[inline(always)]
    fn renew_chunk_list(
        spare_item: &mut ItemValue,
        chunk_count: usize,
        place_items: &[ItemValue],
        chunk_size: usize,
    ) -> Option<ArrayValue> {
        let spare_list = spare_item.find_array_mut()?;
        let is_own_list = |array_view: ArrayView<'_>, item_count: usize| {
            let array_header = array_view.find_header();
            array_header.use_count == 1
                && array_header.block_form == LIST_FORM
                && array_header.used_count as usize == item_count
        };
        let find_chunks = || place_items.chunks(chunk_size);
        if !is_own_list(spare_list.find_view(), chunk_count) {
            return None;
        }
        // Safety: a list nothing else uses.
        let chunk_lists = unsafe {
            core::slice::from_raw_parts_mut(spare_list.find_view().find_items(), chunk_count)
        };
        for (chunk_list, chunk_items) in chunk_lists.iter_mut().zip(find_chunks()) {
            let inner_view = chunk_list.find_array_mut()?.find_view();
            if !is_own_list(inner_view, chunk_items.len())
                || has_block_items(inner_view.read_place_items())
            {
                return None;
            }
        }
        for (chunk_list, chunk_items) in chunk_lists.iter_mut().zip(find_chunks()) {
            let inner_view = chunk_list.find_array_mut()?.find_view();
            // Safety: lists nothing else uses, whose values are none that
            // are counted.
            unsafe {
                NewItems::CopiedItems(chunk_items)
                    .write_items(chunk_items.len(), inner_view.find_items());
                let inner_header = inner_view.header_address.as_ptr();
                (*inner_header).next_key = chunk_items.len() as i64;
                (*inner_header).pointer_place = 0;
                (*inner_header).key_marks = find_room_marks(chunk_size as u32);
            }
        }
        let same_list = core::mem::replace(spare_item, ItemValue::NO_VALUE)
            .take_array()
            .ok()?;
        // Safety: the header of a list of ours.
        unsafe {
            same_list.write_counts(chunk_count, chunk_count);
            (*same_list.header_address.as_ptr()).pointer_place = 0;
            (*same_list.header_address.as_ptr()).key_marks = find_room_marks(chunk_count as u32);
        }
        Some(same_list)
    }

    /// Values at the keys `first_key`, `first_key + 1` and so on, one at
    /// least: `is_list` when PHP's array of them stays packed.
    #[inline(always)]
    pub fn create_numbered(
        first_key: i64,
        item_count: usize,
        is_list: bool,
        new_items: NewItems<'_>,
    ) -> Option<ArrayValue> {
        first_key.checked_add(item_count as i64)?;
        if first_key == 0 {
            return ArrayValue::create_item_list(item_count, new_items);
        }
        if is_list {
            let first_place = first_key as usize;
            let array_value = ArrayValue::create_holed(first_place + item_count)?;
            // Safety: a list of ours, with room for as many.
            unsafe {
                let item_start = array_value.find_view().find_items();
                write_missing_items(item_start, first_place, first_place + item_count);
                new_items.write_items(item_count, item_start.add(first_place));
                array_value.write_counts(first_place + item_count, item_count);
            }
            return Some(array_value);
        }
        let table_filler = TableFiller::create_filler(item_count)?;
        // Safety: room for as many keys and values.
        Some(unsafe {
            for item_index in 0..item_count {
                *table_filler.key_start.add(item_index) =
                    (first_key as u64).wrapping_add(item_index as u64);
            }
            new_items.write_items(item_count, table_filler.item_start);
            table_filler.finish_apart(item_count, false, first_key + item_count as i64)
        })
    }

    /// The table with the numbers of a list's places as its keys, the last
    /// one first, two at least.
    #[inline(always)]
    pub fn create_turned(place_items: &[ItemValue]) -> Option<ArrayValue> {
        let item_count = place_items.len();
        let table_filler = TableFiller::create_filler(item_count)?;
        // Safety: room for as many keys and values.
        Some(unsafe {
            for item_index in 0..item_count {
                *table_filler.key_start.add(item_index) = (item_count - 1 - item_index) as u64;
            }
            NewItems::ReversedItems(place_items).write_items(item_count, table_filler.item_start);
            table_filler.finish_apart(item_count, false, item_count as i64)
        })
    }

    /// The table of some of another one's keys, packed strings all of them,
    /// with values: `find_word` gives the word of each, one at least.
    #[inline(always)]
    pub fn create_packed_table(
        key_count: usize,
        find_word: impl Fn(usize) -> u64,
        new_items: NewItems<'_>,
    ) -> Option<ArrayValue> {
        let (table_filler, held_items) = TableFiller::open_filler(key_count)?;
        // Safety: room for as many keys and values.
        Some(unsafe {
            for key_index in 0..key_count {
                *table_filler.key_start.add(key_index) = find_word(key_index);
            }
            new_items.write_over(key_count, table_filler.item_start, held_items);
            table_filler.finish_apart(key_count, true, NO_NEXT_KEY)
        })
    }

    /// [`Self::create_packed_table`] of words that may be the same: `None`
    /// then, and for more keys than are compared.
    #[inline(always)]
    pub fn create_changed_table(
        key_words: &[u64],
        change_word: impl Fn(u64) -> u64,
        new_items: NewItems<'_>,
    ) -> Option<ArrayValue> {
        let key_count = key_words.len();
        if key_count > MOST_COMPARED_KEYS || !has_fused_path() {
            return None;
        }
        let mut new_words = [MaybeUninit::<u64>::uninit(); MOST_COMPARED_KEYS];
        for (new_word, &key_word) in new_words.iter_mut().zip(key_words) {
            new_word.write(change_word(key_word));
        }
        // Safety: written above; the processor has AVX2.
        unsafe {
            let new_words = new_words.as_ptr().cast::<u64>();
            if key_count > 1 && !has_apart_words(new_words, key_count, true) {
                return None;
            }
            ArrayValue::create_packed_table(
                key_count,
                |key_index| *new_words.add(key_index),
                new_items,
            )
        }
    }

    /// The array whose keys are these values, with a value for each: of a
    /// key that is there twice the last one, at the place of the first.
    #[inline(always)]
    pub fn create_keyed_table(
        key_items: &[ItemValue],
        new_items: NewItems<'_>,
    ) -> Option<ArrayValue> {
        let key_count = key_items.len();
        if let Some(first_number) = key_items.first()?.view_integer()
            // Most tables of numbers are known by their first key.
            && find_number_form(core::iter::once(first_number as u64), key_count)
                != NumberForm::PlainTable
        {
            let key_numbers = key_items
                .iter()
                .map(|key_item| key_item.view_integer().unwrap_or(-1) as u64);
            match find_number_form(key_numbers, key_count) {
                NumberForm::PlainList => {
                    return ArrayValue::create_item_list(key_count, new_items);
                }
                NumberForm::HoledList => {
                    return ArrayValue::create_holed_list(key_items, new_items);
                }
                NumberForm::PlainTable => {}
            }
        }
        // Every key is looked at before anything is written: a warning of
        // one may have the old array read.
        if key_count <= MOST_COMPARED_KEYS && has_fused_path() {
            let mut key_words = [MaybeUninit::<u64>::uninit(); MOST_COMPARED_KEYS];
            let is_text = read_item_words(key_items, &mut key_words[..key_count])?;
            // Safety: the keys are written; the processor has AVX2.
            unsafe {
                let key_words = core::slice::from_raw_parts(key_words.as_ptr().cast(), key_count);
                let is_rising = has_rising_words(key_words.as_ptr(), key_count, is_text);
                if is_rising || has_unlike_words(key_words.as_ptr(), key_count) {
                    let (table_filler, held_items) = TableFiller::open_filler(key_count)?;
                    copy_key_words(key_words, table_filler.key_start);
                    new_items.write_over(key_count, table_filler.item_start, held_items);
                    let next_key = if is_text {
                        NO_NEXT_KEY
                    } else if is_rising {
                        // The last is the greatest.
                        find_later_key(key_words.last_chunk::<1>()?.as_ptr(), 1)
                    } else {
                        find_later_key(key_words.as_ptr(), key_count)
                    };
                    return Some(table_filler.finish_apart(key_count, is_text, next_key));
                }
            }
        }
        if !key_items.iter().all(|key_item| {
            key_item.view_integer().is_some() || key_item.read_letter_word().is_some()
        }) {
            return None;
        }
        let table_filler = TableFiller::create_filler(key_count)?;
        table_filler.add_keyed_items(key_items, new_items)
    }

    /// [`Self::create_keyed_table`] of whole numbers, each greater than the
    /// one before it, of which PHP makes a list with places that hold
    /// nothing.
    #[inline(never)]
    fn create_holed_list(key_items: &[ItemValue], new_items: NewItems<'_>) -> Option<ArrayValue> {
        let last_key = key_items.last()?.view_integer()? as usize;
        let array_value = ArrayValue::create_holed(last_key + 1)?;
        // Safety: a list of ours, with room for as many.
        unsafe {
            let item_start = array_value.find_view().find_items();
            let mut next_place = 0;
            for (item_index, key_item) in key_items.iter().enumerate() {
                let own_place = key_item.view_integer().unwrap_or(0) as usize;
                while next_place < own_place {
                    item_start.add(next_place).write(ItemValue::NO_VALUE);
                    next_place += 1;
                }
                item_start
                    .add(own_place)
                    .write(new_items.create_item(item_index));
                next_place = own_place + 1;
            }
            array_value.write_counts(last_key + 1, key_items.len());
        }
        Some(array_value)
    }

    /// The elements of a table whose keys are packed strings, then those of
    /// others: a key it has gets what `join_items` makes of its value and
    /// the later one. `None` for more keys than
    /// are compared.
    #[inline(always)]
    pub fn create_merged_table<'item>(
        most_count: usize,
        (first_keys, first_items): (&[u64], &[ItemValue]),
        next_key: i64,
        later_elements: impl Iterator<Item = (&'item [u64], &'item [ItemValue])>,
        join_items: impl Fn(&ItemValue, &ItemValue) -> Option<ItemValue>,
    ) -> Option<ArrayValue> {
        if most_count > MOST_COMPARED_KEYS || !has_fused_path() {
            return None;
        }
        let (table_filler, held_items) = TableFiller::open_filler(most_count)?;
        let (item_start, key_start) = (table_filler.item_start, table_filler.key_start);
        let mut key_count = first_keys.len();
        // Safety: room for the keys of all; the processor has AVX2.
        unsafe {
            copy_key_words(first_keys, key_start);
            NewItems::CopiedItems(first_items).write_over(key_count, item_start, held_items);
            for (later_keys, later_items) in later_elements {
                for (&key_word, later_item) in later_keys.iter().zip(later_items) {
                    match find_key_word(key_start, key_count, key_word) {
                        Some(place_index) => {
                            let held_item = item_start.add(place_index);
                            let Some(joined_item) = join_items(&*held_item, later_item) else {
                                core::hint::cold_path();
                                for written_place in 0..key_count {
                                    drop(ItemValue::take_from(item_start.add(written_place)));
                                }
                                return None;
                            };
                            (*held_item).write_over(joined_item);
                        }
                        None => {
                            *key_start.add(key_count) = key_word;
                            copy_new_item(later_item, item_start.add(key_count));
                            key_count += 1;
                        }
                    }
                }
            }
            // No more than twice the room the keys take.
            let mut array_value = table_filler.finish_apart(key_count, true, next_key);
            let fitting_room = find_grown_room(key_count as u32 - 1, 0);
            if array_value.find_view().find_header().room_count / 2 >= fitting_room {
                array_value.rebuild_block(true, fitting_room).ok()?;
            }
            Some(array_value)
        }
    }

    /// The values of a list, then the later ones, which are moved there.
    #[inline(always)]
    pub fn create_longer_list(
        place_items: &[ItemValue],
        later_items: &mut [ItemValue],
    ) -> Option<ArrayValue> {
        let (first_count, item_count) = (place_items.len(), place_items.len() + later_items.len());
        let (array_value, held_items) = ArrayValue::open_given(false, item_count)?;
        // Safety: a list of ours, with room for as many.
        unsafe {
            let item_start = array_value.find_view().find_items();
            NewItems::CopiedItems(place_items).write_over(first_count, item_start, held_items);
            for (later_index, later_item) in later_items.iter_mut().enumerate() {
                item_start
                    .add(first_count + later_index)
                    .write(core::mem::replace(later_item, ItemValue::NO_VALUE));
            }
            array_value.write_counts(item_count, item_count);
        }
        Some(array_value)
    }

    /// A copy of a list with some values written over, which are moved
    /// there: `place_words` has the place of each, one of the list's.
    #[inline(always)]
    pub fn copy_written_list(
        list_view: ArrayView<'_>,
        place_words: &[u64],
        written_pairs: &mut [[ItemValue; 2]],
    ) -> Option<ArrayValue> {
        let same_list = ArrayValue::copy_changed_list(
            list_view,
            core::iter::empty::<(usize, &ItemValue)>(),
            |_, _| None,
        )?;
        // Safety: a list of ours, whose places all have a value.
        unsafe {
            let item_start = same_list.find_view().find_items();
            for (&place_word, [_, value_item]) in place_words.iter().zip(written_pairs) {
                (*item_start.add(place_word as usize))
                    .write_over(core::mem::replace(value_item, ItemValue::NO_VALUE));
            }
        }
        Some(same_list)
    }

    /// [`Self::create_merged_table`] with keys, each a packed string's word,
    /// whose values are moved there.
    #[inline(always)]
    pub fn create_written_table(
        (first_keys, first_items): (&[u64], &[ItemValue]),
        next_key: i64,
        new_words: &[u64],
        written_pairs: &mut [[ItemValue; 2]],
    ) -> Option<ArrayValue> {
        let mut key_count = first_keys.len();
        let most_count = key_count + new_words.len();
        if most_count > MOST_COMPARED_KEYS || !has_fused_path() {
            return None;
        }
        let (table_filler, held_items) = TableFiller::open_filler(most_count)?;
        let (item_start, key_start) = (table_filler.item_start, table_filler.key_start);
        // Safety: room for the keys of all; the processor has AVX2.
        unsafe {
            copy_key_words(first_keys, key_start);
            NewItems::CopiedItems(first_items).write_over(key_count, item_start, held_items);
            for (&key_word, [_, value_item]) in new_words.iter().zip(written_pairs) {
                let new_item = core::mem::replace(value_item, ItemValue::NO_VALUE);
                // Among the first table's keys, which were not written just
                // now, and those added here, which are few.
                let own_place = find_key_word(first_keys.as_ptr(), first_keys.len(), key_word)
                    .or_else(|| {
                        (first_keys.len()..key_count)
                            .find(|&place_index| *key_start.add(place_index) == key_word)
                    });
                match own_place {
                    Some(place_index) => (*item_start.add(place_index)).write_over(new_item),
                    None => {
                        *key_start.add(key_count) = key_word;
                        item_start.add(key_count).write(new_item);
                        key_count += 1;
                    }
                }
            }
            Some(table_filler.finish_apart(key_count, true, next_key))
        }
    }

    /// A list of ours with some values written over: `find_change` gives
    /// the place of each, one of the list's, and its value, of which and of
    /// the one there `join_items` makes the new one. The rest of
    /// its header is that of the list it is a copy of.
    #[inline(always)]
    pub fn copy_changed_list<'item>(
        list_view: ArrayView<'_>,
        place_changes: impl Iterator<Item = (usize, &'item ItemValue)>,
        join_items: impl Fn(&ItemValue, &ItemValue) -> Option<ItemValue>,
    ) -> Option<ArrayValue> {
        let place_items = list_view.read_whole_items()?;
        let array_value =
            ArrayValue::create_item_list(place_items.len(), NewItems::CopiedItems(place_items))?;
        let old_header = list_view.find_header();
        // Safety: a list of ours, whose places all have a value.
        unsafe {
            let array_header = array_value.header_address.as_ptr();
            (*array_header).key_marks = old_header.key_marks;
            (*array_header).next_key = old_header.next_key;
            let item_start = array_value.find_view().find_items();
            for (place_index, item_value) in place_changes {
                debug_assert!(place_index < place_items.len());
                let held_item = item_start.add(place_index);
                let joined_item = join_items(&*held_item, item_value)?;
                (*held_item).write_over(joined_item);
            }
        }
        Some(array_value)
    }

    /// The elements of a list at some of its places, each at its key: the
    /// form PHP's array gets that starts as a new one.
    #[inline(always)]
    pub fn create_picked_list(
        place_items: &[ItemValue],
        picked_places: &[u8],
    ) -> Option<ArrayValue> {
        let (item_count, picked_items) = (
            picked_places.len(),
            NewItems::PickedItems(place_items, picked_places),
        );
        let last_place = usize::from(*picked_places.last()?);
        if last_place + 1 == item_count {
            return ArrayValue::create_item_list(item_count, NewItems::CopiedItems(place_items));
        }
        let find_key = |item_index: usize| u64::from(picked_places[item_index]);
        if find_number_form((0..item_count).map(find_key), 0) == NumberForm::PlainTable {
            let table_filler = TableFiller::create_filler(item_count)?;
            // Safety: room for as many keys and values.
            return Some(unsafe {
                for item_index in 0..item_count {
                    *table_filler.key_start.add(item_index) = find_key(item_index);
                }
                picked_items.write_items(item_count, table_filler.item_start);
                table_filler.finish_apart(item_count, false, last_place as i64 + 1)
            });
        }
        let array_value = ArrayValue::create_holed(last_place + 1)?;
        // Safety: a list of ours, with room for as many.
        unsafe {
            let item_start = array_value.find_view().find_items();
            let mut next_place = 0;
            for &picked_place in picked_places {
                let picked_place = usize::from(picked_place);
                for place_index in next_place..picked_place {
                    item_start.add(place_index).write(ItemValue::NO_VALUE);
                }
                copy_new_item(&place_items[picked_place], item_start.add(picked_place));
                next_place = picked_place + 1;
            }
            array_value.write_counts(last_place + 1, item_count);
        }
        Some(array_value)
    }
}

impl TableFiller {
    /// Adds an element for each of these keys, over the one that is there;
    /// `None` for one that is neither a whole number nor a string
    /// [`ItemValue::read_letter_word`] takes.
    #[inline(never)]
    fn add_keyed_items(
        mut self,
        key_items: &[ItemValue],
        new_items: NewItems<'_>,
    ) -> Option<ArrayValue> {
        for (item_index, key_item) in key_items.iter().enumerate() {
            let table_key = TableKey::create_key(self.hash_seed, key_item)?;
            let item_value = new_items.create_item(item_index);
            match self.find_item(table_key) {
                Ok(held_item) => held_item.write_over(item_value),
                Err(index_position) => self
                    .add_item(table_key, index_position, item_value)
                    .then_some(())?,
            }
        }
        forget_last_miss();
        self.finish_table()
    }
}

/// The places of the values that are none of those before them, written to
/// `first_places`: how many there are. `None` for more values than
/// [`MOST_COMPARED_ITEMS`], and for others than whole numbers alone or
/// strings [`ItemValue::read_letter_word`] takes alone.
#[inline(always)]
pub fn find_first_places(
    place_items: &[ItemValue],
    first_places: &mut [u8; MOST_COMPARED_ITEMS + 1],
) -> Option<usize> {
    if place_items.len() > MOST_COMPARED_ITEMS {
        return None;
    }
    let mut item_words = [MaybeUninit::<u64>::uninit(); MOST_COMPARED_ITEMS + 1];
    read_item_words(place_items, &mut item_words)?;
    let mut place_table = [0_u8; PLACE_TABLE_SIZE];
    let mut found_count = 0;
    for place_index in 0..place_items.len() {
        // Safety: as many words are written; a position is always in the
        // table, which is never full; what is in it is one more than a
        // place, and no more are found than there are values.
        unsafe {
            let item_word = item_words[place_index].assume_init();
            let mut table_position = (item_word.wrapping_mul(KEPT_PLACE_FACTOR)
                >> (u64::BITS - PLACE_TABLE_SIZE.trailing_zeros()))
                as usize;
            // Nothing jumps on whether the value is new, which nothing
            // could guess: only on another one at its position.
            let held_number = loop {
                let held_number = usize::from(*place_table.get_unchecked(table_position));
                let held_place = held_number.wrapping_sub(usize::from(held_number != 0));
                let held_word = if held_number != 0 {
                    item_words.get_unchecked(held_place).assume_init()
                } else {
                    item_word
                };
                if held_word == item_word {
                    break held_number;
                }
                core::hint::cold_path();
                table_position = (table_position + 1) % PLACE_TABLE_SIZE;
            };
            let is_new = held_number == 0;
            *first_places.get_unchecked_mut(found_count) = place_index as u8;
            found_count += usize::from(is_new);
            let new_number = core::hint::select_unpredictable(is_new, place_index + 1, held_number);
            *place_table.get_unchecked_mut(table_position) = new_number as u8;
        }
    }
    Some(found_count)
}
