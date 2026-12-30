//! What the arrays of a compiled program hold
//! (`src/array_blocks.rs`): the program's cells, and the blocks of its
//! heap. Code from `eval` in the program works on the same arrays.

use core::arch::x86_64::*;
use core::sync::atomic::{AtomicU16, AtomicU64};

use crate::array_blocks::{ArrayKey, ArrayValue, ItemRun, ArrayView, LastMiss, hide_number};
use crate::native_layout::{
    ARRAY_TAG, CLOSURE_TAG, FALSE_TAG, FLOAT_TAG, HASH_SEED_ADDRESS, INTEGER_TAG, MAX_TEXT_TOTAL, NULL_TAG, STATIC_COUNT,
    KEPT_BLOCKS_ADDRESS, KEPT_KEYS_ADDRESS, KEPT_KEYS_SIZE, LAST_MISS_ADDRESS, LAST_MISS_SIZE, NUMBER_HINT_COUNT, NUMBER_HINTS_ADDRESS, RECENT_PLACE_COUNT,
    RECENT_PLACES_ADDRESS, REFERENCE_TAG, TEXT_TAG, TOKEN_PLACE_ADDRESS, TOKEN_STATE_ADDRESS, UNSET_TAG, WALK_RECORD_ADDRESS,
};
pub use crate::native_layout::KEPT_BLOCK_COUNT;
use crate::key_texts::{KEPT_KEY_COUNT, KeptKey, MOST_PACKED_KEY, pack_key_bytes};
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{
    ValueCell, copy_cell, find_heap_state, read_tag, release_value, view_cell,
};
use crate::closure_blocks::ClosureValue;
use crate::reference_blocks::ReferenceValue;
use crate::value_rules::float_power::has_fused_path;
use crate::value_rules::{NumberValue, ValueView, find_text_key};
use crate::walk_records::WalkRecord;

/// A string of one byte as the program's data has a string written in the
/// script: a block that is never counted, changed or freed.
#[repr(C, align(8))]
struct ByteText {
    text_block: TextBlock,
    text_bytes: [u8; 8],
}

/// The string of each byte, 6 KiB in the program's file.
static BYTE_TEXTS: [ByteText; 256] = {
    let mut byte_texts = [const {
        ByteText {
            text_block: TextBlock {
                reference_count: STATIC_COUNT,
                text_length: 1,
                block_size: 0,
            },
            text_bytes: [0; 8],
        }
    }; 256];
    let mut byte_index = 0;
    while byte_index < byte_texts.len() {
        byte_texts[byte_index].text_bytes[0] = byte_index as u8;
        byte_index += 1;
    }
    byte_texts
};

/// The strings of no or of several bytes that a parameter of nphp's own
/// functions holds when a call leaves it out (`list_own_parameters`).
static DEFAULT_TEXTS: [ByteText; 4] = [
    ByteText::create_text(b""),
    ByteText::create_text(b" \n\r\t\x0B\0"),
    ByteText::create_text(b" \t\r\n\x0C\x0B"),
    ByteText::create_text(b"\r\n"),
];

impl ByteText {
    const fn create_text(given_bytes: &[u8]) -> ByteText {
        let mut text_bytes = [0; 8];
        let mut byte_index = 0;
        while byte_index < given_bytes.len() {
            text_bytes[byte_index] = given_bytes[byte_index];
            byte_index += 1;
        }
        ByteText {
            text_block: TextBlock {
                reference_count: STATIC_COUNT,
                text_length: given_bytes.len() as u32,
                block_size: 0,
            },
            text_bytes,
        }
    }
}

/// More than all of [`BYTE_TEXTS`] take, as a power of two. A string at an
/// address less than this past the first one is one of them, or another
/// of this piece's own data.
const TEXTS_SPAN: i64 = 1 << 13;
const _: () = assert!(size_of::<[ByteText; 256]>() as i64 <= TEXTS_SPAN);

/// A value in an array: a cell, which holds its string or its array.
#[repr(transparent)]
pub struct ItemValue(ValueCell);

/// Where in a value the byte is that says which one it is, and what it is
/// for a whole number and for the first of those with a block of their own
/// (`src/item_scans.rs`): a whole number's 8 bytes are the value's first.
#[allow(dead_code)]
pub const MARK_OFFSET: usize = crate::native_layout::CELL_TAG_OFFSET as usize;
#[allow(dead_code)]
pub const INTEGER_MARK: u8 = INTEGER_TAG;
#[allow(dead_code)]
pub const FLOAT_MARK: u8 = FLOAT_TAG;
#[allow(dead_code)]
pub const FIRST_BLOCK_MARK: u8 = TEXT_TAG;
/// What the byte is for an array that is no reference's.
#[allow(dead_code)]
pub const ARRAY_MARK: u8 = ARRAY_TAG;

/// Makes a value that may take the block of the one it takes the place of.
#[allow(dead_code)]
#[inline(always)]
pub fn lend_spare(
    spare_item: &mut ItemValue,
    give_value: impl FnOnce() -> Option<ItemValue>,
) -> Option<ItemValue> {
    #[cfg(nphp_takes_spares)]
    let write_field = |spare_address: *mut ItemValue| {
        // Safety: the field is the program's own, and has the address of
        // what is borrowed here for this alone, or none.
        unsafe {
            *(crate::native_layout::SPARE_CELL_ADDRESS as *mut *mut ItemValue) = spare_address;
        }
    };
    #[cfg(not(nphp_takes_spares))]
    let write_field = |_: *mut ItemValue| {};
    write_field(spare_item);
    let given_value = give_value();
    write_field(core::ptr::null_mut());
    given_value
}

/// What `strtok` keeps between calls: the string it was given last, and
/// where in it the next call goes on. It is in the program's memory, for
/// its own code and for that from `eval`.
pub struct TokenState {
    pub token_text: ItemValue,
    pub next_offset: usize,
}

/// What `strtok` kept, which is kept no more.
#[allow(dead_code)]
pub fn take_token_state() -> Option<TokenState> {
    // Safety: the cell and the number are the program's, which starts them
    // as zeros: no value.
    unsafe {
        let token_cell = TOKEN_STATE_ADDRESS as *mut ItemValue;
        let token_text = core::mem::replace(&mut *token_cell, ItemValue::NO_VALUE);
        if token_text.is_unset() {
            return None;
        }
        Some(TokenState {
            token_text,
            next_offset: *(TOKEN_PLACE_ADDRESS as *const usize),
        })
    }
}

#[allow(dead_code)]
pub fn put_token_state(token_state: TokenState) {
    drop(take_token_state());
    // Safety: the same.
    unsafe {
        (TOKEN_STATE_ADDRESS as *mut ItemValue).write(token_state.token_text);
        *(TOKEN_PLACE_ADDRESS as *mut usize) = token_state.next_offset;
    }
}

impl ItemValue {
    pub const NO_VALUE: ItemValue = ItemValue(ValueCell {
        cell_payload: 0,
        cell_tag: UNSET_TAG as u64,
    });
    pub const NULL_VALUE: ItemValue = ItemValue(ValueCell {
        cell_payload: 0,
        cell_tag: NULL_TAG as u64,
    });

    /// A copy of a cell's value.
    ///
    /// # Safety
    /// The cell has a value.
    #[allow(dead_code)]
    #[inline(always)]
    pub unsafe fn copy_from(value_cell: *const ValueCell) -> ItemValue {
        // Safety: the caller's promise; a value with no block of its own is
        // its bytes.
        unsafe {
            if !(*(value_cell as *const ItemValue)).is_block() {
                return (value_cell as *const ItemValue).read();
            }
            let mut item_value = ItemValue::NO_VALUE;
            copy_cell(&mut item_value.0, value_cell);
            item_value
        }
    }

    /// The cell, which now holds the value's use.
    #[allow(dead_code)]
    pub fn into_cell(self) -> ValueCell {
        let value_cell = ValueCell {
            cell_payload: self.0.cell_payload,
            cell_tag: self.0.cell_tag,
        };
        core::mem::forget(self);
        value_cell
    }

    /// The value a cell holds the use of, which this takes.
    ///
    /// # Safety
    /// The cell holds a value of its own, and isn't used as such again.
    #[allow(dead_code)]
    pub unsafe fn take_cell(value_cell: ValueCell) -> ItemValue {
        ItemValue(value_cell)
    }

    #[allow(dead_code)]
    pub fn find_cell(&self) -> *const ValueCell {
        &self.0
    }

    #[allow(dead_code)]
    pub fn find_cell_mut(&mut self) -> *mut ValueCell {
        &mut self.0
    }

    #[inline(always)]
    pub fn is_unset(&self) -> bool {
        read_tag(&self.0) == UNSET_TAG
    }

    /// Whether it has no value, or `null`: what `isset` says no to.
    #[inline(always)]
    pub fn is_missing(&self) -> bool {
        matches!(read_tag(&self.0), UNSET_TAG | NULL_TAG)
    }

    /// Lets go of a string that more places use, or of one written in the
    /// program: `false`, with nothing done, for any other value. What is in
    /// memory is then no use of it.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn release_shared_text(&mut self) -> bool {
        if read_tag(&self.0) != TEXT_TAG {
            return false;
        }
        // Safety: the tag says that the payload is a live block.
        unsafe {
            let use_count = &mut (*(self.0.cell_payload as *mut TextBlock)).reference_count;
            if *use_count < 2 {
                return false;
            }
            // One written in the program counts no uses.
            if *use_count != crate::native_layout::STATIC_COUNT {
                *use_count -= 1;
            }
        }
        true
    }

    /// As interpreter mode's.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn count_text_uses(&self, added_count: i32) -> bool {
        if read_tag(&self.0) != TEXT_TAG {
            return false;
        }
        // Safety: the tag says that the payload is a live block.
        unsafe {
            let use_count = &mut (*(self.0.cell_payload as *mut TextBlock)).reference_count;
            // One written in the program counts no uses.
            if *use_count != crate::native_layout::STATIC_COUNT {
                *use_count = (*use_count).wrapping_add_signed(added_count as _);
            }
        }
        true
    }

    /// Whether it is a string or an array.
    #[inline(always)]
    pub fn is_block(&self) -> bool {
        read_tag(&self.0) >= TEXT_TAG
    }

    #[inline(always)]
    pub fn is_reference(&self) -> bool {
        read_tag(&self.0) == REFERENCE_TAG
    }

    /// Whether it is a whole number or a float.
    #[inline(always)]
    pub fn is_number(&self) -> bool {
        matches!(read_tag(&self.0), INTEGER_TAG | FLOAT_TAG)
    }

    #[inline(always)]
    pub fn view_reference(&self) -> Option<&ReferenceValue> {
        // Safety: the tag says the payload is a reference's address, which
        // a [`ReferenceValue`] is and nothing else.
        self.is_reference()
            .then(|| unsafe { &*(&raw const self.0.cell_payload as *const ReferenceValue) })
    }

    /// The reference it is; the value itself when it is none.
    pub fn take_reference(self) -> Result<ReferenceValue, ItemValue> {
        if !self.is_reference() {
            return Err(self);
        }
        // Safety: as above; the use goes with it.
        Ok(unsafe { ReferenceValue::from_address(self.into_cell().cell_payload) })
    }

    pub fn create_shared(shared_value: ReferenceValue) -> ItemValue {
        ItemValue(ValueCell {
            cell_payload: shared_value.into_address(),
            cell_tag: u64::from(REFERENCE_TAG),
        })
    }

    /// Its whole number, when it is one.
    #[inline(always)]
    pub fn read_whole(&self) -> Option<i64> {
        if read_tag(&self.0) == INTEGER_TAG {
            Some(self.0.cell_payload as i64)
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn view_value(&self) -> ValueView<'_> {
        // Safety: the cell is a value's, which lives as long as `self`.
        unsafe { view_cell(&self.0) }
    }

    /// The bytes of a string; `None` for any other value.
    #[inline(always)]
    pub fn view_text(&self) -> Option<&[u8]> {
        // Safety: only a cell tagged as a string holds a block, live as
        // long as the cell keeps it.
        (read_tag(&self.0) == TEXT_TAG).then(|| unsafe {
            let text_block = self.0.cell_payload as *mut TextBlock;
            core::slice::from_raw_parts(text_heap::find_text_bytes(text_block), (*text_block).text_length as usize)
        })
    }

    /// A whole number; `None` for any other value.
    #[inline(always)]
    pub fn view_integer(&self) -> Option<i64> {
        (read_tag(&self.0) == INTEGER_TAG).then_some(self.0.cell_payload as i64)
    }

    /// Puts another whole number over one; `false`, with nothing done, for
    /// any other value.
    #[inline(always)]
    #[allow(dead_code)]
    pub fn replace_integer(&mut self, new_number: i64) -> bool {
        let is_integer = read_tag(&self.0) == INTEGER_TAG;
        if is_integer {
            self.0.cell_payload = new_number as u64;
        }
        is_integer
    }

    pub fn view_array(&self) -> Option<ArrayView<'_>> {
        match self.view_value() {
            ValueView::ArrayItems(array_view) => Some(array_view),
            _ => None,
        }
    }

    /// [`Self::view_array`] of an array that is no reference's.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn view_own_array(&self) -> Option<ArrayView<'_>> {
        // Safety: the tag says the payload is an array's block.
        (read_tag(&self.0) == ARRAY_TAG)
            .then(|| unsafe { ArrayView::from_address(self.0.cell_payload) })
    }

    /// What tells its type from another one.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_type(&self) -> impl PartialEq + Copy + use<> {
        read_tag(&self.0)
    }

    /// The array it is; the value itself when it is none.
    pub fn take_array(self) -> Result<ArrayValue, ItemValue> {
        if read_tag(&self.0) != ARRAY_TAG {
            return Err(self);
        }
        // Safety: the tag says the payload is an array's block, whose use
        // goes with it.
        Ok(unsafe { ArrayValue::from_address(self.into_cell().cell_payload) })
    }

    pub fn create_array(array_value: ArrayValue) -> ItemValue {
        ItemValue(ValueCell {
            cell_payload: array_value.into_address(),
            cell_tag: u64::from(ARRAY_TAG),
        })
    }

    #[allow(dead_code)]
    pub fn create_closure(closure_value: ClosureValue) -> ItemValue {
        ItemValue(ValueCell {
            cell_payload: closure_value.into_address(),
            cell_tag: u64::from(CLOSURE_TAG),
        })
    }

    /// One use more of its block, when it has one: that of a copy of its
    /// bytes.
    #[inline(always)]
    pub fn count_use(&self) {
        core::mem::forget(self.clone());
    }

    /// The value at a place, which is read no more.
    ///
    /// # Safety
    /// The place holds a value, whose use of its block goes with it.
    #[inline(always)]
    pub unsafe fn take_from(value_place: *const ItemValue) -> ItemValue {
        // Safety: the caller's promise.
        unsafe { value_place.read() }
    }

    /// The value where there is none yet.
    ///
    /// # Safety
    /// The place is the caller's to write, and what it holds needs no
    /// letting go of.
    #[inline(always)]
    pub unsafe fn write_new(self, value_place: *mut ItemValue) {
        // Safety: the caller's promise.
        unsafe { value_place.write(self) };
    }

    /// Takes another value's place.
    #[inline(always)]
    pub fn write_over(&mut self, new_value: ItemValue) {
        let old_value = core::mem::replace(self, new_value);
        drop(old_value);
    }

    #[inline(always)]
    pub fn create_integer(whole_number: i64) -> ItemValue {
        ItemValue(ValueCell {
            cell_payload: whole_number as u64,
            cell_tag: u64::from(INTEGER_TAG),
        })
    }

    /// Whether an array has this value as a key: `None` for one that is
    /// neither a whole number nor a string.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn is_key_of(&self, array_view: ArrayView<'_>) -> Option<bool> {
        if let Some(key_word) = self.read_letter_word() {
            return Some(array_view.has_word_key(key_word));
        }
        let array_key = match self.view_value() {
            ValueView::IntegerNumber(key_number) => {
                return Some(array_view.has_whole_key(key_number));
            }
            ValueView::TextBytes(key_bytes) => find_text_key(key_bytes),
            _ => return None,
        };
        Some(array_view.find_item(array_key).is_some())
    }

    /// Adds to a whole number, a count far from the largest.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn add_whole(&mut self, added_number: i64) {
        self.0.cell_payload += added_number as u64;
    }

    /// The word a string of at most 7 bytes has as a key
    /// (`src/key_texts.rs`), when it starts with a letter or any other byte
    /// past the digits, so that it is no whole number.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_letter_word(&self) -> Option<u64> {
        if read_tag(&self.0) != TEXT_TAG {
            return None;
        }
        // Safety: the tag says that the payload is a live block.
        unsafe { ItemValue::read_block_word(self.0.cell_payload as *const TextBlock) }
    }

    /// As interpreter mode's, whose strings have another form.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_settled_word(&self) -> Option<u64> {
        self.read_letter_word()
    }

    /// [`Self::read_letter_word`] of four strings, and lanes that are 0 where
    /// each has one; `None` when one is no string.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[allow(dead_code)]
    #[target_feature(enable = "avx2")]
    #[inline]
    unsafe fn read_four_lanes(text_items: [&ItemValue; 4]) -> Option<(__m256i, __m256i)> {
        const _: () = assert!(
            size_of::<TextBlock>() == 16 && core::mem::offset_of!(TextBlock, text_length) == 8
        );
        let mut length_starts = [core::ptr::null::<__m128i>(); 4];
        for (length_start, text_item) in length_starts.iter_mut().zip(text_items) {
            if read_tag(&text_item.0) != TEXT_TAG {
                return None;
            }
            *length_start = (text_item.0.cell_payload + 8) as *const __m128i;
        }
        // Safety: live blocks, as their tags say. 8 bytes to read follow the
        // header of each, also of an empty string (`text_heap::take_block`,
        // `add_static_text`); its last 8 bytes start with the length.
        unsafe {
            let read_pair = |low_index: usize, high_index: usize| {
                _mm256_inserti128_si256::<1>(
                    _mm256_castsi128_si256(_mm_loadu_si128(length_starts[low_index])),
                    _mm_loadu_si128(length_starts[high_index]),
                )
            };
            let (even_texts, odd_texts) = (read_pair(0, 2), read_pair(1, 3));
            let text_lengths = _mm256_and_si256(
                _mm256_unpacklo_epi64(even_texts, odd_texts),
                _mm256_set1_epi64x(i64::from(u32::MAX)),
            );
            Some(join_four_words(text_lengths, _mm256_unpackhi_epi64(even_texts, odd_texts)))
        }
    }

    /// [`Self::read_letter_word`] of four values; `None` when one has none.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[allow(dead_code)]
    #[target_feature(enable = "avx2")]
    #[inline]
    pub unsafe fn read_four_words(text_items: [&ItemValue; 4]) -> Option<__m256i> {
        // Safety: the caller's promise.
        let (key_words, other_lanes) = unsafe { ItemValue::read_four_lanes(text_items)? };
        (_mm256_testz_si256(other_lanes, other_lanes) != 0).then_some(key_words)
    }

    /// [`Self::read_letter_word`] of a string's block.
    ///
    /// # Safety
    /// The block is live.
    #[inline(always)]
    pub unsafe fn read_block_word(text_block: *const TextBlock) -> Option<u64> {
        // Safety: 8 bytes follow the block's header (`text_heap::take_block`,
        // `add_static_text`).
        unsafe {
            let text_length = (*text_block).text_length;
            if text_length.wrapping_sub(1) >= MOST_PACKED_KEY as u32 {
                return None;
            }
            let first_word = *(text_block.add(1) as *const u64);
            if first_word as u8 <= b'9' {
                return None;
            }
            // What is past its last byte is not the string's. In two
            // shifts, [`crate::key_texts::join_key_word`].
            let unused_bits = 64 - 8 * text_length;
            let key_word = (first_word << unused_bits) >> (unused_bits - 8)
                | u64::from(2 * text_length + 1);
            debug_assert!(key_word as u8 as u32 / 2 == text_length);
            Some(key_word)
        }
    }

    /// [`Self::read_letter_word`] of each value; `false` when one has none.
    /// Four at a time with AVX2: what is in the strings' blocks is read one
    /// after the other, and made into words together.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_letter_words(
        place_items: &[ItemValue],
        item_words: &mut [core::mem::MaybeUninit<u64>],
    ) -> bool {
        if place_items.len() >= 8 && has_fused_path() {
            // Safety: the processor has AVX2.
            return unsafe { read_words_widely(place_items, item_words) }.is_some();
        }
        for (item_word, item_value) in item_words.iter_mut().zip(place_items) {
            let Some(key_word) = item_value.read_letter_word() else {
                return false;
            };
            item_word.write(key_word);
        }
        true
    }

    /// The value the array being made takes the place of, asked once for
    /// each call ([`SPARE_CELL_ADDRESS`]).
    #[allow(dead_code)]
    #[inline(always)]
    pub fn take_spare_item() -> Option<&'static mut ItemValue> {
        // The other pieces make no array for such a call.
        #[cfg(not(nphp_takes_spares))]
        return None;
        #[cfg(nphp_takes_spares)]
        // Safety: the field is the program's own; its cell is one of the
        // program's that holds a value, which no other code uses while a
        // function on arrays runs, as it is none of the function's own.
        unsafe { core::mem::take(&mut *(crate::native_layout::SPARE_CELL_ADDRESS as *mut Option<&'static mut ItemValue>)) }
    }

    /// Its whole number, or anything for another value.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_number_bits(&self) -> i64 {
        self.0.cell_payload as i64
    }

    #[inline(always)]
    pub fn create_number(number_value: NumberValue) -> ItemValue {
        let (cell_payload, cell_tag) = match number_value {
            NumberValue::IntegerNumber(integer_value) => (integer_value as u64, INTEGER_TAG),
            NumberValue::FloatNumber(float_value) => (float_value.to_bits(), FLOAT_TAG),
        };
        ItemValue(ValueCell {
            cell_payload,
            cell_tag: u64::from(cell_tag),
        })
    }

    /// A string of the program: this use of its block.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_text(text_value: KeyBlock) -> ItemValue {
        ItemValue(text_value.into_cell())
    }

    #[allow(dead_code)]
    pub fn create_boolean(boolean_value: bool) -> ItemValue {
        ItemValue(ValueCell {
            cell_payload: 0,
            cell_tag: u64::from(u32::from(FALSE_TAG) + hide_number(u32::from(boolean_value))),
        })
    }

    /// A string of at most `most_length` bytes, which `fill_bytes` writes
    /// and says how many there are; `None` past a memory limit.
    pub fn create_filled(
        most_length: usize,
        fill_bytes: impl FnOnce(&mut [u8]) -> usize,
    ) -> Option<ItemValue> {
        // Safety: the program's only heap state; the new block has room
        // for `most_length` bytes, and its length is at most that.
        unsafe {
            let text_block = text_heap::allocate_text(find_heap_state(), most_length as u64);
            if text_block.is_null() {
                return None;
            }
            let text_bytes = core::slice::from_raw_parts_mut(
                text_heap::find_text_bytes(text_block),
                most_length,
            );
            (*text_block).text_length = fill_bytes(text_bytes).min(most_length) as u32;
            Some(ItemValue(KeyBlock(text_block).into_cell()))
        }
    }

    /// A string of `text_length` bytes, all of which `write_bytes` writes;
    /// `None` past a memory limit.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_exact(
        text_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<ItemValue> {
        ItemValue::create_filled(text_length, |text_bytes| {
            write_bytes(text_bytes);
            text_length
        })
    }

    /// A string of one byte: the program's own of that byte, which is
    /// never counted ([`BYTE_TEXTS`]).
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_character(text_byte: u8) -> Option<ItemValue> {
        Some(ItemValue(ValueCell {
            cell_payload: &raw const BYTE_TEXTS[usize::from(text_byte)] as u64,
            cell_tag: u64::from(TEXT_TAG),
        }))
    }

    /// Takes the place of the value: a string of its own, written over the
    /// value's when nothing else uses that one and it has the room; `false`
    /// past a memory limit.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn rewrite_text(&mut self, text_bytes: &[u8]) -> bool {
        if let &[text_byte] = text_bytes {
            // Shared by all: nothing is made.
            let Some(byte_item) = ItemValue::create_character(text_byte) else {
                return false;
            };
            *self = byte_item;
            return true;
        }
        if read_tag(&self.0) == TEXT_TAG {
            // Safety: the tag says the payload is a live block; it is this
            // value's alone when it is given back, with room for the bytes,
            // which are none of its own: whoever reads a string counts.
            unsafe {
                let text_block = text_heap::reuse_text(
                    find_heap_state(),
                    self.0.cell_payload as *mut TextBlock,
                    text_bytes.len() as u64,
                );
                if !text_block.is_null() {
                    crate::runtime_support::copy_whole_text(
                        text_heap::find_text_bytes(text_block),
                        text_bytes.as_ptr(),
                        text_bytes.len(),
                    );
                    return true;
                }
            }
        }
        KeyBlock::copy_bytes(text_bytes)
            .map(|text_block| *self = ItemValue::create_text(text_block))
            .is_some()
    }

    /// The string a parameter holds that a call left out, which is never
    /// counted: one of a single byte, or of [`DEFAULT_TEXTS`].
    #[allow(dead_code)]
    pub fn create_default_text(text_bytes: &[u8]) -> ItemValue {
        let text_block = match text_bytes {
            &[text_byte] => &BYTE_TEXTS[usize::from(text_byte)],
            _ => DEFAULT_TEXTS
                .iter()
                .find(|default_text| {
                    let text_length = default_text.text_block.text_length as usize;
                    &default_text.text_bytes[..text_length] == text_bytes
                })
                .unwrap_or(&DEFAULT_TEXTS[0]),
        };
        ItemValue(ValueCell {
            cell_payload: &raw const *text_block as u64,
            cell_tag: u64::from(TEXT_TAG),
        })
    }

    /// The strings of `byte_count` bytes, each `byte_step` more than the
    /// one before, one byte each: the program's own, which are never
    /// counted ([`BYTE_TEXTS`]). `None` past a memory limit.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_character_list(
        start_byte: u8,
        byte_count: usize,
        byte_step: i16,
    ) -> Option<ArrayValue> {
        let first_address = &raw const BYTE_TEXTS[usize::from(start_byte)] as i64;
        let address_step = i64::from(byte_step) * size_of::<ByteText>() as i64;
        // The address of a string for each: no byte is past the last one.
        let text_run = ItemRun::create_texts(
            (first_address, address_step),
            (&raw const BYTE_TEXTS as i64, TEXTS_SPAN),
        );
        ArrayValue::create_run_list(byte_count, text_run, |text_address| {
            ItemValue(ValueCell {
                cell_payload: text_address as u64,
                cell_tag: u64::from(TEXT_TAG),
            })
        })
    }

    /// `.=` on a string: `false` past a memory limit.
    pub fn append_text(&mut self, added_bytes: &[u8]) -> bool {
        if read_tag(&self.0) != TEXT_TAG {
            return false;
        }
        // Safety: the tag says the payload is a live block; one used once
        // is this cell's alone, and a grown one has room for both.
        unsafe {
            let text_block = self.0.cell_payload as *mut TextBlock;
            let text_length = (*text_block).text_length as usize;
            let joined_length = text_length + added_bytes.len();
            if (*text_block).reference_count == 1 {
                let grown_block =
                    text_heap::grow_text(find_heap_state(), text_block, joined_length as u64);
                if !grown_block.is_null() {
                    core::ptr::copy_nonoverlapping(
                        added_bytes.as_ptr(),
                        text_heap::find_text_bytes(grown_block).add(text_length),
                        added_bytes.len(),
                    );
                    self.0.cell_payload = grown_block as u64;
                    return true;
                }
            }
            let held_bytes =
                core::slice::from_raw_parts(text_heap::find_text_bytes(text_block), text_length);
            let joined_item = ItemValue::create_filled(joined_length, |joined_bytes| {
                joined_bytes[..text_length].copy_from_slice(held_bytes);
                joined_bytes[text_length..].copy_from_slice(added_bytes);
                joined_length
            });
            match joined_item {
                Some(joined_item) => {
                    *self = joined_item;
                    true
                }
                None => false,
            }
        }
    }

    /// `$text[<offset>] = <byte>` on a string: `false` past a memory limit.
    pub fn write_character(&mut self, byte_offset: usize, text_byte: u8) -> bool {
        if read_tag(&self.0) != TEXT_TAG {
            return false;
        }
        // Safety: the cell holds a string, whose block is now its own and
        // long enough.
        unsafe {
            let text_block = own_text(&mut self.0, byte_offset as u64 + 1);
            if text_block.is_null() {
                return false;
            }
            *text_heap::find_text_bytes(text_block).add(byte_offset) = text_byte;
        }
        true
    }

    /// The array it is, to change.
    pub fn find_array_mut(&mut self) -> Option<&mut ArrayValue> {
        // Safety: the tag says the payload is an array's block: as an
        // [`ArrayValue`], which is that address and nothing else.
        (read_tag(&self.0) == ARRAY_TAG)
            .then(|| unsafe { &mut *(&raw mut self.0.cell_payload as *mut ArrayValue) })
    }
}

/// The string of a cell, made the cell's alone (a copy, when other places
/// use it) and at least `needed_length` bytes long, with spaces after its
/// own; null, with the string as it was, when there is no memory.
///
/// # Safety
/// The cell holds a string.
pub unsafe fn own_text(value_cell: *mut ValueCell, needed_length: u64) -> *mut TextBlock {
    // Safety: the cell's block is live; a grown or new block holds the
    // larger of the two lengths, so every byte written is inside it.
    unsafe {
        let text_block = (*value_cell).cell_payload as *mut TextBlock;
        let text_length = u64::from((*text_block).text_length);
        let is_alone = (*text_block).reference_count == 1;
        if is_alone && needed_length <= text_length {
            return text_block;
        }
        let mut owned_block = core::ptr::null_mut();
        if is_alone {
            owned_block = text_heap::grow_text(find_heap_state(), text_block, needed_length);
        }
        if owned_block.is_null() {
            owned_block =
                text_heap::allocate_text(find_heap_state(), text_length.max(needed_length));
            if owned_block.is_null() {
                return owned_block;
            }
            core::ptr::copy_nonoverlapping(
                text_heap::find_text_bytes(text_block),
                text_heap::find_text_bytes(owned_block),
                text_length as usize,
            );
            release_value(value_cell);
        }
        if needed_length > text_length {
            core::ptr::write_bytes(
                text_heap::find_text_bytes(owned_block).add(text_length as usize),
                b' ',
                (needed_length - text_length) as usize,
            );
        }
        (*value_cell).cell_payload = owned_block as u64;
        owned_block
    }
}

impl Clone for ItemValue {
    #[inline(always)]
    fn clone(&self) -> ItemValue {
        // Safety: the cell is a value's.
        unsafe { ItemValue::copy_from(&self.0) }
    }
}

impl Drop for ItemValue {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: the cell's use of its block ends with it.
        unsafe { release_value(&mut self.0) };
    }
}

pub use crate::key_texts::KeyText;

/// [`ItemValue::read_letter_words`], four at a time, the last four once more
/// when fewer are left: `None` when one has no word.
///
/// # Safety
/// The processor has AVX2.
#[allow(dead_code)]
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn read_words_widely(
    place_items: &[ItemValue],
    item_words: &mut [core::mem::MaybeUninit<u64>],
) -> Option<()> {
    let mut other_lanes = _mm256_setzero_si256();
    let mut read_four =
        |word_chunk: &mut [core::mem::MaybeUninit<u64>; 4], item_chunk: &[ItemValue; 4]| {
            // Safety: the caller's promise; a chunk has room for four words.
            unsafe {
                let (key_words, wordless_lanes) = ItemValue::read_four_lanes(item_chunk.each_ref())?;
                _mm256_storeu_si256(word_chunk.as_mut_ptr().cast(), key_words);
                other_lanes = _mm256_or_si256(other_lanes, wordless_lanes);
            }
            Some(())
        };
    let item_words = item_words.get_mut(..place_items.len())?;
    let word_chunks = item_words.as_chunks_mut::<4>().0;
    for (word_chunk, item_chunk) in word_chunks.iter_mut().zip(place_items.as_chunks::<4>().0) {
        read_four(word_chunk, item_chunk)?;
    }
    if !place_items.len().is_multiple_of(4) {
        read_four(item_words.last_chunk_mut()?, place_items.last_chunk()?)?;
    }
    (_mm256_testz_si256(other_lanes, other_lanes) != 0).then_some(())
}

/// The words of four strings ([`ItemValue::read_block_word`]) from their
/// lengths and their first bytes, and lanes that are 0 where each has one.
///
/// # Safety
/// The processor has AVX2.
#[allow(dead_code)]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn join_four_words(text_lengths: __m256i, first_words: __m256i) -> (__m256i, __m256i) {
    let set_numbers = |lane_number: i64| _mm256_set1_epi64x(lane_number);
    // The bits past the string's bytes, which start at the second byte.
    // Kept below 64, the shift needs no look at strings too long for one.
    let used_bits = _mm256_and_si256(_mm256_slli_epi64::<3>(text_lengths), set_numbers(0x38));
    let unused_bits = _mm256_sllv_epi64(set_numbers(-0x100), used_bits);
    let text_bits = _mm256_andnot_si256(unused_bits, _mm256_slli_epi64::<8>(first_words));
    let length_bits = _mm256_add_epi64(_mm256_add_epi64(text_lengths, text_lengths), set_numbers(1));
    let key_words = _mm256_or_si256(text_bits, length_bits);
    // More bytes than one has, or a first byte that is a digit or below:
    // that of an empty string is 0 here.
    const _: () = assert!(MOST_PACKED_KEY == 7);
    let long_lanes = _mm256_srli_epi64::<3>(text_lengths);
    let digit_starts = _mm256_subs_epu8(set_numbers((i64::from(b'9') + 1) << 8), key_words);
    (key_words, _mm256_or_si256(long_lanes, digit_starts))
}

/// How a string that is looked for starts: its first 8 bytes, those it has.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct TextStart {
    first_word: u64,
    used_bits: u64,
    text_length: u32,
}

#[allow(dead_code)]
impl TextStart {
    /// `None` for an empty string, whose block may have nothing after its
    /// header.
    #[inline(always)]
    pub fn read_start(needle_item: &ItemValue) -> Option<TextStart> {
        let text_length = needle_item.view_text()?.len() as u32;
        if text_length == 0 {
            return None;
        }
        let used_bits = u64::MAX >> (64 - 8 * text_length.min(8));
        // Safety: as in [`ItemValue::read_letter_word`].
        let first_word = unsafe {
            let text_block = needle_item.0.cell_payload as *const TextBlock;
            *(text_block.add(1) as *const u64) & used_bits
        };
        Some(TextStart {
            first_word,
            used_bits,
            text_length,
        })
    }

    /// The first place that has a string of the same length that starts as
    /// this one does, or that has no string at all; how many there are when
    /// none does.
    #[inline(always)]
    pub fn find_text_stop(self, place_items: &[ItemValue]) -> usize {
        // Two places a step: the count and its test are done once for both.
        let mut place_index = 0;
        while let Some(place_pair) = place_items.get(place_index..place_index + 2) {
            if self.may_stop(&place_pair[0]) {
                return place_index;
            }
            if self.may_stop(&place_pair[1]) {
                return place_index + 1;
            }
            place_index += 2;
        }
        match place_items.get(place_index) {
            Some(last_item) if !self.may_stop(last_item) => place_index + 1,
            _ => place_index,
        }
    }

    /// Whether the value is no string, or one of the same length that
    /// starts as this one does.
    #[inline(always)]
    pub fn may_stop(self, item_value: &ItemValue) -> bool {
        if read_tag(&item_value.0) != TEXT_TAG {
            return true;
        }
        // Safety: as in [`ItemValue::read_letter_word`]; after the header
        // of an empty string there are 8 bytes too (`text_heap::take_block`,
        // `add_static_text`).
        unsafe {
            let text_block = item_value.0.cell_payload as *const TextBlock;
            // One jump for the two tests: which of the lengths the next
            // string has can't be guessed.
            u64::from((*text_block).text_length ^ self.text_length)
                | (*(text_block.add(1) as *const u64) ^ self.first_word) & self.used_bits
                == 0
        }
    }
}

/// A string of a compiled program: one use of its block, which an array's
/// key that is no short string is too.
#[repr(transparent)]
pub struct KeyBlock(*mut TextBlock);

impl KeyBlock {
    /// One more use of a string's block.
    ///
    /// # Safety
    /// The block is live.
    #[allow(dead_code)]
    pub unsafe fn share_block(text_block: *mut TextBlock) -> KeyBlock {
        // Safety: the caller's promise.
        unsafe { text_heap::retain_text(text_block) };
        KeyBlock(text_block)
    }

    /// The one use of a block that was just made.
    ///
    /// # Safety
    /// The block is live, and nothing else holds it.
    #[allow(dead_code)]
    #[inline(always)]
    pub unsafe fn hold_block(text_block: *mut TextBlock) -> KeyBlock {
        KeyBlock(text_block)
    }

    /// A string of its own; `None` past a memory limit.
    #[inline(always)]
    pub fn copy_bytes(text_bytes: &[u8]) -> Option<KeyBlock> {
        // Safety: the program's only heap state; the new block has room
        // for the bytes.
        unsafe {
            let text_block =
                text_heap::allocate_text(find_heap_state(), text_bytes.len() as u64);
            if text_block.is_null() {
                return None;
            }
            crate::runtime_support::copy_whole_text(
                text_heap::find_text_bytes(text_block),
                text_bytes.as_ptr(),
                text_bytes.len(),
            );
            Some(KeyBlock(text_block))
        }
    }

    /// [`Self::copy_bytes`] of strings joined.
    pub fn join_bytes<const PART_COUNT: usize>(
        text_parts: [&[u8]; PART_COUNT],
    ) -> Option<KeyBlock> {
        // Safety: the program's only heap state; the new block has room
        // for the bytes of both.
        unsafe {
            let text_block = text_heap::allocate_text(
                find_heap_state(),
                text_parts.iter().map(|text_part| text_part.len()).sum::<usize>() as u64,
            );
            if text_block.is_null() {
                return None;
            }
            let mut text_end = text_heap::find_text_bytes(text_block);
            for text_part in text_parts {
                core::ptr::copy_nonoverlapping(text_part.as_ptr(), text_end, text_part.len());
                text_end = text_end.add(text_part.len());
            }
            Some(KeyBlock(text_block))
        }
    }

    /// The key an array has for a live block's string, with a use of the
    /// block of its own when it is not packed.
    ///
    /// # Safety
    /// The block is live.
    #[allow(dead_code)]
    #[inline(always)]
    pub unsafe fn share_key(text_block: *mut TextBlock) -> KeyText {
        // Safety: a block's address, looked at while it is live: what is
        // made of it here is not let go of.
        KeyText::share_text(unsafe { &*(&raw const text_block as *const KeyBlock) })
    }

    /// The word an array has for a live block's string as its key, with
    /// no use of the block counted.
    ///
    /// # Safety
    /// The block is live.
    #[allow(dead_code)]
    #[inline(always)]
    pub unsafe fn find_key_word(text_block: *mut TextBlock) -> u64 {
        // Safety: as [`Self::share_key`].
        KeyText::find_word(unsafe { &*(&raw const text_block as *const KeyBlock) })
    }

    /// The word of the string as a short key; 0 for a longer one.
    #[inline(always)]
    pub fn pack_word(&self) -> u64 {
        pack_key_bytes(self.find_bytes())
    }

    /// The string of a short key, its bytes as one number; `None` past a
    /// memory limit.
    pub fn create_packed(key_number: u64, key_length: usize) -> Option<KeyBlock> {
        KeyBlock::copy_bytes(key_number.to_le_bytes().get(..key_length)?)
    }

    /// Whether it is a string written in the program, which stays where
    /// it is as it is: no other string is ever at its address.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn is_static(&self) -> bool {
        // Safety: the block is live as long as this use of it.
        unsafe { (*self.0).reference_count == crate::native_layout::STATIC_COUNT }
    }

    /// Whether more than one place uses the string, or it is one written
    /// in the program.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn is_shared_block(&self) -> bool {
        // Safety: the block is live as long as this use of it.
        unsafe { (*self.0).reference_count != 1 }
    }

    #[inline(always)]
    pub fn find_bytes(&self) -> &[u8] {
        // Safety: the block is live as long as this use of it.
        unsafe {
            core::slice::from_raw_parts(
                text_heap::find_text_bytes(self.0),
                (*self.0).text_length as usize,
            )
        }
    }

    /// The string as a value: this use of its block is the cell's.
    #[allow(dead_code)]
    pub fn into_cell(self) -> ValueCell {
        let value_cell = ValueCell {
            cell_payload: self.0 as u64,
            cell_tag: u64::from(TEXT_TAG),
        };
        core::mem::forget(self);
        value_cell
    }
}

impl Clone for KeyBlock {
    #[inline(always)]
    fn clone(&self) -> KeyBlock {
        // Safety: the block is live as long as this use of it.
        unsafe { KeyBlock::share_block(self.0) }
    }
}

impl Drop for KeyBlock {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: this use of the block ends.
        unsafe {
            match (*self.0).reference_count {
                STATIC_COUNT => {}
                2.. => (*self.0).reference_count -= 1,
                _ => free_key_block(self.0),
            }
        }
    }
}

/// Frees the block of a string nothing uses any more: once in the runtime,
/// as nearly every function on arrays may let go of a key.
///
/// # Safety
/// The block has its last use, which ends here.
#[inline(never)]
unsafe fn free_key_block(text_block: *mut TextBlock) {
    // Safety: the caller's promise.
    unsafe { text_heap::release_text(find_heap_state(), text_block) };
}

/// The string an array keeps of a key; `None` past a memory limit.
#[allow(dead_code)]
pub fn create_text_key(key_bytes: &[u8]) -> Option<KeyText> {
    KeyText::create_text(key_bytes)
}

/// Memory for an array, counted against the memory limit; null past it.
pub fn allocate_bytes(byte_count: usize) -> *mut u8 {
    let heap_state = find_heap_state();
    let byte_count = byte_count as u64;
    // The script's limit first: its error is PHP's.
    if !crate::script_memory::check_block_memory(byte_count)
        || byte_count > MAX_TEXT_TOTAL - heap_state.live_bytes
    {
        return core::ptr::null_mut();
    }
    // Safety: the program's only heap state; at most MAX_TEXT_TOTAL bytes.
    let block_address = unsafe { text_heap::take_block(heap_state, byte_count) };
    if !block_address.is_null() {
        heap_state.live_bytes += byte_count;
    }
    block_address
}

/// Memory of [`allocate_bytes`] made larger or smaller, with its bytes;
/// null, with the memory as it was, past the limit.
pub fn resize_bytes(block_address: *mut u8, old_count: usize, new_count: usize) -> *mut u8 {
    if new_count < old_count {
        // A block's size says which blocks it is kept with once it is
        // free: a smaller one is another block.
        let new_address = allocate_bytes(new_count);
        if !new_address.is_null() {
            // Safety: both blocks have `new_count` bytes at least, and
            // the old one is the array's own, used no more.
            unsafe {
                core::ptr::copy_nonoverlapping(block_address, new_address, new_count);
                release_bytes(block_address, old_count);
            }
        }
        return new_address;
    }
    let heap_state = find_heap_state();
    let added_count = (new_count - old_count) as u64;
    if added_count > MAX_TEXT_TOTAL - heap_state.live_bytes
        || !crate::script_memory::check_memory(added_count)
    {
        return core::ptr::null_mut();
    }
    // Safety: the array's own block, which it uses no more at its old
    // address.
    let new_address = unsafe {
        text_heap::extend_block(
            heap_state,
            block_address,
            old_count as u64,
            new_count as u64,
        )
    };
    if !new_address.is_null() {
        heap_state.live_bytes += added_count;
        crate::script_memory::update_stack_limit();
    }
    new_address
}

/// Takes back memory of [`allocate_bytes`].
///
/// # Safety
/// It is such memory, for `byte_count` bytes, and nothing uses it any more.
pub unsafe fn release_bytes(block_address: *mut u8, byte_count: usize) {
    let heap_state = find_heap_state();
    heap_state.live_bytes -= byte_count as u64;
    // Safety: the caller's promise.
    unsafe { text_heap::give_block(heap_state, block_address, byte_count as u64) };
    crate::script_memory::lower_block_memory();
}

/// Where the places whole-number keys were last found at are kept
/// ([`crate::array_blocks::ArrayView::find_key_place`]).
#[inline(always)]
pub fn find_number_hints() -> &'static [AtomicU16; NUMBER_HINT_COUNT] {
    // Safety: the field is the program's own, always mapped; all zeros
    // is a valid state.
    unsafe { &*(NUMBER_HINTS_ADDRESS as *const [AtomicU16; NUMBER_HINT_COUNT]) }
}

/// Where the places the keys of large tables were last found at are
/// kept ([`crate::array_blocks::ArrayView::read_recent_place`]).
#[inline(always)]
pub fn find_recent_places() -> &'static [AtomicU64; RECENT_PLACE_COUNT] {
    // Safety: as [`find_number_hints`].
    unsafe { &*(RECENT_PLACES_ADDRESS as *const [AtomicU64; RECENT_PLACE_COUNT]) }
}

/// The last loop by reference started of those that run
/// (`src/walk_records.rs`); null for none.
pub fn read_walk_record() -> *mut WalkRecord {
    // Safety: a field of the program's memory, for this alone.
    unsafe { *(WALK_RECORD_ADDRESS as *const *mut WalkRecord) }
}

pub fn write_walk_record(walk_record: *mut WalkRecord) {
    // Safety: as above.
    unsafe { *(WALK_RECORD_ADDRESS as *mut *mut WalkRecord) = walk_record };
}

/// The numbers of the last key a large table was found not to have.
#[inline(always)]
pub fn read_miss_numbers() -> LastMiss {
    // Safety: the field is the program's own, always mapped, and a
    // program has one thread; all zeros is no key's.
    unsafe { *(LAST_MISS_ADDRESS as *const LastMiss) }
}

#[inline(always)]
pub fn write_miss_numbers(miss_numbers: LastMiss) {
    const _: () = assert!(size_of::<LastMiss>() == LAST_MISS_SIZE as usize);
    // Safety: as [`read_miss_numbers`].
    unsafe { *(LAST_MISS_ADDRESS as *mut LastMiss) = miss_numbers };
}

/// No table has the address 0.
#[inline(always)]
pub fn forget_last_miss() {
    // Safety: as [`read_miss_numbers`].
    unsafe { *(LAST_MISS_ADDRESS as *mut u64) = 0 };
}

/// What is kept of the short keys read last (`src/key_texts.rs`), at a
/// place.
#[inline(always)]
pub fn read_kept_key(key_place: usize) -> KeptKey {
    // Safety: as [`read_miss_numbers`]; the place is one there is.
    unsafe { *(KEPT_KEYS_ADDRESS as *const KeptKey).add(key_place % KEPT_KEY_COUNT) }
}

#[inline(always)]
pub fn write_kept_key(key_place: usize, kept_key: KeptKey) {
    const _: () = assert!(size_of::<[KeptKey; KEPT_KEY_COUNT]>() == KEPT_KEYS_SIZE as usize);
    // Safety: as [`read_kept_key`].
    unsafe { *(KEPT_KEYS_ADDRESS as *mut KeptKey).add(key_place % KEPT_KEY_COUNT) = kept_key };
}

/// The block kept at a place, which stays there
/// ([`crate::array_blocks::ArrayValue::create_with_text`]).
#[inline(always)]
pub fn read_kept_block(place_index: usize) -> *mut u8 {
    // Safety: the field is the program's own, always mapped, with a
    // place for each index below the count; all zeros is no block.
    unsafe { *(KEPT_BLOCKS_ADDRESS as *const *mut u8).add(place_index % KEPT_BLOCK_COUNT) }
}

/// Puts a block (or null) at a place; the one that was there.
#[inline(always)]
pub fn swap_kept_block(place_index: usize, new_block: *mut u8) -> *mut u8 {
    // Safety: as [`read_kept_block`]; a program has one thread.
    unsafe {
        core::ptr::replace(
            (KEPT_BLOCKS_ADDRESS as *mut *mut u8).add(place_index % KEPT_BLOCK_COUNT),
            new_block,
        )
    }
}

/// What this run's hashes start from: numbers nobody outside knows,
/// picked by the first table.
#[inline(always)]
pub fn find_hash_seed() -> (u64, u64) {
    // Safety: the field is the program's own; all zeros is no seed yet.
    let hash_seed = unsafe { *(HASH_SEED_ADDRESS as *const (u64, u64)) };
    if hash_seed.1 == 0 {
        return pick_hash_seed();
    }
    hash_seed
}

#[cold]
#[inline(never)]
fn pick_hash_seed() -> (u64, u64) {
    let mut seed_numbers = [0u64; 2];
    let mut call_result: i64 = 318;
    // Safety: `getrandom` writes at most the 16 bytes of the array.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") call_result,
            in("rdi") seed_numbers.as_mut_ptr(),
            in("rsi") 16u64,
            in("rdx") 0u64,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    if call_result != 16 {
        // An old Linux: the processor's counter and the stack's place,
        // which Linux picks for each run.
        // Safety: every x86-64 processor has the counter.
        let clock_count = unsafe { core::arch::x86_64::_rdtsc() };
        seed_numbers[0] = clock_count.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        seed_numbers[1] = (&raw const seed_numbers as u64) ^ clock_count.rotate_left(32);
    }
    let hash_seed = (seed_numbers[0], seed_numbers[1] | 1);
    // Safety: the field is the program's own.
    unsafe { *(HASH_SEED_ADDRESS as *mut (u64, u64)) = hash_seed };
    hash_seed
}
