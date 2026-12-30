//! What the arrays of interpreter mode hold (`array_blocks.rs`): its own
//! values, in memory of nphp's allocator, counted as its strings are.

use core::arch::x86_64::*;
use std::alloc::{Layout, alloc, dealloc, realloc};
use std::sync::atomic::{AtomicU16, AtomicU64};

use crate::array_blocks::{
    ARRAY_HEADER_SIZE, ArrayValue, ArrayView, HeldKey, LastMiss, ListFiller, TABLE_PLACE_SIZE,
    fill_table_index, find_block_size,
};
use crate::closure_blocks::ClosureValue;
use crate::key_texts::{KEPT_KEY_COUNT, KeptKey, MOST_PACKED_KEY};
use crate::reference_blocks::ReferenceValue;
use crate::script_value::{ScriptValue, TextValue, release_block_bytes, reserve_block_bytes};
use crate::value_rules::{NumberValue, find_text_key};
use crate::walk_records::WalkRecord;

pub type ItemValue = ScriptValue;
/// A string as the interpreter has it, whose block a longer key uses.
pub type KeyBlock = TextValue;

pub use crate::key_texts::KeyText;

pub use crate::name_hasher::find_process_seed as find_hash_seed;

/// How many places [`find_number_hints`] keeps, of two bytes each.
const NUMBER_HINT_COUNT: usize = 2048;

/// How many places [`find_recent_places`] keeps, of eight bytes each.
const RECENT_PLACE_COUNT: usize = 32;

/// How many freed arrays of one element a thread keeps
/// ([`crate::array_blocks::ArrayValue::create_with_text`]).
pub const KEPT_BLOCK_COUNT: usize = 9;

thread_local! {
    /// The blocks kept, by their place: null for none. What a thread
    /// keeps is lost when it ends, as its lists of small pieces are
    /// (`script_allocator.rs`).
    static KEPT_FIRST_BLOCKS: [core::cell::Cell<*mut u8>; KEPT_BLOCK_COUNT] =
        const { [const { core::cell::Cell::new(core::ptr::null_mut()) }; KEPT_BLOCK_COUNT] };
    /// The strings of one byte `range` gave, by their byte, as their
    /// blocks' addresses: 0 for one not made yet.
    static BYTE_TEXTS: [core::cell::Cell<u64>; 256] =
        const { [const { core::cell::Cell::new(0) }; 256] };
    /// The loops by reference that run (`walk_records.rs`): the last one
    /// started.
    static WALK_RECORD: core::cell::Cell<*mut WalkRecord> =
        const { core::cell::Cell::new(core::ptr::null_mut()) };
    /// The last key a large table was found not to have.
    static LAST_MISS: [core::cell::Cell<u64>; 4] = const { [const { core::cell::Cell::new(0) }; 4] };
    /// What `strtok` keeps, let go of where the script ends
    /// ([`take_token_state`]).
    static TOKEN_STATE: core::cell::Cell<Option<core::mem::ManuallyDrop<TokenState>>> =
        const { core::cell::Cell::new(None) };
    /// The value the array being made takes the place of, for one call
    /// ([`call_with_spare`]): null for none.
    static SPARE_ITEM: core::cell::Cell<*mut ScriptValue> =
        const { core::cell::Cell::new(core::ptr::null_mut()) };
    /// The strings of the short keys read last, as their blocks' addresses
    /// (`key_texts.rs`): lost with their thread as the blocks above are.
    static KEPT_KEYS: [core::cell::Cell<KeptKey>; KEPT_KEY_COUNT] =
        const { [const { core::cell::Cell::new([0; 2]) }; KEPT_KEY_COUNT] };
}

/// What a function that makes a new array gives, whose value takes the
/// place of the target's and which doesn't read that one: the array may
/// take the block of the one there. The target is empty after a call that
/// gave a value, and as it was after one that gave none.
#[inline(always)]
pub fn call_with_spare(
    slot_cells: &mut [ScriptValue],
    target_index: usize,
    give_value: impl FnOnce(&[ScriptValue]) -> Option<ScriptValue>,
) -> Option<ScriptValue> {
    if !matches!(
        slot_cells.get(target_index),
        Some(ScriptValue::ArrayItems(_))
    ) {
        return give_value(slot_cells);
    }
    let mut spare_item = core::mem::replace(&mut slot_cells[target_index], ScriptValue::NoValue);
    let given_value = lend_spare(&mut spare_item, || give_value(slot_cells));
    if given_value.is_none() {
        slot_cells[target_index] = spare_item;
    }
    given_value
}

/// Makes a value that may take the block of the one it takes the place of.
#[inline(always)]
pub fn lend_spare(
    spare_item: &mut ScriptValue,
    give_value: impl FnOnce() -> Option<ScriptValue>,
) -> Option<ScriptValue> {
    SPARE_ITEM.set(spare_item);
    let given_value = give_value();
    SPARE_ITEM.set(core::ptr::null_mut());
    given_value
}

/// The last loop by reference started of those that run; null for none.
pub fn read_walk_record() -> *mut WalkRecord {
    WALK_RECORD.with(core::cell::Cell::get)
}

pub fn write_walk_record(walk_record: *mut WalkRecord) {
    WALK_RECORD.with(|kept_record| kept_record.set(walk_record));
}

/// What `strtok` keeps between calls: the string it was given last, and
/// where in it the next call goes on.
pub struct TokenState {
    pub token_text: ScriptValue,
    pub next_offset: usize,
}

/// What `strtok` kept, which is kept no more.
pub fn take_token_state() -> Option<TokenState> {
    TOKEN_STATE.take().map(core::mem::ManuallyDrop::into_inner)
}

pub fn put_token_state(token_state: TokenState) {
    drop(take_token_state());
    TOKEN_STATE.set(Some(core::mem::ManuallyDrop::new(token_state)));
}

/// What is kept of the short keys read last, at a place.
#[inline(always)]
pub fn read_kept_key(key_place: usize) -> KeptKey {
    KEPT_KEYS.with(|kept_keys| kept_keys[key_place % KEPT_KEY_COUNT].get())
}

#[inline(always)]
pub fn write_kept_key(key_place: usize, kept_key: KeptKey) {
    KEPT_KEYS.with(|kept_keys| kept_keys[key_place % KEPT_KEY_COUNT].set(kept_key));
}

/// The numbers of the last key a large table was found not to have.
#[inline(always)]
pub fn read_miss_numbers() -> LastMiss {
    LAST_MISS.with(|miss_numbers| {
        [
            miss_numbers[0].get(),
            miss_numbers[1].get(),
            miss_numbers[2].get(),
            miss_numbers[3].get(),
        ]
    })
}

#[inline(always)]
pub fn write_miss_numbers(miss_numbers: LastMiss) {
    LAST_MISS.with(|kept_numbers| {
        for (kept_number, miss_number) in kept_numbers.iter().zip(miss_numbers) {
            kept_number.set(miss_number);
        }
    });
}

/// No table has the address 0.
#[inline(always)]
pub fn forget_last_miss() {
    LAST_MISS.with(|kept_numbers| kept_numbers[0].set(0));
}

/// The block kept at a place, which stays there.
#[inline(always)]
pub fn read_kept_block(place_index: usize) -> *mut u8 {
    KEPT_FIRST_BLOCKS.with(|kept_blocks| kept_blocks[place_index % KEPT_BLOCK_COUNT].get())
}

/// Puts a block (or null) at a place; the one that was there.
#[inline(always)]
pub fn swap_kept_block(place_index: usize, new_block: *mut u8) -> *mut u8 {
    KEPT_FIRST_BLOCKS
        .with(|kept_blocks| kept_blocks[place_index % KEPT_BLOCK_COUNT].replace(new_block))
}

/// Where the places whole-number keys were last found at are kept
/// ([`crate::array_blocks::ArrayView::find_key_place`]).
#[inline(always)]
pub fn find_number_hints() -> &'static [AtomicU16; NUMBER_HINT_COUNT] {
    static NUMBER_PLACE_HINTS: [AtomicU16; NUMBER_HINT_COUNT] =
        [const { AtomicU16::new(0) }; NUMBER_HINT_COUNT];
    &NUMBER_PLACE_HINTS
}

/// Where the places the keys of large tables were last found at are
/// kept ([`crate::array_blocks::ArrayView::read_recent_place`]).
#[inline(always)]
pub fn find_recent_places() -> &'static [AtomicU64; RECENT_PLACE_COUNT] {
    static RECENT_KEY_PLACES: [AtomicU64; RECENT_PLACE_COUNT] =
        [const { AtomicU64::new(0) }; RECENT_PLACE_COUNT];
    &RECENT_KEY_PLACES
}

/// Where in a value the byte is that says which one it is, and what it is
/// for a whole number and for the first of those with a block of their own
/// (`item_scans.rs`): a `repr(u8)` enum starts with the number of its form,
/// and a whole number's 8 bytes come after it on their own alignment.
pub const MARK_OFFSET: usize = 0;
pub const INTEGER_MARK: u8 = 3;
pub const FLOAT_MARK: u8 = 4;
pub const FIRST_BLOCK_MARK: u8 = 5;
/// What the byte is for an array that is no reference's.
pub const ARRAY_MARK: u8 = 6;
const _: () = {
    // Safety: a whole number's form is one byte, and its number written.
    let integer_parts = unsafe {
        let integer_value = core::mem::ManuallyDrop::new(ScriptValue::IntegerNumber(7));
        let value_address = &raw const integer_value as *const u8;
        (*value_address, *(value_address.add(8) as *const i64))
    };
    assert!(integer_parts.0 == INTEGER_MARK && integer_parts.1 == 7);
    // Safety: as above.
    let float_parts = unsafe {
        let float_value = core::mem::ManuallyDrop::new(ScriptValue::FloatNumber(7.5));
        let value_address = &raw const float_value as *const u8;
        (*value_address, *(value_address.add(8) as *const f64))
    };
    assert!(float_parts.0 == FLOAT_MARK && float_parts.1 == 7.5);
    // Safety: as above; an address nobody reads from.
    let array_mark = unsafe {
        let array_value = core::mem::transmute::<usize, ArrayValue>(8);
        let array_item = core::mem::ManuallyDrop::new(ScriptValue::ArrayItems(array_value));
        *(&raw const array_item as *const u8)
    };
    assert!(array_mark == ARRAY_MARK);
    assert!(size_of::<Option<ScriptValue>>() == size_of::<ScriptValue>());
};

impl ScriptValue {
    pub const NO_VALUE: ScriptValue = ScriptValue::NoValue;
    pub const NULL_VALUE: ScriptValue = ScriptValue::NullValue;

    #[inline(always)]
    pub fn is_unset(&self) -> bool {
        matches!(self, ScriptValue::NoValue)
    }

    /// Whether it has no value, or `null`: what `isset` says no to.
    #[inline(always)]
    pub fn is_missing(&self) -> bool {
        matches!(self, ScriptValue::NoValue | ScriptValue::NullValue)
    }

    /// Lets go of a string that more places use: `false`, with nothing
    /// done, for any other value. What is in memory is then no use of it.
    #[inline(always)]
    pub fn release_shared_text(&mut self) -> bool {
        matches!(self, ScriptValue::TextString(text_value) if text_value.release_shared())
    }

    /// So many uses more, or less, of the block of a string: that of as
    /// many copies of its bytes. `false`, with nothing done, for another
    /// value.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn count_text_uses(&self, added_count: i32) -> bool {
        let ScriptValue::TextString(text_value) = self else {
            return false;
        };
        text_value.count_uses(added_count);
        true
    }

    /// Whether it is a string, an array, a reference or a closure: what is
    /// counted.
    #[inline(always)]
    pub fn is_block(&self) -> bool {
        matches!(
            self,
            ScriptValue::TextString(_)
                | ScriptValue::ArrayItems(_)
                | ScriptValue::SharedValue(_)
                | ScriptValue::ClosureItem(_)
        )
    }

    #[inline(always)]
    pub fn is_reference(&self) -> bool {
        matches!(self, ScriptValue::SharedValue(_))
    }

    /// Whether it is a whole number or a float.
    #[inline(always)]
    pub fn is_number(&self) -> bool {
        matches!(
            self,
            ScriptValue::IntegerNumber(_) | ScriptValue::FloatNumber(_)
        )
    }

    /// The value as an array's element, which it is in this program.
    #[inline(always)]
    pub fn find_item_mut(&mut self) -> Option<&mut ItemValue> {
        Some(self)
    }

    #[inline(always)]
    pub fn view_reference(&self) -> Option<&ReferenceValue> {
        match self {
            ScriptValue::SharedValue(shared_value) => Some(shared_value),
            _ => None,
        }
    }

    /// The reference it is; the value itself when it is none.
    pub fn take_reference(self) -> Result<ReferenceValue, ScriptValue> {
        match self {
            ScriptValue::SharedValue(shared_value) => Ok(shared_value),
            other_value => Err(other_value),
        }
    }

    pub fn create_shared(shared_value: ReferenceValue) -> ScriptValue {
        ScriptValue::SharedValue(shared_value)
    }

    /// Its whole number, when it is one.
    #[inline(always)]
    pub fn read_whole(&self) -> Option<i64> {
        match self {
            &ScriptValue::IntegerNumber(whole_number) => Some(whole_number),
            _ => None,
        }
    }

    pub fn view_array(&self) -> Option<ArrayView<'_>> {
        match self {
            ScriptValue::ArrayItems(array_value) => Some(array_value.find_view()),
            _ => None,
        }
    }

    /// [`Self::view_array`] of an array that is no reference's.
    #[inline(always)]
    pub fn view_own_array(&self) -> Option<ArrayView<'_>> {
        self.view_array()
    }

    /// What tells its type from another one.
    #[inline(always)]
    pub fn read_type(&self) -> impl PartialEq + Copy + use<> {
        core::mem::discriminant(self)
    }

    /// The array it is; the value itself when it is none.
    #[inline(always)]
    pub fn take_array(self) -> Result<ArrayValue, ScriptValue> {
        match self {
            ScriptValue::ArrayItems(array_value) => Ok(array_value),
            other_value => Err(other_value),
        }
    }

    #[allow(dead_code)]
    pub fn create_closure(closure_value: ClosureValue) -> ScriptValue {
        ScriptValue::ClosureItem(closure_value)
    }

    pub fn create_array(array_value: ArrayValue) -> ScriptValue {
        ScriptValue::ArrayItems(array_value)
    }

    #[inline(always)]
    pub fn create_integer(whole_number: i64) -> ScriptValue {
        ScriptValue::IntegerNumber(whole_number)
    }

    /// Whether an array has this value as a key: `None` for one that is
    /// neither a whole number nor a string.
    #[inline(always)]
    pub fn is_key_of(&self, array_view: ArrayView<'_>) -> Option<bool> {
        let found_item = match self {
            ScriptValue::IntegerNumber(key_number) => {
                return Some(array_view.has_whole_key(*key_number));
            }
            ScriptValue::TextString(key_text) => match HeldKey::create_key(key_text) {
                _ if let Some(key_word) = self.read_letter_word() => {
                    return Some(array_view.has_word_key(key_word));
                }
                Some(held_key) => array_view.find_held_text(held_key),
                None => array_view.find_item(find_text_key(key_text.find_bytes())),
            },
            _ => return None,
        };
        Some(found_item.is_some())
    }

    /// Adds to a whole number, a count far from the largest.
    #[inline(always)]
    pub fn add_whole(&mut self, added_number: i64) {
        if let ScriptValue::IntegerNumber(whole_number) = self {
            *whole_number += added_number;
        }
    }

    /// The word a string of at most 7 bytes has as a key
    /// ([`crate::key_texts`]), when it starts with a letter or any other
    /// byte past the digits, so that it is no whole number.
    #[inline(always)]
    pub fn read_letter_word(&self) -> Option<u64> {
        match self {
            ScriptValue::TextString(text_value) => {
                let key_word = text_value.pack_word();
                ((key_word >> 8) as u8 > b'9').then_some(key_word)
            }
            _ => None,
        }
    }

    /// [`Self::read_letter_word`] of one of many values, most of which
    /// were not written just now ([`TextValue::pack_letter_word`]).
    #[inline(always)]
    pub fn read_settled_word(&self) -> Option<u64> {
        match self {
            ScriptValue::TextString(text_value) => text_value.pack_letter_word(),
            _ => None,
        }
    }

    /// [`Self::read_letter_word`] of four values; `None` when one has none.
    ///
    /// # Safety
    /// The processor has AVX2.
    #[target_feature(enable = "avx2")]
    #[inline]
    pub unsafe fn read_four_words(text_items: [&ScriptValue; 4]) -> Option<__m256i> {
        let mut form_starts = [core::ptr::null::<i64>(); 4];
        for (form_start, text_item) in form_starts.iter_mut().zip(text_items) {
            let ScriptValue::TextString(text_value) = text_item else {
                return None;
            };
            *form_start = text_value.find_form_start().cast();
        }
        // Safety: the blocks are live, and long enough
        // ([`TextValue::find_form_start`]).
        let form_words = unsafe {
            let read_word = |text_index: usize| form_starts[text_index].read_unaligned();
            _mm256_set_epi64x(read_word(3), read_word(2), read_word(1), read_word(0))
        };
        // As [`TextValue::pack_letter_word`] does it.
        let set_numbers = |lane_number: i64| _mm256_set1_epi64x(lane_number);
        let text_lengths = _mm256_and_si256(form_words, set_numbers(0xFF));
        let first_bytes = _mm256_and_si256(form_words, set_numbers(0xFF00));
        let long_lanes = _mm256_cmpgt_epi64(text_lengths, set_numbers(MOST_PACKED_KEY as i64));
        let digit_starts = _mm256_cmpgt_epi64(set_numbers((i64::from(b'9') + 1) << 8), first_bytes);
        let other_lanes = _mm256_or_si256(long_lanes, digit_starts);
        if _mm256_testz_si256(other_lanes, other_lanes) == 0 {
            return None;
        }
        Some(_mm256_add_epi64(
            _mm256_add_epi64(form_words, text_lengths),
            set_numbers(1),
        ))
    }

    /// [`Self::read_letter_word`] of each value; `false` when one has none.
    #[inline(always)]
    pub fn read_letter_words(
        place_items: &[ScriptValue],
        item_words: &mut [core::mem::MaybeUninit<u64>],
    ) -> bool {
        for (item_word, item_value) in item_words.iter_mut().zip(place_items) {
            let Some(key_word) = item_value.read_settled_word() else {
                return false;
            };
            item_word.write(key_word);
        }
        true
    }

    /// The value the array being made takes the place of, asked once for
    /// each call ([`call_with_spare`]).
    #[inline(always)]
    pub fn take_spare_item<'value>() -> Option<&'value mut ScriptValue> {
        // Safety: set while the value is borrowed for this alone, and given
        // once: it is emptied here.
        unsafe { SPARE_ITEM.replace(core::ptr::null_mut()).as_mut() }
    }

    /// Its whole number, or anything for another value.
    #[inline(always)]
    pub fn read_number_bits(&self) -> i64 {
        self.read_whole().unwrap_or(0)
    }

    #[inline(always)]
    pub fn create_number(number_value: NumberValue) -> ScriptValue {
        match number_value {
            NumberValue::IntegerNumber(integer_value) => ScriptValue::IntegerNumber(integer_value),
            NumberValue::FloatNumber(float_value) => ScriptValue::FloatNumber(float_value),
        }
    }

    /// A string of the mode.
    #[inline(always)]
    pub fn create_text(text_value: KeyBlock) -> ScriptValue {
        ScriptValue::TextString(text_value)
    }

    pub fn create_boolean(boolean_value: bool) -> ScriptValue {
        ScriptValue::BooleanValue(boolean_value)
    }

    /// Takes the place of the value: a string of its own; `false` past a
    /// memory limit.
    #[inline(always)]
    pub fn rewrite_text(&mut self, text_bytes: &[u8]) -> bool {
        TextValue::create_joined(text_bytes, b"")
            .map(|text_value| *self = ScriptValue::TextString(text_value))
            .is_some()
    }

    /// A string of at most `most_length` bytes, which `fill_bytes` writes
    /// and says how many there are; `None` past a memory limit.
    pub fn create_filled(
        most_length: usize,
        fill_bytes: impl FnOnce(&mut [u8]) -> usize,
    ) -> Option<ScriptValue> {
        let mut text_bytes = vec![0; most_length];
        let text_length = fill_bytes(&mut text_bytes);
        TextValue::create_joined(&text_bytes[..text_length], b"").map(ScriptValue::TextString)
    }

    /// A string of `text_length` bytes, all of which `write_bytes` writes;
    /// `None` past a memory limit.
    #[inline(always)]
    pub fn create_exact(
        text_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<ScriptValue> {
        TextValue::create_exact(text_length, write_bytes).map(ScriptValue::TextString)
    }

    /// The strings of `byte_count` bytes, each `byte_step` more than the
    /// one before, one byte each. `None` past a memory limit.
    pub fn create_character_list(
        start_byte: u8,
        byte_count: usize,
        byte_step: i16,
    ) -> Option<ArrayValue> {
        BYTE_TEXTS.with(|byte_texts| {
            let mut item_byte = start_byte;
            let mut create_item = || {
                let byte_text = ScriptValue::share_character(byte_texts, item_byte)?;
                item_byte = item_byte.wrapping_add(byte_step as u8);
                Some(byte_text)
            };
            if let Some(array_value) = ArrayValue::rewrite_list(byte_count, &mut create_item) {
                return Some(array_value);
            }
            ScriptValue::fill_character_list(byte_texts, (start_byte, byte_step), byte_count)
        })
    }

    /// [`Self::create_character_list`] in a new block.
    #[inline(never)]
    fn fill_character_list(
        byte_texts: &[core::cell::Cell<u64>; 256],
        (start_byte, byte_step): (u8, i16),
        byte_count: usize,
    ) -> Option<ArrayValue> {
        let mut list_filler = ListFiller::create_filler(byte_count)?;
        let mut item_byte = start_byte;
        for _ in 0..byte_count {
            let byte_text = ScriptValue::share_character(byte_texts, item_byte)?;
            // Safety: as many as the list was made for.
            unsafe { list_filler.add_item(byte_text) };
            item_byte = item_byte.wrapping_add(byte_step as u8);
        }
        Some(list_filler.finish_list())
    }

    /// A string of one byte: another use of the one kept for each byte
    /// ([`BYTE_TEXTS`]). `None` past a memory limit.
    #[inline(always)]
    pub fn create_character(text_byte: u8) -> Option<ScriptValue> {
        BYTE_TEXTS.with(|byte_texts| ScriptValue::share_character(byte_texts, text_byte))
    }

    /// [`Self::create_character`], of the strings kept.
    #[inline(always)]
    fn share_character(
        byte_texts: &[core::cell::Cell<u64>; 256],
        text_byte: u8,
    ) -> Option<ScriptValue> {
        let mut kept_address = byte_texts[usize::from(text_byte)].get();
        if kept_address == 0 {
            kept_address = ScriptValue::keep_character(text_byte)?;
        }
        // Safety: the address of a string that is never let go of.
        let kept_text = core::mem::ManuallyDrop::new(unsafe {
            core::mem::transmute::<u64, TextValue>(kept_address)
        });
        Some(ScriptValue::TextString(TextValue::clone(&kept_text)))
    }

    #[cold]
    #[inline(never)]
    fn keep_character(text_byte: u8) -> Option<u64> {
        let text_value = TextValue::create_joined(&[text_byte], b"")?;
        // Safety: a string is the address of its block, 8 bytes and never 0.
        let kept_address = unsafe { core::mem::transmute::<TextValue, u64>(text_value) };
        BYTE_TEXTS.with(|byte_texts| byte_texts[usize::from(text_byte)].set(kept_address));
        Some(kept_address)
    }

    /// `.=` on a string: `false` past a memory limit.
    pub fn append_text(&mut self, added_bytes: &[u8]) -> bool {
        let ScriptValue::TextString(text_value) = self else {
            return false;
        };
        if text_value.append_bytes(added_bytes) {
            return true;
        }
        match TextValue::create_joined(text_value.find_bytes(), added_bytes) {
            Some(joined_value) => {
                *text_value = joined_value;
                true
            }
            None => false,
        }
    }

    /// `$text[<offset>] = <byte>` on a string: `false` past a memory limit.
    pub fn write_character(&mut self, byte_offset: usize, text_byte: u8) -> bool {
        match self {
            ScriptValue::TextString(text_value) => text_value.write_byte(byte_offset, text_byte),
            _ => false,
        }
    }

    /// The array it is, to change.
    #[inline(always)]
    pub fn find_array_mut(&mut self) -> Option<&mut ArrayValue> {
        match self {
            ScriptValue::ArrayItems(array_value) => Some(array_value),
            _ => None,
        }
    }
}

/// How a string that is looked for starts ([`TextValue::read_start_word`]).
#[derive(Clone, Copy)]
pub struct TextStart(u64);

impl TextStart {
    #[inline(always)]
    pub fn read_start(needle_item: &ScriptValue) -> Option<TextStart> {
        match needle_item {
            ScriptValue::TextString(text_value) => Some(TextStart(text_value.read_start_word())),
            _ => None,
        }
    }

    /// The first place that has a string that starts as this one does, or
    /// that has no string at all; how many there are when none does.
    #[inline(always)]
    pub fn find_text_stop(self, place_items: &[ScriptValue]) -> usize {
        place_items
            .iter()
            .position(|item_value| self.may_stop(item_value))
            .unwrap_or(place_items.len())
    }

    /// Whether the value is no string, or one that starts as this one does.
    #[inline(always)]
    pub fn may_stop(self, item_value: &ScriptValue) -> bool {
        match item_value {
            ScriptValue::TextString(text_value) => text_value.read_start_word() == self.0,
            _ => true,
        }
    }
}

/// What the interpreter puts in an array: its value as it is. (Code from
/// `eval` in a compiled program makes it the program's:
/// `runtime/item_crossing.rs`.)
#[inline(always)]
pub fn create_item(script_value: ScriptValue) -> Option<ItemValue> {
    Some(script_value)
}

/// The value of [`create_item`] back.
#[inline(always)]
pub fn take_item(item_value: ItemValue) -> Option<ScriptValue> {
    Some(item_value)
}

/// An array's value as the interpreter's own.
#[inline(always)]
pub fn read_item(item_value: &ItemValue) -> Option<ScriptValue> {
    Some(item_value.clone())
}

/// Puts a copy of an array's element in a slot; `false`, with nothing
/// done, past a memory limit.
#[inline(always)]
pub fn put_item(slot_cell: &mut ScriptValue, item_value: &ItemValue) -> bool {
    slot_cell.put_copy(item_value);
    true
}

/// The key a string of the interpreter's is.
#[inline(always)]
pub fn create_key_text(text_value: &TextValue) -> Option<KeyText> {
    Some(KeyText::share_text(text_value))
}

/// The string the key at a place of an array is, as the interpreter's.
#[inline(always)]
pub fn read_key_text(key_place: usize, key_text: &KeyText) -> Option<TextValue> {
    key_text.read_text(key_place)
}

/// Whether a key of an array is a string of the interpreter's.
#[inline(always)]
pub fn is_same_key(key_text: &KeyText, text_value: &TextValue) -> bool {
    key_text.read_word() == KeyText::find_word(text_value)
        || key_text
            .find_block()
            .is_some_and(|held_text| held_text.is_same_text(text_value))
}

/// The string an array keeps of a key; `None` past a memory limit.
pub fn create_text_key(key_bytes: &[u8]) -> Option<KeyText> {
    KeyText::create_text(key_bytes)
}

/// The layout of an array's block; `None` for a size no block has.
#[inline(always)]
fn find_layout(byte_count: usize) -> Option<Layout> {
    Layout::from_size_align(byte_count, 8).ok()
}

/// What `use_source` makes of this thread's own random numbers, for a
/// script that gave no seed.
pub fn use_random<Made>(
    use_source: impl FnOnce(&mut crate::random_source::RandomSource) -> Made,
) -> Made {
    thread_local! {
        /// The state of the source; 0 before the first use.
        static RANDOM_STATE: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
    }
    RANDOM_STATE.with(|random_state| {
        let mut state_number = random_state.get();
        if state_number == 0 {
            let mut state_bytes = [0; 8];
            crate::seeded_source::fill_secure_bytes(&mut state_bytes);
            state_number = u64::from_le_bytes(state_bytes);
        }
        let mut random_source = crate::random_source::RandomSource::create_from_seed(state_number);
        let made_value = use_source(&mut random_source);
        random_state.set(random_source.find_state());
        made_value
    })
}

/// Memory for an array, counted against the memory limit; null past it.
#[inline(always)]
pub fn allocate_bytes(byte_count: usize) -> *mut u8 {
    let Some(block_layout) = find_layout(byte_count) else {
        return core::ptr::null_mut();
    };
    if !reserve_block_bytes(byte_count as u64) {
        return core::ptr::null_mut();
    }
    // Safety: a block is a header at least, so the size isn't 0.
    let block_address = unsafe { alloc(block_layout) };
    if block_address.is_null() {
        release_block_bytes(byte_count as u64);
    }
    block_address
}

/// Memory of [`allocate_bytes`] made larger or smaller, with its bytes;
/// null, with the memory as it was, past the limit.
pub fn resize_bytes(block_address: *mut u8, old_count: usize, new_count: usize) -> *mut u8 {
    let (Some(old_layout), Some(_)) = (find_layout(old_count), find_layout(new_count)) else {
        return core::ptr::null_mut();
    };
    if new_count < old_count {
        // Safety: as below.
        let new_address = unsafe { realloc(block_address, old_layout, new_count) };
        if !new_address.is_null() {
            release_block_bytes((old_count - new_count) as u64);
        }
        return new_address;
    }
    let added_count = (new_count - old_count) as u64;
    if !reserve_block_bytes(added_count) {
        return core::ptr::null_mut();
    }
    // Safety: the array's own block, of this layout; the new size isn't 0
    // and fits a layout.
    let new_address = unsafe { realloc(block_address, old_layout, new_count) };
    if new_address.is_null() {
        release_block_bytes(added_count);
    }
    new_address
}

/// Takes back memory of [`allocate_bytes`].
///
/// # Safety
/// It is such memory, for `byte_count` bytes, and nothing uses it any more.
#[inline(always)]
pub unsafe fn release_bytes(block_address: *mut u8, byte_count: usize) {
    if let Some(block_layout) = find_layout(byte_count) {
        // Safety: the caller's promise.
        unsafe { dealloc(block_address, block_layout) };
        release_block_bytes(byte_count as u64);
    }
}

/// The index of a table with room for exactly its keys, for a compiled
/// program's constant data.
pub fn create_table_index(key_hashes: impl Iterator<Item = u32>, room_count: u32) -> Vec<u8> {
    let index_size = find_block_size(true, room_count)
        - ARRAY_HEADER_SIZE
        - TABLE_PLACE_SIZE * room_count as usize;
    // In whole numbers, for the places of 4 bytes.
    let mut index_words = vec![0u32; index_size.div_ceil(4)];
    // Safety: the index's size and alignment for this room; the hashes are
    // those of the table's keys, as many as its room.
    unsafe { fill_table_index(key_hashes, room_count, index_words.as_mut_ptr() as *mut u8) };
    let mut index_bytes: Vec<u8> = index_words
        .iter()
        .flat_map(|index_word| index_word.to_le_bytes())
        .collect();
    index_bytes.truncate(index_size);
    index_bytes
}
