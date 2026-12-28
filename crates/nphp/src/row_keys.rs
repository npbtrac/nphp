//! The element many arrays have at one key, as rows have it (epic 21,
//! story 1): at the place of a block it had in the row before, looked at
//! with no search, as most rows were made by the same line.

use super::*;
use crate::array_items::{ARRAY_MARK, MARK_OFFSET};
use crate::value_rules::find_text_key;
use core::arch::x86_64::*;

/// What rows that one line made have alike, and where the values of some
/// keys are in each: a row is compared with the first of them where both
/// are in memory, and takes one jump, which the processor guesses.
#[derive(Clone, Copy)]
pub struct LikeRows<'rows, const KEY_COUNT: usize> {
    /// The keys of a row are all strings, or all whole numbers. A key of
    /// more than 7 bytes is the address of its block, which this row holds.
    first_row: ArrayView<'rows>,
    /// Where the keys and their values are in a row's block, in bytes.
    key_offsets: [usize; KEY_COUNT],
    item_offsets: [usize; KEY_COUNT],
}

/// How many rows one step of a loop with AVX2 looks at.
pub const WIDE_ROWS: usize = 4;

impl ArrayView<'_> {
    #[inline(always)]
    fn find_start(self) -> *const u8 {
        self.header_address.as_ptr() as *const u8
    }
}

/// Whether it is a table no element of which may be a reference: forms
/// below [`SHARED_FORM`] but [`LIST_FORM`].
#[inline(always)]
fn has_plain_table(array_header: &ArrayHeader) -> bool {
    array_header.block_form as i8 > LIST_FORM as i8
}

/// How many places of the first row are looked at before its index is
/// searched.
const MOST_LOOKED_KEYS: usize = 8;

impl<'rows, const KEY_COUNT: usize> LikeRows<'rows, KEY_COUNT> {
    /// The rows like this one, which has all the keys: a table with no
    /// element taken out and no reference, with keys of one kind.
    #[inline(always)]
    pub fn find_like(
        first_item: &'rows ItemValue,
        row_keys: [RowKey<'_>; KEY_COUNT],
    ) -> Option<LikeRows<'rows, KEY_COUNT>> {
        let first_row = first_item.view_own_array()?;
        let array_header = first_row.find_header();
        if !has_plain_table(array_header)
            || array_header.element_count != array_header.used_count
            || !matches!(array_header.key_marks, NUMBER_KEYS_MARK | TEXT_KEYS_MARK)
        {
            return None;
        }
        let keys_offset = ARRAY_HEADER_SIZE + ARRAY_ITEM_SIZE * array_header.room_count as usize;
        let mut like_rows = LikeRows {
            first_row,
            key_offsets: [0; KEY_COUNT],
            item_offsets: [0; KEY_COUNT],
        };
        for (key_index, row_key) in row_keys.into_iter().enumerate() {
            let key_place = row_key.find_place(first_row)?;
            like_rows.key_offsets[key_index] = keys_offset + 8 * key_place;
            like_rows.item_offsets[key_index] = ARRAY_HEADER_SIZE + ARRAY_ITEM_SIZE * key_place;
        }
        Some(like_rows)
    }

    /// The values a row has at the keys, when it is like the first one and
    /// has them where that one does.
    #[inline(always)]
    pub fn read_row(self, row_item: &ItemValue) -> Option<[&ItemValue; KEY_COUNT]> {
        let row_view = row_item.view_own_array()?;
        let (form_word, room_word) = read_shape_words(row_view);
        let (first_form, first_room) = read_shape_words(self.first_row);
        if (form_word ^ first_form) & KEPT_SHAPE_BITS | (room_word ^ first_room) != 0 {
            return None;
        }
        // Safety: in a table with as much room as the first one, the places
        // of the keys, which are used in both, and their values.
        unsafe {
            let mut other_bits = 0;
            // One jump for all of them.
            for key_offset in self.key_offsets {
                let read_key = |row_view: ArrayView<'_>| {
                    *(row_view.find_start().add(key_offset) as *const u64)
                };
                other_bits |= read_key(row_view) ^ read_key(self.first_row);
            }
            (other_bits == 0).then(|| self.read_values(row_view.find_start()))
        }
    }

    /// The values at the keys in the block of a row that is like the first
    /// one.
    ///
    /// # Safety
    /// It is such a block, and stays.
    #[inline(always)]
    pub unsafe fn read_values<'row>(&self, block_start: *const u8) -> [&'row ItemValue; KEY_COUNT] {
        // Safety: the caller's promise.
        self.item_offsets
            .map(|item_offset| unsafe { &*(block_start.add(item_offset) as *const ItemValue) })
    }

    /// The blocks of four rows, when all are like the first one.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[target_feature(enable = "avx2")]
    #[inline]
    pub unsafe fn read_blocks(
        &self,
        row_items: &[ItemValue; WIDE_ROWS],
    ) -> Option<[*const u8; WIDE_ROWS]> {
        // Safety: the rows; 16 bytes of the header of each, when all are
        // arrays; then, in tables with as much room as the first one, the
        // places of the keys, which are used in both. No more is read at
        // once: what is on two lines of the processor's memory takes it two
        // reads, and a block starts at any multiple of 8.
        unsafe {
            let first_rows = _mm256_loadu_si256(row_items.as_ptr().cast());
            let last_rows = _mm256_loadu_si256(row_items.as_ptr().add(2).cast());
            let row_marks = if MARK_OFFSET == 0 {
                _mm256_unpacklo_epi64(first_rows, last_rows)
            } else {
                _mm256_unpackhi_epi64(first_rows, last_rows)
            };
            let other_marks =
                _mm256_xor_si256(row_marks, _mm256_set1_epi64x(i64::from(ARRAY_MARK)));
            if _mm256_testz_si256(other_marks, _mm256_set1_epi64x(0xFF)) == 0 {
                return None;
            }
            // The other half of a value is the address of its block.
            let block_starts = row_items.each_ref().map(|row_item| {
                let value_start = &raw const *row_item as *const u8;
                *(value_start.add(8 - MARK_OFFSET) as *const *const u8)
            });
            let first_start = self.first_row.find_start();
            let read_shape = |block_start: *const u8| {
                _mm_loadu_si128(block_start.add(SHAPE_OFFSET) as *const __m128i)
            };
            // What is not alike in any of them: one jump for the four.
            let mut other_shapes = _mm_setzero_si128();
            for block_start in block_starts {
                let other_shape = _mm_xor_si128(read_shape(block_start), read_shape(first_start));
                other_shapes = _mm_or_si128(other_shapes, other_shape);
            }
            let kept_bits = _mm_set_epi64x(-1, KEPT_SHAPE_BITS as i64);
            if _mm_testz_si128(other_shapes, kept_bits) == 0 {
                return None;
            }
            let mut other_bits = 0;
            for key_offset in self.key_offsets {
                let read_key =
                    |block_start: *const u8| *(block_start.add(key_offset) as *const u64);
                let first_key = read_key(first_start);
                for block_start in block_starts {
                    other_bits |= read_key(block_start) ^ first_key;
                }
            }
            (other_bits == 0).then_some(block_starts)
        }
    }
}

/// The places of the keys in the first row, when every row is like it
/// ([`LikeRows`]), and what each has at the first key is of one type.
#[inline(always)]
pub fn find_row_places<const KEY_COUNT: usize>(
    place_items: &[ItemValue],
    row_keys: [RowKey<'_>; KEY_COUNT],
) -> Option<[usize; KEY_COUNT]> {
    let first_item = place_items.first()?;
    let like_rows = LikeRows::find_like(first_item, row_keys)?;
    let first_type = like_rows.read_row(first_item)?.first()?.read_type();
    for row_item in place_items {
        if like_rows.read_row(row_item)?.first()?.read_type() != first_type {
            return None;
        }
    }
    Some(
        like_rows
            .item_offsets
            .map(|item_offset| (item_offset - ARRAY_HEADER_SIZE) / ARRAY_ITEM_SIZE),
    )
}

/// What rows that one line made have alike in the first word of
/// [`read_shape_words`]: all but the collector's byte, and how a table was
/// hashed, which changes with the first write to it.
const KEPT_SHAPE_BITS: u64 = !(0xFF00_0000 | (WRITTEN_BIT as u64) << 8);

/// Where what [`read_shape_words`] reads is in a block's header.
const SHAPE_OFFSET: usize = BLOCK_FORM_OFFSET - 1;
const _: () = assert!(
    SHAPE_OFFSET == 4
        && KEY_MARKS_OFFSET == 6
        && ELEMENT_COUNT_OFFSET == 8
        && USED_COUNT_OFFSET == 12
        && ROOM_COUNT_OFFSET == 16
);

/// The header from the block's kind to its room: its form, what is known
/// of its keys, and how many elements there are; then how many places are
/// used, and how many there are.
#[inline(always)]
fn read_shape_words(row_view: ArrayView<'_>) -> (u64, u64) {
    // Safety: 16 bytes of the block's header.
    unsafe {
        let shape_start = row_view.find_start().add(SHAPE_OFFSET);
        (
            (shape_start as *const u64).read_unaligned(),
            (shape_start.add(8) as *const u64).read_unaligned(),
        )
    }
}

/// The last row whose value at a place is wanted.
///
/// # Safety
/// [`find_row_places`] gave the place for these rows, and nothing changed
/// them since: each is an array that uses it.
#[inline(always)]
pub unsafe fn find_last_row(
    place_items: &[ItemValue],
    value_place: usize,
    is_wanted: impl Fn(&ItemValue) -> bool,
) -> Option<&ItemValue> {
    place_items.iter().rev().find(|row_item| {
        // Safety: the caller's promise.
        unsafe {
            let row_view = row_item.view_own_array().unwrap_unchecked();
            is_wanted(&*row_view.find_items().add(value_place))
        }
    })
}

/// The word of the key at a place of a table, and whether it is a string's.
///
/// # Safety
/// The place is in use.
#[inline(always)]
unsafe fn read_table_key(row_view: ArrayView<'_>, key_place: usize) -> (u64, u32) {
    // Safety: the caller's promise.
    unsafe {
        (
            *row_view.find_keys().add(key_place),
            *row_view.find_hashes().add(key_place) & TEXT_KEY_FLAG,
        )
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

/// A key looked for in many rows.
#[derive(Clone, Copy)]
pub struct RowKey<'key> {
    key_item: &'key ItemValue,
    /// That of a string [`ItemValue::read_letter_word`] takes, or 0, which
    /// no string has.
    key_word: u64,
}

impl<'key> RowKey<'key> {
    /// `None` for a key that is neither a whole number nor a string.
    #[inline(always)]
    pub fn create_key(key_item: &'key ItemValue) -> Option<RowKey<'key>> {
        let key_word = match key_item.read_letter_word() {
            Some(key_word) => key_word,
            None => {
                read_plain_key(key_item)?;
                0
            }
        };
        Some(RowKey { key_item, key_word })
    }

    /// The place of the key in a table with no element taken out: a short
    /// string is looked for among the first ones by its word.
    #[inline(always)]
    fn find_place(self, row_view: ArrayView<'_>) -> Option<usize> {
        if self.key_word != 0 {
            let searched_key = (self.key_word, TEXT_KEY_FLAG);
            let looked_count = row_view.count_places().min(MOST_LOOKED_KEYS);
            // Safety: the places below the count of those used.
            let found_place = (0..looked_count)
                .find(|&key_place| unsafe { read_table_key(row_view, key_place) } == searched_key);
            if found_place.is_some() {
                return found_place;
            }
        }
        self.find_any_place(row_view)
    }

    /// The place of the key in any array.
    #[inline(never)]
    fn find_any_place(self, row_view: ArrayView<'_>) -> Option<usize> {
        row_view.find_key_place(read_plain_key(self.key_item)?)
    }

    /// The value a row has at the key, looked for with nothing known of
    /// the row.
    #[inline(always)]
    pub fn find_value<'row>(self, row_view: ArrayView<'row>) -> Option<&'row ItemValue> {
        row_view.find_place_value(self.find_any_place(row_view)?)
    }
}
