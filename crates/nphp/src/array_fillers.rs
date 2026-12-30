//! Arrays a function of PHP makes in one go (epic 21, story 1), as
//! `array_column` and `array_count_values` do: nothing else uses one until
//! it is done, so where its places, its keys, its hashes and its index are
//! is worked out once, and its header is written last.

use super::array_copies::HeldItems;
use super::*;
use crate::array_items::{FIRST_BLOCK_MARK, FLOAT_MARK, INTEGER_MARK, MARK_OFFSET};
use crate::item_scans::join_number_bits;
#[cfg(not(nphp_runtime))]
use crate::script_value::SplitValue;
use crate::value_rules::NumberValue;
use crate::value_rules::float_power::has_fused_path;
use core::arch::x86_64::*;
use core::hint::select_unpredictable;
use core::mem::MaybeUninit;

/// The positions a [`ValueCounter`] has, as a power of two.
const COUNTER_BITS: u32 = 8;
const COUNTER_SIZE: usize = 1 << COUNTER_BITS;
/// How many values a [`ValueCounter`] takes at most: one byte holds a
/// count.
pub const MOST_COUNTED_ITEMS: usize = 255;

/// How many values of an [`ItemRun`] are written in one step.
#[allow(dead_code)]
pub const RUN_STEP: usize = 4;
/// The fewest rows worth the wider steps.
const FEWEST_WIDE_ROWS: usize = 8;

/// Values that are each a number more than the one before, all of one type
/// and with no use that is counted: whole numbers, or the addresses of a
/// compiled program's own strings of one byte.
#[derive(Clone, Copy)]
pub struct ItemRun {
    item_mark: u8,
    first_number: i64,
    number_step: i64,
    /// What says of a value of this type that no use of it is counted: its
    /// number is one of these bits more than the least one.
    least_number: i64,
    number_bits: i64,
}

impl ItemRun {
    #[inline(always)]
    pub fn create_numbers(first_number: i64, number_step: i64) -> ItemRun {
        ItemRun {
            item_mark: INTEGER_MARK,
            first_number,
            number_step,
            least_number: 0,
            number_bits: -1,
        }
    }

    /// The run of strings at these addresses, where any that is less than
    /// `address_span`, a power of two, past `least_address` is one that is
    /// never counted.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_texts(
        (first_address, address_step): (i64, i64),
        (least_address, address_span): (i64, i64),
    ) -> ItemRun {
        ItemRun {
            item_mark: FIRST_BLOCK_MARK,
            first_number: first_address,
            number_step: address_step,
            least_number: least_address,
            number_bits: address_span - 1,
        }
    }
}

/// Two values, each by its type and its 8 bytes.
#[target_feature(enable = "avx2")]
#[inline]
fn create_pair(
    (first_mark, first_number): (i64, i64),
    (last_mark, last_number): (i64, i64),
) -> __m256i {
    if MARK_OFFSET == 0 {
        _mm256_set_epi64x(last_number, last_mark, first_number, first_mark)
    } else {
        _mm256_set_epi64x(last_mark, last_number, first_mark, first_number)
    }
}

/// The same value twice.
#[target_feature(enable = "avx2")]
#[inline]
fn repeat_item(item_mark: i64, item_number: i64) -> __m256i {
    create_pair((item_mark, item_number), (item_mark, item_number))
}

impl ArrayValue {
    /// A list of the first `item_count` values of a run, one at least,
    /// each made by `create_item` where there are few. `None` past a memory
    /// limit.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_run_list(
        item_count: usize,
        item_run: ItemRun,
        create_item: impl Fn(i64) -> ItemValue,
    ) -> Option<ArrayValue> {
        #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
        if item_count >= RUN_STEP && has_fused_path() {
            // Safety: the processor has AVX2.
            return unsafe {
                if item_run.item_mark == FIRST_BLOCK_MARK {
                    ArrayValue::create_run_widely::<FIRST_BLOCK_MARK>(
                        item_count,
                        (item_run.first_number, item_run.number_step),
                        (item_run.least_number, item_run.number_bits),
                    )
                } else {
                    ArrayValue::create_run_widely::<INTEGER_MARK>(
                        item_count,
                        (item_run.first_number, item_run.number_step),
                        (0, 0),
                    )
                }
            };
        }
        ArrayValue::create_short_run(
            item_count,
            (item_run.first_number, item_run.number_step),
            create_item,
        )
    }

    /// [`Self::create_run_list`] one by one: apart from it, so that its
    /// usual way keeps no registers.
    #[allow(dead_code)]
    #[inline(never)]
    fn create_short_run(
        item_count: usize,
        (first_number, number_step): (i64, i64),
        create_item: impl Fn(i64) -> ItemValue,
    ) -> Option<ArrayValue> {
        let mut list_filler = ListFiller::create_filler(item_count)?;
        let mut item_number = first_number;
        for _ in 0..item_count {
            // Safety: as many as the list was made for.
            unsafe { list_filler.add_item(create_item(item_number)) };
            item_number = item_number.wrapping_add(number_step);
        }
        Some(list_filler.finish_list())
    }

    /// [`Self::create_run_list`] of [`RUN_STEP`] values or more, all of one
    /// type: the first number and the step, and what an [`ItemRun`] says of
    /// strings.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
    #[target_feature(enable = "avx2")]
    #[inline]
    unsafe fn create_run_widely<const ITEM_MARK: u8>(
        item_count: usize,
        (first_number, number_step): (i64, i64),
        (least_number, number_bits): (i64, i64),
    ) -> Option<ArrayValue> {
        // Safety: the processor has AVX2.
        let array_value = unsafe {
            ArrayValue::start_wide_list::<ITEM_MARK>(
                item_count,
                least_number.wrapping_add(number_bits),
                number_bits,
            )?
        };
        let mark_lane = i64::from(ITEM_MARK);
        let mut first_pair = create_pair(
            (mark_lane, first_number),
            (mark_lane, first_number.wrapping_add(number_step)),
        );
        let mut last_pair =
            _mm256_add_epi64(first_pair, repeat_item(0, number_step.wrapping_mul(2)));
        let pair_step = repeat_item(0, number_step.wrapping_mul(RUN_STEP as i64));
        let last_places = item_count % RUN_STEP;
        // Safety: the list has room for as many values; the last step ends
        // with the last of them.
        unsafe {
            let mut pair_start = array_value.find_view().find_items().cast::<__m256i>();
            for _ in 0..item_count / RUN_STEP {
                _mm256_storeu_si256(pair_start, first_pair);
                _mm256_storeu_si256(pair_start.add(1), last_pair);
                first_pair = _mm256_add_epi64(first_pair, pair_step);
                last_pair = _mm256_add_epi64(last_pair, pair_step);
                pair_start = pair_start.add(2);
            }
            if last_places != 0 {
                let places_back = RUN_STEP - last_places;
                let back_step = repeat_item(0, number_step.wrapping_mul(places_back as i64));
                let pair_start = pair_start
                    .cast::<ItemValue>()
                    .sub(places_back)
                    .cast::<__m256i>();
                _mm256_storeu_si256(pair_start, _mm256_sub_epi64(first_pair, back_step));
                _mm256_storeu_si256(pair_start.add(1), _mm256_sub_epi64(last_pair, back_step));
            }
        }
        Some(array_value)
    }

    /// A list of [`RUN_STEP`] floats or more, each `float_step` more than
    /// the one before: `first_float + index * float_step`, as PHP's `range`
    /// works them out, but the first one as it is, `-0.0` too.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
    #[target_feature(enable = "avx2")]
    #[inline]
    pub unsafe fn create_float_list(
        item_count: usize,
        first_float: f64,
        float_step: f64,
    ) -> Option<ArrayValue> {
        const FLOAT_LANES: i32 = if MARK_OFFSET == 0 { 0b1010 } else { 0b0101 };
        // Safety: the processor has AVX2.
        let array_value = unsafe { ArrayValue::start_wide_list::<FLOAT_MARK>(item_count, 0, 0)? };
        let mark_items = _mm256_castsi256_pd(repeat_item(i64::from(FLOAT_MARK), 0));
        let (first_lanes, step_lanes) = (_mm256_set1_pd(first_float), _mm256_set1_pd(float_step));
        let index_step = _mm256_set1_pd(2.0);
        // Two values, by their indexes; the other lanes are the types'.
        let find_pair = |pair_indexes: __m256d| {
            let pair_floats = _mm256_add_pd(first_lanes, _mm256_mul_pd(pair_indexes, step_lanes));
            _mm256_blend_pd::<FLOAT_LANES>(mark_items, pair_floats)
        };
        let mut pair_indexes = _mm256_set_pd(1.0, 1.0, 0.0, 0.0);
        // Safety: the list has room for as many values; the last step ends
        // with the last of them.
        unsafe {
            let item_start = array_value.find_view().find_items();
            let mut place_index = 0;
            while place_index + 2 <= item_count {
                _mm256_storeu_pd(item_start.add(place_index).cast(), find_pair(pair_indexes));
                pair_indexes = _mm256_add_pd(pair_indexes, index_step);
                place_index += 2;
            }
            if place_index < item_count {
                pair_indexes = _mm256_sub_pd(pair_indexes, _mm256_set1_pd(1.0));
                _mm256_storeu_pd(
                    item_start.add(item_count - 2).cast(),
                    find_pair(pair_indexes),
                );
            }
            item_start.write(ItemValue::create_number(NumberValue::FloatNumber(
                first_float,
            )));
        }
        Some(array_value)
    }

    /// A list of `item_count` values, [`RUN_STEP`] or more, to be written
    /// next: over the one it takes the place of when that one has as many,
    /// of the run's type and with no use that is counted, as in a loop that
    /// makes one after the other. It takes one look at them, and the header
    /// is written once.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
    #[target_feature(enable = "avx2")]
    #[inline]
    unsafe fn start_wide_list<const ITEM_MARK: u8>(
        item_count: usize,
        most_number: i64,
        number_bits: i64,
    ) -> Option<ArrayValue> {
        let mut spare_item = ItemValue::take_spare_item();
        let taken_block = spare_item.as_mut().and_then(|spare_item| {
            let array_view = spare_item.find_array_mut()?.find_view();
            let array_header = array_view.find_header();
            if array_header.use_count != 1
                || array_header.block_form != LIST_FORM
                || array_header.room_count as usize != item_count
                || array_header.used_count as usize != item_count
            {
                return None;
            }
            // Of a string, how much less its address is than the most it can
            // be; of another value, its type alone.
            let most_item = repeat_item(i64::from(ITEM_MARK), most_number);
            let find_bits = |pair_start: *const __m256i| {
                // Safety: a pair of the list's places.
                let item_pair = unsafe { _mm256_loadu_si256(pair_start) };
                if ITEM_MARK == FIRST_BLOCK_MARK {
                    _mm256_sub_epi64(most_item, item_pair)
                } else {
                    item_pair
                }
            };
            let mut joined_bits = _mm256_setzero_si256();
            // Safety: each step reads places of the list, which has
            // `RUN_STEP` at least, and the last one ends with the last.
            unsafe {
                let mut pair_start = array_view.find_items().cast::<__m256i>();
                let last_start = array_view
                    .find_items()
                    .add(item_count - RUN_STEP)
                    .cast::<__m256i>();
                for _ in 0..(item_count - 1) / (2 * RUN_STEP) {
                    joined_bits = _mm256_or_si256(joined_bits, find_bits(pair_start));
                    joined_bits = _mm256_or_si256(joined_bits, find_bits(pair_start.add(1)));
                    joined_bits = _mm256_or_si256(joined_bits, find_bits(pair_start.add(2)));
                    joined_bits = _mm256_or_si256(joined_bits, find_bits(pair_start.add(3)));
                    pair_start = pair_start.add(4);
                }
                if pair_start < last_start {
                    joined_bits = _mm256_or_si256(joined_bits, find_bits(pair_start));
                    joined_bits = _mm256_or_si256(joined_bits, find_bits(pair_start.add(1)));
                }
                joined_bits = _mm256_or_si256(joined_bits, find_bits(last_start));
                joined_bits = _mm256_or_si256(joined_bits, find_bits(last_start.add(1)));
            }
            let is_uncounted = if ITEM_MARK == FIRST_BLOCK_MARK {
                _mm256_testz_si256(joined_bits, repeat_item(0xFF, !number_bits)) != 0
            } else {
                let differing_bits =
                    _mm256_xor_si256(joined_bits, repeat_item(i64::from(ITEM_MARK), 0));
                _mm256_testz_si256(differing_bits, repeat_item(0xFF, 0)) != 0
            };
            if !is_uncounted {
                return None;
            }
            let header_address = array_view.header_address;
            // Its use of the block is the new list's.
            core::mem::forget(core::mem::replace(*spare_item, ItemValue::NO_VALUE));
            Some(header_address)
        });
        let header_address = match taken_block {
            Some(header_address) => header_address,
            None => ArrayValue::create_run_block(spare_item, item_count)?,
        };
        // Safety: a block of ours, with room for as many values, which the
        // caller writes.
        Some(unsafe { ArrayValue::write_list_header(header_address, item_count) })
    }

    /// The header of a list as long as its room, used once.
    ///
    /// # Safety
    /// A block with room for `item_count` values, which are there or are
    /// written next.
    #[allow(dead_code)]
    #[inline(always)]
    unsafe fn write_list_header(
        header_address: NonNull<ArrayHeader>,
        item_count: usize,
    ) -> ArrayValue {
        let use_word = 1
            | u64::from(ARRAY_KIND) << 32
            | u64::from(LIST_FORM) << 40
            | u64::from(find_room_marks(item_count as u32)) << 48;
        let count_word = item_count as u64 | (item_count as u64) << 32;
        let header_words = [use_word, count_word, item_count as u64, item_count as u64];
        // Safety: the caller's.
        unsafe { header_address.cast::<[u64; 4]>().write(header_words) };
        ArrayValue { header_address }
    }

    /// The list a value is, with the values it has, as one just made, when
    /// it is full with `item_count` of them and nothing else uses it: the
    /// value is then none.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn take_full_list(spare_item: &mut ItemValue, item_count: usize) -> Option<ArrayValue> {
        let array_view = spare_item.find_array_mut()?.find_view();
        let array_header = array_view.find_header();
        if array_header.use_count != 1
            || array_header.block_form != LIST_FORM
            || array_header.room_count as usize != item_count
            || array_header.used_count as usize != item_count
        {
            return None;
        }
        let header_address = array_view.header_address;
        // Its use of the block is the new list's.
        core::mem::forget(core::mem::replace(spare_item, ItemValue::NO_VALUE));
        // Safety: the block has as many values.
        Some(unsafe { ArrayValue::write_list_header(header_address, item_count) })
    }

    /// A list of `item_count` values, one at least, each written over the
    /// one at its place in the list it takes the place of, when that one is
    /// as long and used once. `None` when it isn't, with nothing changed,
    /// and past a memory limit of `create_item`.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn rewrite_list(
        item_count: usize,
        mut create_item: impl FnMut() -> Option<ItemValue>,
    ) -> Option<ArrayValue> {
        let spare_item = ItemValue::take_spare_item()?;
        let array_view = spare_item.find_array_mut()?.find_view();
        let array_header = array_view.find_header();
        if array_header.use_count != 1
            || array_header.block_form != LIST_FORM
            || array_header.room_count as usize != item_count
            || array_header.used_count as usize != item_count
        {
            return None;
        }
        let (header_address, item_start) = (array_view.header_address, array_view.find_items());
        for place_index in 0..item_count {
            // Safety: a used place of a list nothing else uses.
            unsafe { *item_start.add(place_index) = create_item()? };
        }
        // Its use of the block is the new list's.
        core::mem::forget(core::mem::replace(spare_item, ItemValue::NO_VALUE));
        // Safety: the block has as many values.
        Some(unsafe { ArrayValue::write_list_header(header_address, item_count) })
    }

    /// A block for a list of `item_count` values: that of the list it takes
    /// the place of, emptied, or a new one.
    #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
    #[cold]
    #[inline(never)]
    fn create_run_block(
        spare_item: Option<&mut ItemValue>,
        item_count: usize,
    ) -> Option<NonNull<ArrayHeader>> {
        spare_item
            .and_then(|spare_item| ArrayValue::create_over(spare_item, (false, item_count)))
            .or_else(|| ArrayValue::create_with_room(false, item_count))
            .map(ArrayValue::into_block)
    }
}

/// A list being filled. Dropped before [`ListFiller::finish_list`], it
/// lets go of what it holds.
pub struct ListFiller {
    array_value: ArrayValue,
    next_item: *mut ItemValue,
}

impl ListFiller {
    /// A list with room for `most_count` values; `None` past a memory
    /// limit.
    #[inline(always)]
    pub fn create_filler(most_count: usize) -> Option<ListFiller> {
        let array_value = if most_count == 0 {
            ArrayValue::create_first_room(false)?
        } else {
            ArrayValue::create_given(false, most_count)?
        };
        let next_item = array_value.find_view().find_items();
        Some(ListFiller {
            array_value,
            next_item,
        })
    }

    /// A list with room for `most_count` values, one at least, in the block
    /// of the one it takes the place of when it can be; `None` past a
    /// memory limit.
    #[inline(always)]
    pub fn create_over(
        spare_item: Option<&mut ItemValue>,
        most_count: usize,
    ) -> Option<ListFiller> {
        let array_value = spare_item
            .and_then(|spare_item| ArrayValue::create_over(spare_item, (false, most_count)))
            .or_else(|| ArrayValue::create_with_room(false, most_count))?;
        let next_item = array_value.find_view().find_items();
        Some(ListFiller {
            array_value,
            next_item,
        })
    }

    /// Adds a value.
    ///
    /// # Safety
    /// No more values are added than the list was made for.
    #[inline(always)]
    pub unsafe fn add_item(&mut self, item_value: ItemValue) {
        // Safety: the caller's promise.
        unsafe {
            self.next_item.write(item_value);
            self.next_item = self.next_item.add(1);
        }
    }

    /// Adds a copy of a value: its bytes, when it has no block.
    ///
    /// # Safety
    /// As [`Self::add_item`].
    #[inline(always)]
    pub unsafe fn add_copy(&mut self, item_value: &ItemValue) {
        // Safety: the caller's promise.
        unsafe {
            copy_new_item(item_value, self.next_item);
            self.next_item = self.next_item.add(1);
        }
    }

    /// Adds a copy of the value each row has at the key of `like_rows`, for
    /// the first of the rows, while they are like the ones known: gives how
    /// many it took.
    ///
    /// # Safety
    /// As [`Self::add_item`].
    #[inline(always)]
    pub unsafe fn add_column(
        &mut self,
        row_items: &[ItemValue],
        like_rows: &LikeRows<'_, 1>,
    ) -> usize {
        // Safety: the caller's promise; the processor has AVX2.
        let mut taken_count = unsafe {
            if row_items.len() >= FEWEST_WIDE_ROWS && has_fused_path() {
                self.add_column_widely(row_items, like_rows)
            } else {
                0
            }
        };
        for row_item in &row_items[taken_count..] {
            let Some([column_value]) = like_rows.read_row(row_item) else {
                break;
            };
            // Safety: the caller's promise.
            unsafe { self.add_copy(column_value) };
            taken_count += 1;
        }
        taken_count
    }

    /// [`Self::add_column`], four rows a step.
    ///
    /// # Safety
    /// As its own, and the processor has AVX2.
    #[target_feature(enable = "avx2")]
    #[inline(never)]
    unsafe fn add_column_widely(
        &mut self,
        row_items: &[ItemValue],
        like_rows: &LikeRows<'_, 1>,
    ) -> usize {
        let mut next_item = self.next_item;
        let mut taken_count = 0;
        // Safety: the caller's promise.
        unsafe {
            for row_items in row_items.as_chunks::<WIDE_ROWS>().0 {
                let Some(block_starts) = like_rows.read_blocks(row_items) else {
                    break;
                };
                let column_values =
                    block_starts.map(|block_start| like_rows.read_values(block_start)[0]);
                copy_new_items(column_values, next_item);
                next_item = next_item.add(WIDE_ROWS);
                taken_count += WIDE_ROWS;
            }
        }
        self.next_item = next_item;
        taken_count
    }

    #[inline(always)]
    pub fn finish_list(self) -> ArrayValue {
        let mut list_filler = core::mem::ManuallyDrop::new(self);
        list_filler.write_header();
        // Safety: taken once, as the filler is not dropped.
        unsafe { core::ptr::read(&list_filler.array_value) }
    }

    #[inline(always)]
    fn write_header(&mut self) {
        // Safety: a list of ours, whose places up to the next one hold a
        // value.
        unsafe {
            let used_count = self
                .next_item
                .offset_from(self.array_value.find_view().find_items());
            let array_header = self.array_value.header_address.as_ptr();
            (*array_header).used_count = used_count as u32;
            (*array_header).element_count = used_count as u32;
            (*array_header).next_key = used_count as i64;
        }
    }
}

impl Drop for ListFiller {
    fn drop(&mut self) {
        self.write_header();
    }
}

/// Writes a copy of a value where there is none: its bytes, when it has no
/// block to count a use of.
///
/// # Safety
/// The place is the caller's to write.
#[inline(always)]
unsafe fn copy_new_item(item_value: &ItemValue, item_place: *mut ItemValue) {
    // Safety: the caller's promise.
    unsafe {
        if item_value.is_block() {
            item_place.write(item_value.clone());
        } else {
            copy_item_bytes(core::slice::from_ref(item_value), item_place);
        }
    }
}

/// [`copy_new_item`] of the values of four rows, side by side.
///
/// # Safety
/// As its own, for each of the four places.
#[inline(always)]
unsafe fn copy_new_items(item_values: [&ItemValue; WIDE_ROWS], first_place: *mut ItemValue) {
    // Safety: the caller's promise; a value is 16 bytes, one of which is its
    // type.
    unsafe {
        let mut most_bytes = _mm_setzero_si128();
        for (item_index, item_value) in item_values.into_iter().enumerate() {
            let item_bytes = _mm_loadu_si128(&raw const *item_value as *const __m128i);
            _mm_storeu_si128(first_place.add(item_index).cast(), item_bytes);
            most_bytes = _mm_max_epu8(most_bytes, item_bytes);
        }
        let mark_word = if MARK_OFFSET == 0 {
            _mm_cvtsi128_si32(most_bytes)
        } else {
            _mm_cvtsi128_si32(_mm_unpackhi_epi64(most_bytes, most_bytes))
        };
        if mark_word as u8 >= FIRST_BLOCK_MARK {
            count_new_uses(first_place);
        }
    }
}

/// One use more of the block of each of four values that has one.
///
/// # Safety
/// Copies of values that are there are side by side at this place.
#[inline(never)]
unsafe fn count_new_uses(first_place: *const ItemValue) {
    for item_index in 0..WIDE_ROWS {
        // Safety: the caller's promise.
        unsafe { (*first_place.add(item_index)).count_use() };
    }
}

/// Counts up to [`MOST_COUNTED_ITEMS`] values with nothing for the
/// processor to guess, as it can't know which of them it has seen: all that
/// is known of the next one is worked out whether it is new or not. About
/// 4.3 KiB on the stack while a function runs.
pub struct ValueCounter {
    /// The words of the values; then those that differ, in the order they
    /// come, `key_count` of them.
    item_words: [MaybeUninit<u64>; MOST_COUNTED_ITEMS],
    /// How many values have their word at each position.
    key_counts: [u8; COUNTER_SIZE],
    /// The word each position in use counts.
    position_words: [MaybeUninit<u64>; COUNTER_SIZE],
    key_count: usize,
}

impl ValueCounter {
    #[inline(always)]
    pub fn create_counter() -> ValueCounter {
        ValueCounter {
            item_words: [MaybeUninit::uninit(); MOST_COUNTED_ITEMS],
            key_counts: [0; COUNTER_SIZE],
            position_words: [MaybeUninit::uninit(); COUNTER_SIZE],
            key_count: 0,
        }
    }

    /// Counts the values, no more than [`MOST_COUNTED_ITEMS`], in place of
    /// those before: how many differ, or `None` when one has no word or
    /// two words that differ share a position. `IS_TEXT` says whether the
    /// words are those of packed strings
    /// ([`ItemValue::read_letter_word`]) or whole numbers.
    #[inline(always)]
    pub fn count_items<const IS_TEXT: bool>(&mut self, place_items: &[ItemValue]) -> Option<usize> {
        if self.key_count != 0 {
            self.key_counts = [0; COUNTER_SIZE];
        }
        let item_count = place_items.len().min(MOST_COUNTED_ITEMS);
        if IS_TEXT {
            // No text is counted unless all of them have a word.
            ItemValue::read_letter_words(place_items, &mut self.item_words).then_some(())?;
        }
        let place_items = &place_items[..item_count];
        // Of numbers their type and all their bits are looked at first.
        let mut differing_bits = if IS_TEXT {
            0
        } else {
            join_number_bits(place_items)?
        };
        self.key_count = usize::MAX;
        let mut key_count = 0;
        let mut item_index = 0;
        // Two a step.
        while item_index + 2 <= item_count {
            // Safety: below the count, as no more keys than values came
            // before each.
            unsafe {
                differing_bits |=
                    self.count_item::<IS_TEXT>(place_items, item_index, &mut key_count);
                differing_bits |=
                    self.count_item::<IS_TEXT>(place_items, item_index + 1, &mut key_count);
            }
            item_index += 2;
        }
        if item_index < item_count {
            // Safety: as above.
            differing_bits |=
                unsafe { self.count_item::<IS_TEXT>(place_items, item_index, &mut key_count) };
        }
        self.key_count = key_count;
        if IS_TEXT {
            return (differing_bits == 0).then_some(key_count);
        }
        // Each number below the size has its own position.
        if differing_bits < COUNTER_SIZE as u64 {
            return Some(key_count);
        }
        self.has_own_positions(place_items).then_some(key_count)
    }

    /// Counts one of the values of [`Self::count_items`], whose word was
    /// read, or which is a whole number: gives the bits in which its word is
    /// another one than its position's, of a string.
    ///
    /// # Safety
    /// `item_index` is below the count of the values, and at least
    /// `key_count`, how many words that differ came before it.
    #[inline(always)]
    unsafe fn count_item<const IS_TEXT: bool>(
        &mut self,
        place_items: &[ItemValue],
        item_index: usize,
        key_count: &mut usize,
    ) -> u64 {
        // Safety: the caller's promise.
        unsafe {
            let key_word = if IS_TEXT {
                self.item_words.get_unchecked(item_index).assume_init()
            } else {
                place_items.get_unchecked(item_index).read_number_bits() as u64
            };
            let key_position = Self::find_position::<IS_TEXT>(key_word);
            let position_count = self.key_counts[key_position];
            self.item_words
                .get_unchecked_mut(*key_count)
                .write(key_word);
            *key_count += usize::from(position_count == 0);
            self.key_counts[key_position] = position_count + 1;
            if !IS_TEXT {
                return 0;
            }
            let position_word = select_unpredictable(
                position_count == 0,
                MaybeUninit::new(key_word),
                self.position_words[key_position],
            );
            self.position_words[key_position] = position_word;
            // The first one there wrote it.
            position_word.assume_init() ^ key_word
        }
    }

    /// Whether no two numbers that differ share a position.
    #[inline(never)]
    fn has_own_positions(&mut self, place_items: &[ItemValue]) -> bool {
        for key_index in 0..self.key_count {
            // Safety: below the count.
            let key_word = unsafe { self.read_key(key_index) };
            self.position_words[Self::find_position::<false>(key_word)].write(key_word);
        }
        let differing_bits = place_items.iter().fold(0, |differing_bits, item_value| {
            let key_word = item_value.read_number_bits() as u64;
            let position_word = &self.position_words[Self::find_position::<false>(key_word)];
            // Safety: the first value at each position wrote its word.
            differing_bits | (unsafe { position_word.assume_init() } ^ key_word)
        });
        differing_bits == 0
    }

    /// Where a word is counted.
    #[inline(always)]
    fn find_position<const IS_TEXT: bool>(key_word: u64) -> usize {
        if IS_TEXT {
            (key_word.wrapping_mul(KEPT_PLACE_FACTOR) >> (64 - COUNTER_BITS)) as usize
        } else {
            key_word as usize % COUNTER_SIZE
        }
    }

    /// The word of a key [`Self::count_items`] found.
    ///
    /// # Safety
    /// `key_index` is below what it gave.
    #[inline(always)]
    unsafe fn read_key(&self, key_index: usize) -> u64 {
        // Safety: the first `key_count` are written.
        unsafe { self.item_words.get_unchecked(key_index).assume_init() }
    }

    /// Such a key with how many values have it.
    ///
    /// # Safety
    /// As [`Self::read_key`]'s.
    #[inline(always)]
    pub unsafe fn read_count<const IS_TEXT: bool>(&self, key_index: usize) -> (u64, i64) {
        // Safety: the caller's promise.
        let key_word = unsafe { self.read_key(key_index) };
        let word_count = self.key_counts[Self::find_position::<IS_TEXT>(key_word)];
        (key_word, i64::from(word_count))
    }

    /// The table of the counts, when [`Self::count_items`] found
    /// `key_count` keys in all the values; `None` past a memory limit.
    #[inline(never)]
    pub fn create_table<const IS_TEXT: bool>(&self, key_count: usize) -> Option<ArrayValue> {
        let mut table_filler = TableFiller::create_filler(key_count)?;
        // The room may be a little more than asked for. One key has its
        // hash at once ([`UNMADE_INDEX`]).
        if table_filler.room_count > MOST_BYTE_ROOM || key_count == 1 {
            for key_index in 0..key_count {
                // Safety: below the count.
                let (key_word, word_count) = unsafe { self.read_count::<IS_TEXT>(key_index) };
                let table_key = table_filler.hash_key::<IS_TEXT>(key_word);
                let index_position = table_filler.find_place(table_key).err()?;
                let count_item = ItemValue::create_integer(word_count);
                table_filler
                    .add_item(table_key, index_position, count_item)
                    .then_some(())?;
            }
            return table_filler.finish_table();
        }
        let most_number = self.write_counts::<IS_TEXT>(&table_filler, key_count);
        table_filler.leave_index_unmade::<IS_TEXT>(key_count);
        table_filler.used_count = key_count as u32;
        table_filler.keep_kind::<IS_TEXT>(most_number);
        Some(table_filler.finish_full())
    }

    /// The keys with their counts in the places of a table that has room
    /// for them, `key_count` of them, and nothing in it: gives the greatest
    /// of them.
    #[inline(always)]
    fn write_counts<const IS_TEXT: bool>(
        &self,
        table_filler: &TableFiller,
        key_count: usize,
    ) -> i64 {
        let (item_start, key_start) = (table_filler.item_start, table_filler.key_start);
        let mut most_number = i64::MIN;
        for key_index in 0..key_count {
            // Safety: below the count, for which there is room.
            let key_word = unsafe {
                let (key_word, word_count) = self.read_count::<IS_TEXT>(key_index);
                item_start
                    .add(key_index)
                    .write(ItemValue::create_integer(word_count));
                *key_start.add(key_index) = key_word;
                key_word
            };
            if !IS_TEXT {
                most_number = most_number.max(key_word as i64);
            }
        }
        most_number
    }
}

impl TableFiller {
    /// Of a table's first keys, which are written: a table with no hashes
    /// and no index yet ([`UNMADE_INDEX`]).
    #[inline(always)]
    pub(super) fn leave_index_unmade<const IS_TEXT: bool>(&mut self, key_count: usize) {
        // Of a number it does not know, the compiler makes no call.
        let kind_hash = hide_number(if IS_TEXT { TEXT_KEY_FLAG } else { 0 });
        // Safety: room for a hash of each key.
        let key_hashes = unsafe {
            core::slice::from_raw_parts_mut(self.hash_start.cast::<MaybeUninit<u32>>(), key_count)
        };
        for key_hash in key_hashes {
            key_hash.write(kind_hash);
        }
        // Safety: an index has a byte at least.
        unsafe { *self.index_start = UNMADE_INDEX };
    }
}

/// The most keys of which each is compared with all the others, or with one
/// that is looked for: with more, a table's index takes fewer steps.
pub const MOST_COMPARED_KEYS: usize = 64;

/// The first of these keys that is this one, with no jump on where it is.
///
/// # Safety
/// `key_start` is so many keys, at most [`MOST_COMPARED_KEYS`]; a processor
/// that has AVX2.
#[target_feature(enable = "avx2")]
pub unsafe fn find_key_word(
    key_start: *const u64,
    key_count: usize,
    key_word: u64,
) -> Option<usize> {
    let word_lanes = _mm256_set1_epi64x(key_word as i64);
    let mut same_places = 0_u64;
    let mut key_index = 0;
    while key_index + WIDE_ROWS <= key_count {
        // Safety: only the keys there are, of the caller's promise.
        let key_lanes = unsafe { _mm256_loadu_si256(key_start.add(key_index).cast()) };
        let same_lanes = _mm256_cmpeq_epi64(key_lanes, word_lanes);
        let lane_bits = _mm256_movemask_pd(_mm256_castsi256_pd(same_lanes)) as u64;
        same_places |= lane_bits << key_index;
        key_index += WIDE_ROWS;
    }
    while key_index < key_count {
        // Safety: as above.
        let is_same = unsafe { *key_start.add(key_index) } == key_word;
        same_places |= u64::from(is_same) << key_index;
        key_index += 1;
    }
    (same_places != 0).then(|| same_places.trailing_zeros() as usize)
}

/// Writes keys for a new table, four at once as [`find_key_word`] reads
/// them: a processor waits for what was written in smaller parts.
///
/// # Safety
/// `key_start` has room for them; a processor that has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
pub(super) unsafe fn copy_key_words(key_words: &[u64], key_start: *mut u64) {
    let copy_four = |first_index: usize| {
        // Safety: four keys that are there, and room for them; nothing else
        // is touched.
        unsafe {
            let mut four_lanes = _mm256_loadu_si256(key_words.as_ptr().add(first_index).cast());
            // Said to be another value than was read: a loop that copies is
            // made a call of `memcpy` otherwise, which writes less at once.
            core::arch::asm!(
                "/* {four_lanes} */",
                four_lanes = inout(ymm_reg) four_lanes,
                options(pure, nomem, nostack, preserves_flags),
            );
            _mm256_storeu_si256(key_start.add(first_index).cast(), four_lanes);
        }
    };
    let Some(last_index) = key_words.len().checked_sub(WIDE_ROWS) else {
        for (word_index, &key_word) in key_words.iter().enumerate().take(WIDE_ROWS - 1) {
            // Safety: the caller's promise.
            unsafe { key_start.add(word_index).write_volatile(key_word) };
        }
        return;
    };
    let mut first_index = 0;
    while first_index < last_index {
        copy_four(first_index);
        first_index += WIDE_ROWS;
    }
    // The last four, some of them again.
    copy_four(last_index);
}

/// How many keys are compared in one step.
const WIDE_WORDS: usize = 8;

/// A word in half as many bits, in the first half of each lane: two keys
/// that differ seldom have the same one, small whole numbers and strings of
/// up to three bytes never do.
#[target_feature(enable = "avx2")]
#[inline]
fn fold_words(key_words: __m256i) -> __m256i {
    _mm256_xor_si256(key_words, _mm256_srli_epi64::<29>(key_words))
}

/// The lanes in which a step's keys are the same as those of any of the
/// eight others: joined in pairs, as in a row each would wait for the one
/// before it.
#[target_feature(enable = "avx2")]
#[inline]
fn compare_turned(key_lanes: __m256i, turned_lanes: &[__m256i; WIDE_WORDS]) -> __m256i {
    let compare_pair = |lane_index: usize| {
        _mm256_or_si256(
            _mm256_cmpeq_epi32(key_lanes, turned_lanes[lane_index]),
            _mm256_cmpeq_epi32(key_lanes, turned_lanes[lane_index + 1]),
        )
    };
    _mm256_or_si256(
        _mm256_or_si256(compare_pair(0), compare_pair(2)),
        _mm256_or_si256(compare_pair(4), compare_pair(6)),
    )
}

/// Whether each of these keys of one kind is greater than the one before
/// it, as the keys of most lists that were numbered or named in a loop are:
/// whole numbers by what they are, strings by their length, and those as
/// long by their bytes.
///
/// # Safety
/// `key_start` is so many keys; a processor that has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
pub(super) unsafe fn has_rising_words(
    key_start: *const u64,
    key_count: usize,
    is_text: bool,
) -> bool {
    // A packed string's word turned around has its length first, and then
    // its bytes from the first on.
    let word_bytes = if is_text {
        _mm_set_epi64x(0x08090A0B0C0D0E0F, 0x0001020304050607)
    } else {
        _mm_set_epi64x(0x0F0E0D0C0B0A0908, 0x0706050403020100)
    };
    let word_bytes = _mm256_broadcastsi128_si256(word_bytes);
    let mut last_lanes = _mm256_set1_epi64x(i64::MIN);
    let mut rising_lanes = _mm256_set1_epi64x(-1);
    let four_count = key_count / WIDE_ROWS;
    for four_index in 0..four_count {
        // Safety: only the keys there are, of the caller's promise.
        let key_words = unsafe { _mm256_loadu_si256(key_start.add(four_index * WIDE_ROWS).cast()) };
        let key_lanes = _mm256_shuffle_epi8(key_words, word_bytes);
        // The last key of the four before, then the first three of these.
        let earlier_lanes = _mm256_alignr_epi8::<8>(
            key_lanes,
            _mm256_permute2x128_si256::<0x21>(last_lanes, key_lanes),
        );
        let greater_lanes = _mm256_cmpgt_epi64(key_lanes, earlier_lanes);
        rising_lanes = _mm256_and_si256(rising_lanes, greater_lanes);
        last_lanes = key_lanes;
    }
    let mut is_rising = _mm256_movemask_epi8(rising_lanes) == -1;
    for key_index in (four_count * WIDE_ROWS).max(1)..key_count {
        // Safety: as above.
        let [earlier_key, own_key] = unsafe { *key_start.add(key_index - 1).cast::<[u64; 2]>() }
            .map(|key_word| {
                if is_text {
                    key_word.swap_bytes()
                } else {
                    key_word
                }
            })
            .map(u64::cast_signed);
        is_rising &= own_key > earlier_key;
    }
    is_rising
}

/// Whether no two of these keys of one kind (`is_text`: packed strings) are
/// the same: at once when they rise.
///
/// # Safety
/// As for [`has_unlike_words`].
#[target_feature(enable = "avx2")]
#[inline]
pub(super) unsafe fn has_apart_words(
    key_start: *const u64,
    key_count: usize,
    is_text: bool,
) -> bool {
    // Safety: the caller's promise.
    unsafe {
        has_rising_words(key_start, key_count, is_text) || has_unlike_words(key_start, key_count)
    }
}

/// Whether no two of these keys of one kind are the same, with no jump on
/// what they are: the eight of each step are compared with one
/// another, and with all before them, turned by one after the other. They
/// are read as
/// [`TableFiller::write_rows`] wrote them, four at once: a processor has
/// those at hand, and would wait for its memory to read at once what was
/// written one by one, as the hashes are. Two that differ may be taken for
/// the same one ([`fold_words`]).
///
/// # Safety
/// `key_start` is so many keys, at most [`MOST_COMPARED_KEYS`]; a processor
/// that has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
pub(super) unsafe fn has_unlike_words(key_start: *const u64, key_count: usize) -> bool {
    let read_four = |first_index: usize| {
        // Safety: only the keys there are, of the caller's promise.
        unsafe {
            if first_index + WIDE_ROWS <= key_count {
                return fold_words(_mm256_loadu_si256(key_start.add(first_index).cast()));
            }
            let read_key = |key_index: usize| {
                if key_index < key_count {
                    *key_start.add(key_index) as i64
                } else {
                    // Another one for each place with no key.
                    0xFFFF_FF00 + key_index as i64
                }
            };
            fold_words(_mm256_setr_epi64x(
                read_key(first_index),
                read_key(first_index + 1),
                read_key(first_index + 2),
                read_key(first_index + 3),
            ))
        }
    };
    let mut key_steps = [MaybeUninit::<__m256i>::uninit(); MOST_COMPARED_KEYS / WIDE_WORDS];
    let mut same_lanes = _mm256_setzero_si256();
    for step_index in 0..key_count.div_ceil(WIDE_WORDS) {
        let first_index = step_index * WIDE_WORDS;
        let key_lanes = _mm256_castps_si256(_mm256_shuffle_ps::<0b10_00_10_00>(
            _mm256_castsi256_ps(read_four(first_index)),
            _mm256_castsi256_ps(read_four(first_index + WIDE_ROWS)),
        ));
        let crossed_lanes = _mm256_permute2x128_si256::<1>(key_lanes, key_lanes);
        let turned_lanes = [
            _mm256_shuffle_epi32::<0b00_11_10_01>(key_lanes),
            _mm256_shuffle_epi32::<0b01_00_11_10>(key_lanes),
            _mm256_shuffle_epi32::<0b10_01_00_11>(key_lanes),
            crossed_lanes,
            _mm256_shuffle_epi32::<0b00_11_10_01>(crossed_lanes),
            _mm256_shuffle_epi32::<0b01_00_11_10>(crossed_lanes),
            _mm256_shuffle_epi32::<0b10_01_00_11>(crossed_lanes),
            key_lanes,
        ];
        // With one another: of two turns that bring the same two keys
        // together, one.
        for turn_index in [0, 1, 3, 4, 5] {
            let now_same = _mm256_cmpeq_epi32(key_lanes, turned_lanes[turn_index]);
            same_lanes = _mm256_or_si256(same_lanes, now_same);
        }
        for held_step in &key_steps[..step_index] {
            // Safety: written by the steps before this one.
            let held_lanes = unsafe { held_step.assume_init() };
            let now_same = compare_turned(held_lanes, &turned_lanes);
            same_lanes = _mm256_or_si256(same_lanes, now_same);
        }
        key_steps[step_index].write(key_lanes);
    }
    _mm256_testz_si256(same_lanes, same_lanes) != 0
}

/// The hash of a key that is a whole number, or a packed string's word.
#[inline(always)]
fn hash_table_word<const IS_TEXT: bool>(hash_seed: (u64, u64), key_word: u64) -> u32 {
    if IS_TEXT {
        TableKey::hash_word(hash_seed, key_word).key_hash
    } else {
        TableKey::hash_number(hash_seed, key_word as i64).key_hash
    }
}

/// A key as a table keeps it.
#[derive(Clone, Copy)]
pub struct TableKey {
    /// The whole number, or the word of a packed string
    /// ([`crate::key_texts`]).
    key_word: u64,
    key_hash: u32,
}

/// The number, of which the compiler knows nothing any more: it makes no
/// jumps on what the number was worked out from. The processor could not
/// guess them.
#[inline(always)]
pub fn hide_number(mut known_number: u32) -> u32 {
    // Safety: no instruction at all.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!(
            "/* {0:e} */",
            inout(reg) known_number,
            options(pure, nomem, nostack, preserves_flags)
        );
    }
    known_number
}

/// [`hide_number`] of 64 bits.
#[inline(always)]
pub fn hide_word(mut known_word: u64) -> u64 {
    // Safety: no instruction at all.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!(
            "/* {0} */",
            inout(reg) known_word,
            options(pure, nomem, nostack, preserves_flags)
        );
    }
    known_word
}

impl TableKey {
    /// That of a value: a whole number, or a short string that starts with
    /// a letter; `None` for any other.
    #[inline(always)]
    pub fn create_key(hash_seed: (u64, u64), key_item: &ItemValue) -> Option<TableKey> {
        if let Some(key_number) = key_item.view_integer() {
            Some(TableKey::hash_number(hash_seed, key_number))
        } else {
            let key_word = key_item.read_letter_word()?;
            Some(TableKey::hash_word(hash_seed, key_word))
        }
    }

    #[inline(always)]
    pub fn hash_number(hash_seed: (u64, u64), key_number: i64) -> TableKey {
        TableKey {
            key_word: key_number as u64,
            key_hash: hash_array_key(hash_seed, ArrayKey::WholeNumber(key_number)),
        }
    }

    #[inline(always)]
    fn hash_word(hash_seed: (u64, u64), key_word: u64) -> TableKey {
        TableKey {
            key_word,
            key_hash: hash_key_word(hash_seed, key_word) | TEXT_KEY_FLAG,
        }
    }
}

impl<'array> ArrayView<'array> {
    /// Whether the array has the key of this word, that of a packed string
    /// ([`crate::key_texts`]).
    #[allow(dead_code)]
    #[cfg_attr(all(nphp_runtime, not(nphp_takes_spares)), inline(never))]
    #[cfg_attr(any(not(nphp_runtime), nphp_takes_spares), inline(always))]
    pub fn has_word_key(self, key_word: u64) -> bool {
        self.has_table_key::<true>(key_word)
    }

    /// Whether the array has a whole number as a key.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn has_whole_key(self, key_number: i64) -> bool {
        if self.is_list() {
            return usize::try_from(key_number).is_ok_and(|place_index| {
                self.read_place_items()
                    .get(place_index)
                    .is_some_and(|place_item| !place_item.is_unset())
            });
        }
        self.has_table_key::<false>(key_number as u64)
    }

    /// Whether [`Self::find_word_place`] finds the key. The processor can't
    /// guess whether an array has it: four places of the index are looked
    /// at together, by the hashes, and nothing jumps on what is in them but
    /// the end of the search, which is nearly always there.
    #[inline(always)]
    fn has_table_key<const IS_TEXT: bool>(self, key_word: u64) -> bool {
        let array_header = self.find_header();
        let other_mark = if IS_TEXT {
            NUMBER_KEYS_MARK
        } else {
            TEXT_KEYS_MARK
        };
        if self.is_list()
            || array_header.key_marks & other_mark != 0
            || array_header.used_count == 0
        {
            return false;
        }
        let room_count = array_header.room_count;
        if room_count > MOST_BYTE_ROOM {
            return self.has_word_apart::<IS_TEXT>(key_word);
        }
        let TableKey { key_hash, .. } = if IS_TEXT {
            TableKey::hash_word(self.find_seed(), key_word)
        } else {
            TableKey::hash_number(self.find_seed(), key_word as i64)
        };
        let index_mask = find_index_count(room_count) - 1;
        let mut index_position = key_hash & index_mask;
        let index_start = self.find_index();
        // The hash of the place a number of the index stands for: of 0, the
        // four bytes before the hashes, which belong to the last key.
        let hash_start = self.find_hashes().wrapping_sub(1);
        let mut found_number = 0;
        loop {
            // Its highest bit is set by a 0 in the index.
            let mut end_bits = 0;
            for _ in 0..4 {
                // Safety: the mask keeps the position in the index, of a
                // byte for each; its places are 0 or one more than a place
                // in use, and there is room for a key at least.
                unsafe {
                    let place_number = u32::from(*index_start.add(index_position as usize));
                    let place_hash = *hash_start.wrapping_add(place_number as usize);
                    found_number |= select_unpredictable(place_hash == key_hash, place_number, 0);
                    end_bits |= place_number.wrapping_sub(1);
                }
                index_position = (index_position + 1) & index_mask;
            }
            if found_number | end_bits >> 31 != 0 {
                break;
            }
        }
        // Two places with one hash make a number that may be no place.
        if found_number > array_header.used_count {
            return self.has_word_apart::<IS_TEXT>(key_word);
        }
        let found_number = hide_number(found_number);
        let is_found = found_number != 0;
        // Safety: a place in use: the first one when none is found.
        let is_other = unsafe {
            let place_index = found_number as usize - usize::from(is_found);
            (*self.find_keys().add(place_index) != key_word)
                | (*self.find_items().add(place_index)).is_unset()
        };
        // Two keys of one hash, or an element taken out.
        if hide_number(u32::from(is_found & is_other)) != 0 {
            return self.has_word_apart::<IS_TEXT>(key_word);
        }
        is_found
    }

    /// [`Self::has_table_key`] of a large table, of two keys with one hash
    /// or of an element taken out.
    #[cold]
    #[inline(never)]
    fn has_word_apart<const IS_TEXT: bool>(self, key_word: u64) -> bool {
        if IS_TEXT {
            self.find_word_apart(key_word).is_ok()
        } else {
            self.find_word_place::<false>(key_word).is_ok()
        }
    }

    /// [`Self::find_word_place`] of a packed string, in one copy for a
    /// compiled program.
    #[allow(dead_code)]
    #[cfg_attr(all(nphp_runtime, not(nphp_takes_spares)), inline(never))]
    #[cfg_attr(any(not(nphp_runtime), nphp_takes_spares), inline(always))]
    fn find_word_apart(self, key_word: u64) -> Result<usize, MissedKey> {
        self.find_word_place::<true>(key_word)
    }

    /// The place of a table's element whose key is a whole number, or the
    /// packed string of this word when `IS_TEXT`: by its hash, with nothing
    /// looked at that was found before. A list has none.
    #[inline(always)]
    pub fn find_word_place<const IS_TEXT: bool>(self, key_word: u64) -> Result<usize, MissedKey> {
        let array_header = self.find_header();
        let other_mark = if IS_TEXT {
            NUMBER_KEYS_MARK
        } else {
            TEXT_KEYS_MARK
        };
        let table_key = if IS_TEXT {
            TableKey::hash_word(self.find_seed(), key_word)
        } else {
            TableKey::hash_number(self.find_seed(), key_word as i64)
        };
        let mut missed_key = MissedKey {
            key_hash: table_key.key_hash,
            index_position: 0,
        };
        if self.is_list()
            || array_header.key_marks & other_mark != 0
            || array_header.room_count == 0
        {
            return Err(missed_key);
        }
        if let Some(place_index) = self.find_unmade_word(key_word, IS_TEXT) {
            return Ok(place_index);
        }
        let room_count = array_header.room_count;
        let index_mask = find_index_count(room_count) - 1;
        let mut index_position = table_key.key_hash & index_mask;
        loop {
            // Safety: the mask keeps the position in the index, whose
            // places are 0 or one more than a place in use.
            unsafe {
                let place_number =
                    read_index_place(self.find_index_start(), room_count, index_position) as usize;
                if place_number == 0 {
                    missed_key.index_position = index_position;
                    return Err(missed_key);
                }
                let place_index = place_number - 1;
                if *self.find_keys().add(place_index) == key_word
                    && *self.find_hashes().add(place_index) == table_key.key_hash
                    && !(*self.find_items().add(place_index)).is_unset()
                {
                    return Ok(place_index);
                }
            }
            index_position = (index_position + 1) & index_mask;
        }
    }

    /// The element of a string that is packed as a key into `key_word`,
    /// kept as the last one found or missed as other searches do.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_packed_text(self, key_word: u64, key_bytes: &[u8]) -> Option<&'array ItemValue> {
        let searched_key = ByteKey::create_key(key_bytes);
        match self.find_word_apart(key_word) {
            Ok(place_index) => {
                self.write_text_hint(searched_key, place_index);
                self.find_place_value(place_index)
            }
            Err(missed_key) => {
                if !self.lacks_text_keys() {
                    self.keep_last_miss(searched_key, missed_key);
                }
                None
            }
        }
    }
}

impl ArrayValue {
    /// [`Self::add_plain_key`] in an array with no block of its own.
    #[inline(never)]
    fn add_first_key(
        &mut self,
        key_item: &ItemValue,
        item_value: ItemValue,
    ) -> Result<(), ItemValue> {
        let next_key = self.find_view().find_header().next_key;
        let (array_key, key_text) = match key_item.view_integer() {
            // The keys 1 to 7 make a list: the usual way does.
            Some(1..FIRST_PHP_KEY) => return Err(item_value),
            Some(key_number) => (ArrayKey::WholeNumber(key_number), None),
            None => match key_item.read_letter_word() {
                // Its bytes are asked for no more: the word has them.
                Some(key_word) => (ArrayKey::TextKey(b""), Some(KeyText::hold_packed(key_word))),
                None => return Err(item_value),
            },
        };
        if next_key != NO_NEXT_KEY {
            return Err(item_value);
        }
        let hash_seed = find_hash_seed();
        let key_hash = match (array_key, &key_text) {
            (_, Some(key_text)) => TableKey::hash_word(hash_seed, key_text.read_word()).key_hash,
            _ => hash_array_key(hash_seed, array_key),
        };
        self.insert_first((array_key, key_hash), key_text, item_value)
    }

    /// `key => value` in a small table that is being written, with room for
    /// it: the key hashed once and the index walked once, with nothing
    /// asked about the rest of the array. The value back, with nothing
    /// done, for any other array, for a key that is neither a whole number
    /// nor a short string that starts with a letter, and for one the table
    /// has.
    #[inline(always)]
    pub fn add_plain_key(
        &mut self,
        key_item: &ItemValue,
        item_value: ItemValue,
    ) -> Result<(), ItemValue> {
        let array_header = self.header_address.as_ptr();
        // Safety: the array's header; then a table nothing else uses, with
        // room for one more place, whose index has a byte for each
        // position and one that is free.
        unsafe {
            let used_count = (*array_header).used_count;
            let room_count = (*array_header).room_count;
            if (*array_header).use_count != 1
                || (*array_header).block_form != TABLE_FORM
                || used_count >= room_count
                || room_count > MOST_BYTE_ROOM
            {
                if room_count == 0 && (*array_header).block_form == LIST_FORM {
                    return self.add_first_key(key_item, item_value);
                }
                return Err(item_value);
            }
            let hash_seed = find_hash_seed();
            let Some(table_key) = TableKey::create_key(hash_seed, key_item) else {
                return Err(item_value);
            };
            let array_view = self.find_view();
            let (item_start, key_start) = (array_view.find_items(), array_view.find_keys());
            let (hash_start, index_start) = (array_view.find_hashes(), array_view.find_index());
            let index_mask = find_index_count(room_count) - 1;
            let mut index_position = table_key.key_hash & index_mask;
            loop {
                let place_number = *index_start.add(index_position as usize);
                if place_number == 0 {
                    break;
                }
                let place_index = usize::from(place_number) - 1;
                if *key_start.add(place_index) == table_key.key_word
                    && *hash_start.add(place_index) == table_key.key_hash
                {
                    return Err(item_value);
                }
                index_position = (index_position + 1) & index_mask;
            }
            forget_last_miss();
            let place_index = used_count as usize;
            item_start.add(place_index).write(item_value);
            *key_start.add(place_index) = table_key.key_word;
            *hash_start.add(place_index) = table_key.key_hash;
            *index_start.add(index_position as usize) = used_count as u8 + 1;
            (*array_header).used_count = used_count + 1;
            (*array_header).element_count += 1;
            // Of a table with no place yet both are true.
            let mut key_marks = (*array_header).key_marks;
            if used_count == 0 {
                key_marks |= NUMBER_KEYS_MARK | TEXT_KEYS_MARK;
            }
            if is_text_hash(table_key.key_hash) {
                key_marks &= !NUMBER_KEYS_MARK;
            } else {
                key_marks &= !TEXT_KEYS_MARK;
                let key_number = table_key.key_word as i64;
                if key_number >= (*array_header).next_key {
                    (*array_header).next_key = key_number.saturating_add(1);
                }
                // The read that follows a write finds it at once.
                array_view.write_place_hint(key_number, place_index);
            }
            (*array_header).key_marks = key_marks;
            Ok(())
        }
    }
}

#[cfg(not(nphp_runtime))]
impl ArrayValue {
    /// `[<key> => <value>, …]` in the place of this small table, when
    /// nothing else uses it: its elements let go of, the new ones written
    /// with nothing asked about the table for each. `false`, with nothing
    /// done, for any other array, for more elements than the first room
    /// has, for a key [`Self::add_plain_key`] does not know, one that is
    /// there twice, and where `read_element` gives none: its values have no
    /// block.
    #[inline(always)]
    pub fn refill_table(
        &mut self,
        element_count: usize,
        mut read_element: impl FnMut(usize) -> Option<(TableKey, SplitValue)>,
    ) -> bool {
        const MOST_ELEMENTS: usize = FIRST_ROOM as usize;
        const _: () = assert!(FIRST_ROOM <= MOST_BYTE_ROOM && find_index_count(FIRST_ROOM) == 8);
        if element_count > MOST_ELEMENTS {
            return false;
        }
        let mut new_elements = [const { core::mem::MaybeUninit::uninit() }; MOST_ELEMENTS];
        for (element_index, new_element) in new_elements[..element_count].iter_mut().enumerate() {
            let Some(table_element) = read_element(element_index) else {
                return false;
            };
            new_element.write(table_element);
        }
        // Safety: written above.
        let read_new = |element_index: usize| unsafe {
            new_elements.get_unchecked(element_index).assume_init_ref()
        };
        for later_index in 1..element_count {
            for earlier_index in 0..later_index {
                let (later_key, earlier_key) =
                    (&read_new(later_index).0, &read_new(earlier_index).0);
                if later_key.key_word == earlier_key.key_word
                    && later_key.key_hash == earlier_key.key_hash
                {
                    return false;
                }
            }
        }
        // A table written in the script has the room its elements take.
        let room_count = self.find_view().find_header().room_count;
        if (room_count as usize) < element_count
            || room_count > FIRST_ROOM
            || !self.release_contents(true)
        {
            return false;
        }
        let array_view = self.find_view();
        // Safety: a block of ours of this form and room, which holds
        // nothing; its index has more positions than there are elements,
        // so each search ends.
        unsafe {
            let (item_start, key_start) = (array_view.find_items(), array_view.find_keys());
            let (hash_start, index_start) =
                (array_view.find_hashes(), array_view.find_index_start());
            clear_index_bytes(index_start, find_index_size(room_count));
            let index_count = find_index_count(room_count);
            let index_mask = index_count - 1;
            // The positions that have a place, a bit each: those of an index
            // of fewer than 8 again and again, so that the first free one
            // from any on is found with no jump, which nothing could guess.
            let position_bits = (0xFF_u32 / ((1 << index_count) - 1)) as u8;
            let mut taken_bits = 0u8;
            let mut next_key = NO_NEXT_KEY;
            let mut key_marks = NUMBER_KEYS_MARK | TEXT_KEYS_MARK;
            for element_index in 0..element_count {
                let (table_key, item_value) = read_new(element_index);
                item_value.copy_plain(item_start.add(element_index));
                *key_start.add(element_index) = table_key.key_word;
                *hash_start.add(element_index) = table_key.key_hash;
                let first_position = table_key.key_hash & index_mask;
                let free_distance = (!taken_bits.rotate_right(first_position)).trailing_zeros();
                let index_position = (first_position + free_distance) & index_mask;
                taken_bits |= position_bits << index_position;
                *index_start.add(index_position as usize) = element_index as u8 + 1;
                if is_text_hash(table_key.key_hash) {
                    key_marks &= !NUMBER_KEYS_MARK;
                } else {
                    key_marks &= !TEXT_KEYS_MARK;
                    let key_number = table_key.key_word as i64;
                    if key_number >= next_key {
                        next_key = key_number.saturating_add(1);
                    }
                    // The read that follows a write finds it at once.
                    array_view
                        .find_place_hint(key_number)
                        .store(element_index as u16, core::sync::atomic::Ordering::Relaxed);
                }
            }
            self.header_address.as_ptr().write(ArrayHeader {
                use_count: 1,
                block_kind: ARRAY_KIND,
                block_form: TABLE_FORM,
                key_marks,
                collector_marks: 0,
                element_count: element_count as u32,
                used_count: element_count as u32,
                room_count,
                pointer_place: 0,
                next_key,
            });
        }
        true
    }
}

/// The table being filled. Dropped before [`TableFiller::finish_table`], it
/// lets go of what it holds.
pub struct TableFiller {
    pub(super) array_value: ArrayValue,
    pub(super) item_start: *mut ItemValue,
    pub(super) key_start: *mut u64,
    pub(super) hash_start: *mut u32,
    pub(super) index_start: *mut u8,
    pub(super) index_mask: u32,
    pub(super) room_count: u32,
    pub(super) used_count: u32,
    /// The last [`ArrayHeader::next_key`] and [`ArrayHeader::key_marks`].
    pub(super) next_key: i64,
    pub(super) key_marks: u8,
    pub(super) hash_seed: (u64, u64),
}

impl TableFiller {
    /// A table with room for `first_count` keys, which grows for more;
    /// `None` past a memory limit.
    #[inline(always)]
    pub fn create_filler(first_count: usize) -> Option<TableFiller> {
        let first_room = first_count.max(FIRST_ROOM as usize);
        ArrayValue::create_given(true, first_room).map(TableFiller::fill_table)
    }

    /// [`Self::create_filler`] of a table whose block may still have the
    /// values of another ([`ArrayValue::open_given`]).
    #[inline(always)]
    pub(super) fn open_filler(first_count: usize) -> Option<(TableFiller, HeldItems)> {
        let first_room = first_count.max(FIRST_ROOM as usize);
        let (array_value, held_items) = ArrayValue::open_given(true, first_room)?;
        Some((TableFiller::fill_table(array_value), held_items))
    }

    #[inline(always)]
    fn fill_table(array_value: ArrayValue) -> TableFiller {
        let mut table_filler = TableFiller {
            array_value,
            item_start: core::ptr::null_mut(),
            key_start: core::ptr::null_mut(),
            hash_start: core::ptr::null_mut(),
            index_start: core::ptr::null_mut(),
            index_mask: 0,
            room_count: 0,
            used_count: 0,
            next_key: NO_NEXT_KEY,
            key_marks: NUMBER_KEYS_MARK | TEXT_KEYS_MARK,
            hash_seed: find_hash_seed(),
        };
        table_filler.find_parts();
        table_filler
    }

    #[inline(always)]
    fn find_parts(&mut self) {
        let array_view = self.array_value.find_view();
        self.item_start = array_view.find_items();
        self.key_start = array_view.find_keys();
        self.hash_start = array_view.find_hashes();
        self.index_start = array_view.find_index_start();
        self.room_count = array_view.find_header().room_count;
        self.index_mask = find_index_count(self.room_count) - 1;
    }

    #[inline(always)]
    pub fn hash_number(&self, key_number: i64) -> TableKey {
        TableKey::hash_number(self.hash_seed, key_number)
    }

    /// The key of a packed string, by its word.
    #[inline(always)]
    pub fn hash_word(&self, key_word: u64) -> TableKey {
        TableKey::hash_word(self.hash_seed, key_word)
    }

    #[inline(always)]
    pub fn hash_key<const IS_TEXT: bool>(&self, key_word: u64) -> TableKey {
        if IS_TEXT {
            self.hash_word(key_word)
        } else {
            self.hash_number(key_word as i64)
        }
    }

    /// The value of a key that is there, or the position of the index its
    /// place goes to.
    #[inline(always)]
    pub fn find_item(&mut self, table_key: TableKey) -> Result<&mut ItemValue, u32> {
        self.find_place(table_key)
            // Safety: a place in use.
            .map(|place_index| unsafe { &mut *self.item_start.add(place_index) })
    }

    #[inline(always)]
    fn find_place(&self, table_key: TableKey) -> Result<usize, u32> {
        let has_wide_index = self.room_count > MOST_BYTE_ROOM;
        let mut index_position = table_key.key_hash & self.index_mask;
        loop {
            // Safety: the mask keeps the position in the index, whose
            // places are 0 or one more than a place in use. The bit of the
            // hash that says so tells a string from a number.
            unsafe {
                let place_number = if has_wide_index {
                    read_index_place(self.index_start, self.room_count, index_position)
                } else {
                    u32::from(*self.index_start.add(index_position as usize))
                };
                if place_number == 0 {
                    return Err(index_position);
                }
                let place_index = place_number as usize - 1;
                if *self.key_start.add(place_index) == table_key.key_word
                    && *self.hash_start.add(place_index) == table_key.key_hash
                {
                    return Ok(place_index);
                }
            }
            index_position = (index_position + 1) & self.index_mask;
        }
    }

    /// Adds the key [`Self::find_item`] did not find, at the position it
    /// gave; `false` past a memory limit.
    #[inline(always)]
    pub fn add_item(
        &mut self,
        table_key: TableKey,
        index_position: u32,
        item_value: ItemValue,
    ) -> bool {
        let mut index_position = index_position;
        if self.used_count == self.room_count {
            let Some(new_position) = self.grow_table(table_key) else {
                return false;
            };
            index_position = new_position;
        }
        let place_index = self.used_count as usize;
        // Safety: there is room for one more place, and the position is a
        // free one of the index.
        unsafe {
            self.item_start.add(place_index).write(item_value);
            *self.key_start.add(place_index) = table_key.key_word;
            *self.hash_start.add(place_index) = table_key.key_hash;
            write_index_place(
                self.index_start,
                self.room_count,
                index_position,
                (table_key.key_hash, self.used_count + 1),
            );
            self.used_count += 1;
        }
        if is_text_hash(table_key.key_hash) {
            self.key_marks &= !NUMBER_KEYS_MARK;
        } else {
            self.key_marks &= !TEXT_KEYS_MARK;
            let key_number = table_key.key_word as i64;
            if key_number >= self.next_key {
                self.next_key = key_number.saturating_add(1);
            }
        }
        true
    }

    /// Gives the key each row has at the second place of `like_rows` a use
    /// of its value at the first, as writing one after the other does: for
    /// the first of the rows, while they are like the ones known and have
    /// keys of a kind, strings [`ItemValue::read_letter_word`] takes when
    /// `IS_TEXT`, or whole numbers. Gives how many rows it took: none in a
    /// table of more than [`MOST_BYTE_ROOM`] places, nor when the first key
    /// of a table is 0, of which the ordinary way makes a list. On its own,
    /// so that the processor's registers hold what each row needs.
    ///
    /// # Safety
    /// The table has room for a key more for each row.
    #[inline(never)]
    pub unsafe fn add_rows<const IS_TEXT: bool>(
        &mut self,
        row_items: &[ItemValue],
        like_rows: &LikeRows<'_, 2>,
    ) -> usize {
        if self.room_count > MOST_BYTE_ROOM {
            return 0;
        }
        if !IS_TEXT && self.used_count == 0 {
            let first_row = row_items
                .first()
                .and_then(|row_item| like_rows.read_row(row_item));
            if first_row.is_none_or(|[_, key_item]| key_item.view_integer() == Some(0)) {
                return 0;
            }
        }
        let (item_start, key_start) = (self.item_start, self.key_start);
        let (hash_start, index_start) = (self.hash_start, self.index_start);
        let (index_mask, hash_seed) = (self.index_mask, self.hash_seed);
        let mut place_index = self.used_count as usize;
        let mut most_number = i64::MIN;
        let mut taken_count = 0;
        if row_items.len() >= FEWEST_WIDE_ROWS && has_fused_path() {
            // Safety: the caller's promise; the processor has AVX2.
            taken_count = unsafe { self.add_rows_widely::<IS_TEXT>(row_items, like_rows) };
            for added_index in place_index..place_index + taken_count {
                // Safety: the places just written.
                most_number = most_number.max(unsafe { *key_start.add(added_index) } as i64);
            }
            place_index += taken_count;
        }
        'row_loop: for row_item in &row_items[taken_count..] {
            let Some([column_value, key_item]) = like_rows.read_row(row_item) else {
                break;
            };
            let read_key = if IS_TEXT {
                key_item.read_settled_word()
            } else {
                key_item.view_integer().map(|key_number| key_number as u64)
            };
            let Some(key_word) = read_key else {
                break;
            };
            taken_count += 1;
            let key_hash = hash_table_word::<IS_TEXT>(hash_seed, key_word);
            let mut index_position = key_hash & index_mask;
            // Safety: the caller's promise; the index has one byte for each
            // position, and is never full.
            unsafe {
                loop {
                    let place_number = usize::from(*index_start.add(index_position as usize));
                    if place_number == 0 {
                        break;
                    }
                    if *key_start.add(place_number - 1) == key_word
                        && *hash_start.add(place_number - 1) == key_hash
                    {
                        (*item_start.add(place_number - 1)).write_over(column_value.clone());
                        continue 'row_loop;
                    }
                    index_position = (index_position + 1) & index_mask;
                }
                copy_new_item(column_value, item_start.add(place_index));
                *key_start.add(place_index) = key_word;
                *hash_start.add(place_index) = key_hash;
                place_index += 1;
                *index_start.add(index_position as usize) = place_index as u8;
            }
            if !IS_TEXT {
                most_number = most_number.max(key_word as i64);
            }
        }
        self.used_count = place_index as u32;
        if taken_count != 0 {
            self.keep_kind::<IS_TEXT>(most_number);
        }
        taken_count
    }

    /// The first of [`Self::add_rows`], four rows a step, up to the first
    /// whose key the table has: each takes a place, which is not counted
    /// yet. The index is written after all the rest, so that the processor's
    /// registers hold what each of the two loops needs.
    ///
    /// # Safety
    /// As its own; an index with a byte for each position, and a processor
    /// that has AVX2.
    #[inline(always)]
    unsafe fn add_rows_widely<const IS_TEXT: bool>(
        &mut self,
        row_items: &[ItemValue],
        like_rows: &LikeRows<'_, 2>,
    ) -> usize {
        // Safety: the caller's promise; the places written have a hash.
        unsafe {
            let mut written_count = self.write_rows::<IS_TEXT>(row_items, like_rows);
            if cfg!(not(nphp_borrows_lists)) && self.used_count == 0 {
                let last_rows = &row_items[written_count..];
                if last_rows.len() < WIDE_ROWS {
                    written_count +=
                        self.write_last_rows::<IS_TEXT>((written_count, last_rows), like_rows);
                }
                if written_count == row_items.len()
                    && matches!(written_count, 2..=MOST_COMPARED_KEYS)
                    && self.keep_apart_keys::<IS_TEXT>(written_count)
                {
                    return written_count;
                }
            }
            let taken_count = self.write_index::<IS_TEXT>(written_count);
            for item_index in taken_count..written_count {
                // Those after the key that is there already.
                let place_index = self.used_count as usize + item_index;
                drop(ItemValue::take_from(self.item_start.add(place_index)));
            }
            taken_count
        }
    }

    /// The keys, hashes and values of the first of the rows in the places
    /// after those in use, four rows a step: how many are like the ones
    /// known.
    ///
    /// # Safety
    /// As [`Self::add_rows_widely`]'s.
    #[target_feature(enable = "avx2")]
    #[inline(never)]
    unsafe fn write_rows<const IS_TEXT: bool>(
        &self,
        row_items: &[ItemValue],
        like_rows: &LikeRows<'_, 2>,
    ) -> usize {
        let first_place = self.used_count as usize;
        let mut written_count = 0;
        // Safety: the caller's promise.
        unsafe {
            let item_start = self.item_start.add(first_place);
            let key_start = self.key_start.add(first_place);
            for row_items in row_items.as_chunks::<WIDE_ROWS>().0 {
                let Some(block_starts) = like_rows.read_blocks(row_items) else {
                    break;
                };
                let row_values = block_starts.map(|block_start| like_rows.read_values(block_start));
                let new_keys = key_start.add(written_count);
                if IS_TEXT {
                    let key_items = row_values.map(|[_, key_item]| key_item);
                    let Some(key_words) = ItemValue::read_four_words(key_items) else {
                        break;
                    };
                    _mm256_storeu_si256(new_keys.cast(), key_words);
                } else {
                    let key_items = row_values.map(|[_, key_item]| key_item);
                    if key_items
                        .iter()
                        .any(|key_item| key_item.view_integer().is_none())
                    {
                        break;
                    }
                    let [first_key, second_key, third_key, last_key] =
                        key_items.map(|key_item| key_item.read_number_bits());
                    // In one write, as they are read again.
                    let key_words = _mm256_setr_epi64x(first_key, second_key, third_key, last_key);
                    _mm256_storeu_si256(new_keys.cast(), key_words);
                }
                copy_new_items(
                    row_values.map(|[column_value, _]| column_value),
                    item_start.add(written_count),
                );
                written_count += WIDE_ROWS;
            }
        }
        written_count
    }

    /// The keys and values of the rows after those [`Self::write_rows`]
    /// took, fewer than one step of it, in a table with no key in use yet:
    /// how many are like the ones known.
    ///
    /// # Safety
    /// As [`Self::add_rows_widely`]'s.
    #[inline(always)]
    unsafe fn write_last_rows<const IS_TEXT: bool>(
        &mut self,
        (first_place, last_rows): (usize, &[ItemValue]),
        like_rows: &LikeRows<'_, 2>,
    ) -> usize {
        let mut written_count = 0;
        for row_item in last_rows {
            let Some([column_value, key_item]) = like_rows.read_row(row_item) else {
                break;
            };
            let read_key = if IS_TEXT {
                key_item.read_settled_word()
            } else {
                key_item.view_integer().map(|key_number| key_number as u64)
            };
            let Some(key_word) = read_key else {
                break;
            };
            // Safety: the caller's promise.
            unsafe {
                *self.key_start.add(first_place + written_count) = key_word;
                copy_new_item(
                    column_value,
                    self.item_start.add(first_place + written_count),
                );
            }
            written_count += 1;
        }
        written_count
    }

    /// Leaves a table whose first keys are written with no index
    /// ([`Self::leave_index_unmade`]), when no two of them are the same.
    ///
    /// # Safety
    /// So many places have their key; a processor that has AVX2.
    #[target_feature(enable = "avx2")]
    #[inline]
    unsafe fn keep_apart_keys<const IS_TEXT: bool>(&mut self, key_count: usize) -> bool {
        // Safety: the caller's promise.
        let has_apart_keys = unsafe { has_apart_words(self.key_start, key_count, IS_TEXT) };
        if has_apart_keys {
            self.leave_index_unmade::<IS_TEXT>(key_count);
        }
        has_apart_keys
    }

    /// The numbers of the places after those in use in the index, by their
    /// hashes, up to the first whose key the table has: how many places.
    ///
    /// # Safety
    /// So many places have their key and hash, and the index a byte for
    /// each position.
    #[inline(never)]
    unsafe fn write_index<const IS_TEXT: bool>(&mut self, written_count: usize) -> usize {
        let hash_seed = self.hash_seed;
        let (key_start, hash_start) = (self.key_start, self.hash_start);
        let (index_start, index_mask) = (self.index_start, self.index_mask);
        let first_number = self.used_count as usize + 1;
        // Counted from 1, as the index has them.
        for place_number in first_number..first_number + written_count {
            // Safety: the caller's promise; the index is never full.
            unsafe {
                let key_word = *key_start.add(place_number - 1);
                let key_hash = hash_table_word::<IS_TEXT>(hash_seed, key_word);
                *hash_start.add(place_number - 1) = key_hash;
                let mut index_position = key_hash & index_mask;
                loop {
                    let held_number = usize::from(*index_start.add(index_position as usize));
                    if held_number == 0 {
                        break;
                    }
                    core::hint::cold_path();
                    if *hash_start.add(held_number - 1) == key_hash
                        && *key_start.add(held_number - 1) == key_word
                    {
                        return place_number - first_number;
                    }
                    index_position = (index_position + 1) & index_mask;
                }
                *index_start.add(index_position as usize) = place_number as u8;
            }
        }
        written_count
    }

    /// Gives a key a use of its value, as writing it does; `None` past a
    /// memory limit, and for a key that is neither a whole number nor a
    /// string [`ItemValue::read_letter_word`] takes. Of a first key 0 the
    /// ordinary way makes a list: `None` too.
    #[inline(never)]
    pub fn add_row(&mut self, [column_value, key_item]: [&ItemValue; 2]) -> Option<()> {
        let table_key = match key_item.read_letter_word() {
            Some(key_word) => self.hash_word(key_word),
            None => match key_item.view_integer()? {
                0 if self.used_count == 0 => return None,
                key_number => self.hash_number(key_number),
            },
        };
        let item_value = column_value.clone();
        match self.find_item(table_key) {
            Ok(held_item) => held_item.write_over(item_value),
            Err(index_position) => self
                .add_item(table_key, index_position, item_value)
                .then_some(())?,
        }
        Some(())
    }

    /// Keeps that the table has keys of a kind, with the greatest of them.
    #[inline(always)]
    fn keep_kind<const IS_TEXT: bool>(&mut self, most_number: i64) {
        if IS_TEXT {
            self.key_marks &= !NUMBER_KEYS_MARK;
        } else {
            self.key_marks &= !TEXT_KEYS_MARK;
            self.next_key = self.next_key.max(most_number.saturating_add(1));
        }
    }

    /// Makes the room larger: where the index has a place for the key then;
    /// `None` past a memory limit.
    #[cold]
    #[inline(never)]
    fn grow_table(&mut self, table_key: TableKey) -> Option<u32> {
        self.write_header();
        self.array_value
            .resize_table(find_grown_room(self.room_count, self.room_count))
            .ok()?;
        self.find_parts();
        self.find_item(table_key).err()
    }

    /// [`Self::finish_table`] of one that was made for just as many keys as
    /// it has got, one at least: a block it took over has the same index,
    /// so less than twice the room.
    #[inline(always)]
    pub(super) fn finish_full(self) -> ArrayValue {
        let mut table_filler = core::mem::ManuallyDrop::new(self);
        table_filler.write_header();
        // Safety: taken once, as the filler is not dropped.
        unsafe { core::ptr::read(&table_filler.array_value) }
    }

    /// The table, with no more than twice the room its keys take.
    #[inline(always)]
    pub fn finish_table(self) -> Option<ArrayValue> {
        if self.used_count == 0 {
            return Some(ArrayValue::create_empty());
        }
        let mut table_filler = core::mem::ManuallyDrop::new(self);
        table_filler.write_header();
        // Safety: taken once, as the filler is not dropped.
        let mut array_value = unsafe { core::ptr::read(&table_filler.array_value) };
        let fitting_room = find_grown_room(table_filler.used_count - 1, 0);
        if table_filler.room_count / 2 >= fitting_room {
            array_value.rebuild_block(true, fitting_room).ok()?;
        }
        Some(array_value)
    }

    #[inline(always)]
    fn write_header(&mut self) {
        // Safety: the header of a table of ours.
        unsafe {
            let array_header = self.array_value.header_address.as_ptr();
            (*array_header).used_count = self.used_count;
            (*array_header).element_count = self.used_count;
            (*array_header).next_key = self.next_key;
            (*array_header).key_marks = self.key_marks;
        }
    }
}

impl Drop for TableFiller {
    fn drop(&mut self) {
        self.write_header();
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST_COMPARED_KEYS, copy_key_words, find_key_word, has_apart_words};
    use crate::key_texts::pack_key_bytes;
    use crate::value_rules::float_power::has_fused_path;
    use std::collections::HashSet;

    /// Checks a list of keys against what a set of them says, and each
    /// key's place against a search one by one.
    fn check_key_words(key_words: &[u64], is_text: bool) {
        let has_apart_keys = key_words.iter().collect::<HashSet<_>>().len() == key_words.len();
        let mut copied_words = vec![0; key_words.len()];
        // Safety: as many keys as each list has; the processor has AVX2.
        unsafe {
            copy_key_words(key_words, copied_words.as_mut_ptr());
            assert_eq!(copied_words, key_words);
            let found_apart = has_apart_words(copied_words.as_ptr(), key_words.len(), is_text);
            // Two that differ may be taken for the same one, never the
            // other way round.
            assert!(!found_apart || has_apart_keys, "{key_words:?}");
            assert!(
                found_apart || !has_apart_keys || key_words.len() > 8,
                "{key_words:?}"
            );
            for &key_word in key_words.iter().chain(&[u64::MAX - 6]) {
                assert_eq!(
                    find_key_word(copied_words.as_ptr(), key_words.len(), key_word),
                    key_words
                        .iter()
                        .position(|&held_word| held_word == key_word)
                );
            }
        }
    }

    #[test]
    fn compares_every_key() {
        if !has_fused_path() {
            return;
        }
        for key_count in 2..=MOST_COMPARED_KEYS {
            let key_number = |key_index: usize| key_index as u64 * 3 + 1;
            let rising_numbers: Vec<u64> = (0..key_count).map(key_number).collect();
            let falling_numbers: Vec<u64> = (0..key_count).rev().map(key_number).collect();
            let mixed_signs: Vec<u64> = (0..key_count)
                .map(|key_index| (key_index as i64 - 5) as u64)
                .collect();
            let name_words: Vec<u64> = (0..key_count)
                .map(|key_index| pack_key_bytes(format!("n{key_index}").as_bytes()))
                .collect();
            let turned_names: Vec<u64> = name_words.iter().rev().copied().collect();
            for (key_words, is_text) in [
                (rising_numbers, false),
                (falling_numbers, false),
                (mixed_signs, false),
                (name_words, true),
                (turned_names, true),
            ] {
                check_key_words(&key_words, is_text);
                // The same key twice, at every distance from the last and
                // from the first.
                for key_index in 0..key_count - 1 {
                    let mut repeated_words = key_words.clone();
                    repeated_words[key_count - 1] = key_words[key_index];
                    check_key_words(&repeated_words, is_text);
                    let mut repeated_words = key_words.clone();
                    repeated_words[key_index + 1] = key_words[0];
                    check_key_words(&repeated_words, is_text);
                }
            }
        }
    }
}
