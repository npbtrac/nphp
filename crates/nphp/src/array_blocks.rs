//! PHP's arrays (epic 18, #128), written once for both modes: nphp's
//! interpreter builds this file, and so does each piece of the runtime a
//! compiled program carries. `dev-docs/06-memory-design.md` says how an
//! array is kept and why.
//!
//! An array is one block: a header of 32 bytes ([`ArrayHeader`]), then its
//! values, 16 bytes each. A list (the keys 0, 1, 2, ... in order) has
//! nothing else; a table has its keys, their hashes and an index after the
//! values. A place whose element was taken out keeps no value, and the
//! index has no place of it.
//!
//! What a value is, and where memory comes from, is the mode's own
//! (`crate::array_items`): interpreter mode keeps its own values, a
//! compiled program (and code from `eval` in it) the program's cells.

use core::marker::PhantomData;
use core::ops::Deref;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU16, AtomicU64, Ordering};

use crate::array_items::{
    FIRST_BLOCK_MARK, ItemValue, KEPT_BLOCK_COUNT, KeyText, allocate_bytes, find_hash_seed,
    find_number_hints, find_recent_places, forget_last_miss, read_kept_block, read_miss_numbers,
    release_bytes, resize_bytes, swap_kept_block, write_miss_numbers,
};
use crate::item_scans::{copy_item_bytes, find_most_mark, has_block_items, write_number_run};
use crate::key_texts::{are_packed_words, is_packed_word, pack_key_bytes};
use crate::name_hasher::NameHasher;
use crate::reference_blocks::{ReferenceValue, SpreadSharing};
#[cfg(not(nphp_runtime))]
use crate::script_value::TextValue;
use crate::value_rules::float_power::is_path_fused;
use crate::value_rules::{PointerUse, ValueView};
use crate::walk_records::move_walk_records;

#[path = "array_copies.rs"]
#[allow(dead_code)]
mod array_copies;
#[path = "array_edits.rs"]
#[allow(dead_code)]
mod array_edits;
#[path = "array_fillers.rs"]
mod array_fillers;
#[path = "array_renewals.rs"]
#[allow(dead_code)]
mod array_renewals;
#[path = "row_keys.rs"]
mod row_keys;
#[allow(unused_imports)]
pub use array_copies::{HeldItems, MOST_COMPARED_ITEMS, NewItems, find_first_places, keeps_list};
#[allow(unused_imports)]
pub use array_edits::ElementRun;
pub use array_fillers::{
    ItemRun, ListFiller, MOST_COUNTED_ITEMS, RUN_STEP, TableFiller, TableKey, ValueCounter,
    hide_number, hide_word,
};
#[allow(unused_imports)]
use array_fillers::{MOST_COMPARED_KEYS, find_key_word};
#[allow(unused_imports)]
pub use array_renewals::is_flat_array;
#[allow(unused_imports)]
pub use row_keys::{LikeRows, RowKey, WIDE_ROWS, find_last_row, find_row_places, read_plain_key};

/// The use count of an array that is never freed: the empty one, and
/// those written in the script of a compiled program.
pub const UNCOUNTED_USES: u32 = u32::MAX;
/// [`ArrayHeader::block_kind`] of an array.
pub const ARRAY_KIND: u8 = 1;
/// [`ArrayHeader::block_form`] of an array with the keys 0, 1, 2, ...
pub const LIST_FORM: u8 = 0;
/// One with keys of its own.
pub const TABLE_FORM: u8 = 1;
/// A table whose hashes were worked out when the program was compiled
/// ([`WRITTEN_SEED`]), not with the numbers this process picked: they are
/// worked out again before it gets a key.
pub const WRITTEN_FORM: u8 = 3;
/// The bit of the form of an array some elements of which may be
/// references (`$list[0] = &$value`): a list, a table or a written table
/// as the bits below it say. So every quick way that looks for one of the
/// forms above leaves such an array to the ways that look through
/// references, and an array without any pays for no look. Compiled code
/// that compares a form with [`LIST_FORM`] sees it as a number below 0.
pub const SHARED_FORM: u8 = 0x80;
/// The bits of a form that say a table is one of [`WRITTEN_FORM`].
const WRITTEN_BIT: u8 = 2;
/// [`ArrayHeader::collector_marks`] of an array a `foreach` by reference
/// walks ([`crate::walk_records`]): where its elements are moved, the
/// walks are told.
pub const WALKED_MARK: u8 = 1;
/// The same of one with [`SHARED_FORM`] that has one reference at most:
/// it is a plain array again once that one is a value again.
const SOLE_MARK: u8 = 2;
/// What the hashes of a [`WRITTEN_FORM`] table start from.
pub const WRITTEN_SEED: (u64, u64) = (0x243F_6A88_85A3_08D3, 0x1319_8A2E_0370_7345);

/// The room of an array's first block when elements are added one by one.
const FIRST_ROOM: u32 = 4;

/// The place a freed list of the first room is kept at
/// ([`keep_first_block`]); a table of one key is kept at one of the
/// places before it, by its key's hash.
const KEPT_LIST_PLACE: usize = KEPT_BLOCK_COUNT - 1;
/// The longest string key a kept table holds, in bytes: a kept block
/// keeps its key's string from being freed.
const MOST_KEPT_KEY: usize = 32;
/// A key's place among those tables is the highest bits of its word times
/// this number, moved down this far. Of the numbers tried it spreads
/// keys that differ in one letter best, wherever that letter is.
const KEPT_PLACE_FACTOR: u64 = 0x94D0_49BB_1331_11EB;
const KEPT_PLACE_SHIFT: u32 = 61;

/// The bit of a hash that says its key is a string.
const TEXT_KEY_FLAG: u32 = 1 << 31;
/// [`ArrayHeader::key_marks`] of a table known to have had whole numbers
/// as its keys only, since it was made: no string is looked for in it.
/// A table that is not known to is without it, whatever its keys.
const NUMBER_KEYS_MARK: u8 = 1;
/// [`ArrayHeader::key_marks`] of a table known to have had strings as its
/// keys only, since it was made: no whole number is looked for in it,
/// and a place that has a key has a string (improvement 18.3). A table
/// that is not known to is without it, whatever its keys.
pub const TEXT_KEYS_MARK: u8 = 2;
/// The most room of an array copied as its bytes are
/// ([`ArrayValue::copy_block`]): a larger one may have much room with
/// nothing in it, which is not worth copying.
const SMALL_COPY_ROOM: u32 = 8;
/// The most elements an array has room for: more than fit in all the
/// memory a script may hold, so no sum of sizes below can overflow.
const MOST_ROOM: u64 = 1 << 30;
/// The most room a list may have in the block of one that had more than it
/// needs: 1 KiB of places.
const MOST_SPARE_ROOM: usize = 64;
/// The most room whose index has places of one byte.
const MOST_BYTE_ROOM: u32 = 128;
/// The most places of a table that are read one after the other for a
/// whole-number key, with no hash worked out
/// ([`ArrayView::scan_number_place`]): a table with more is searched
/// by its index.
const MOST_SCANNED_PLACES: u32 = 4;
/// The most places a table uses while the places its keys were last found
/// at are looked for among those of all tables ([`find_number_hints`]):
/// for a whole number, and for a string whose hash the code has. There
/// are 2,048 of them, so a larger table finds another key's place there
/// more often than its own, and looks at that place for nothing: one
/// read of the table's memory. Up to this many places that memory is
/// near (the keys of 16,384 places are 128 KiB) and the look costs less
/// than it saves; past it each such read is a wait, and the keys are
/// looked for among a few places kept with what says whose they are
/// ([`ArrayView::read_recent_place`]), so nothing of the table is read
/// for another key (improvement 18.3).
pub const MOST_HINTED_PLACES: u32 = 16_384;
/// [`MOST_HINTED_PLACES`] for a string worked out when the script runs,
/// which is looked for by its bytes ([`ArrayView::find_text_hint`]):
/// another key's place there costs two reads, of the table's key and of
/// that key's own bytes, anywhere in memory.
const MOST_TEXT_HINTED_PLACES: u32 = 1024;
/// What an array with no key has as its next one.
pub const NO_NEXT_KEY: i64 = i64::MIN;
/// The bits of a list's next key that are its next place when `[] = ...`
/// writes there: all but the first, so that [`NO_NEXT_KEY`] is the place
/// 0 of a list with no element. (A list's next key is never below 0
/// otherwise.)
pub const NEXT_KEY_BITS: i64 = i64::MAX;

/// Where a list's [`ArrayHeader::key_marks`] keep the room PHP's own
/// array had when the list was last made shorter, as a power of two
/// ([`find_php_room`]); 0 for a list that never was, and for one that
/// never had more than the room of PHP's smallest array. A table's marks
/// ([`NUMBER_KEYS_MARK`], [`TEXT_KEYS_MARK`]) are the two bits below it.
const KEPT_ROOM_SHIFT: u8 = 2;
/// The room of PHP's smallest array.
const FIRST_PHP_ROOM: u64 = 8;
/// The first whole-number key that makes a table of an array with no
/// element: the keys below it have a place in PHP's smallest array.
const FIRST_PHP_KEY: i64 = FIRST_PHP_ROOM as i64;

/// The most room of a list that [`ArrayValue::empty_list`] keeps: 2,080
/// bytes with its header.
pub const MOST_KEPT_ROOM: u32 = 128;
/// The most values [`ArrayValue::refill_list`] copies: past them, sharing
/// the array until it is changed costs less.
pub const MOST_REFILLED_VALUES: u32 = 8;

pub const ARRAY_HEADER_SIZE: usize = 32;
pub const ARRAY_ITEM_SIZE: usize = 16;
/// What a place takes in a table: its value, its key and its hash.
pub const TABLE_PLACE_SIZE: usize = ARRAY_ITEM_SIZE + 8 + 4;
/// Where an array's `element_count` is, for the compiled code.
pub const ELEMENT_COUNT_OFFSET: usize = 8;
/// Where an array's `used_count` is.
pub const USED_COUNT_OFFSET: usize = 12;
/// Where the rest of what the compiled code reads is.
pub const BLOCK_FORM_OFFSET: usize = 5;
pub const KEY_MARKS_OFFSET: usize = 6;
pub const ROOM_COUNT_OFFSET: usize = 16;
pub const POINTER_PLACE_OFFSET: usize = 20;
pub const NEXT_KEY_OFFSET: usize = 24;

/// How an array's block starts.
#[derive(Debug)]
#[repr(C)]
pub struct ArrayHeader {
    /// How many places use the array, or [`UNCOUNTED_USES`].
    use_count: u32,
    block_kind: u8,
    block_form: u8,
    /// A table's [`NUMBER_KEYS_MARK`] or [`TEXT_KEYS_MARK`], or 0; a
    /// list's room in PHP, from [`KEPT_ROOM_SHIFT`] up.
    key_marks: u8,
    /// The collector's (epic 22).
    collector_marks: u8,
    /// How many elements it has.
    element_count: u32,
    /// How many places are used, those of elements taken out included.
    used_count: u32,
    /// How many places there is room for.
    room_count: u32,
    /// The array's own pointer (story 4).
    pointer_place: u32,
    /// The key `$list[] = ...` takes, or [`NO_NEXT_KEY`] (0).
    next_key: i64,
}

const _: () = {
    assert!(size_of::<ArrayHeader>() == ARRAY_HEADER_SIZE);
    assert!(size_of::<ItemValue>() == ARRAY_ITEM_SIZE);
    assert!(align_of::<ItemValue>() == 8);
    assert!(size_of::<KeyText>() == 8);
    assert!(size_of::<ArrayValue>() == 8);
    assert!(core::mem::offset_of!(ArrayHeader, element_count) == ELEMENT_COUNT_OFFSET);
    assert!(core::mem::offset_of!(ArrayHeader, used_count) == USED_COUNT_OFFSET);
    assert!(core::mem::offset_of!(ArrayHeader, block_form) == BLOCK_FORM_OFFSET);
    assert!(core::mem::offset_of!(ArrayHeader, key_marks) == KEY_MARKS_OFFSET);
    assert!(core::mem::offset_of!(ArrayHeader, room_count) == ROOM_COUNT_OFFSET);
    assert!(core::mem::offset_of!(ArrayHeader, pointer_place) == POINTER_PLACE_OFFSET);
    assert!(core::mem::offset_of!(ArrayHeader, next_key) == NEXT_KEY_OFFSET);
    // As a new one's words are written (`ArrayValue::start_block`).
    assert!(core::mem::offset_of!(ArrayHeader, block_kind) == 4 && BLOCK_FORM_OFFSET == 5);
    assert!(KEY_MARKS_OFFSET == 6 && ELEMENT_COUNT_OFFSET == 8 && USED_COUNT_OFFSET == 12);
    assert!(ROOM_COUNT_OFFSET == 16 && POINTER_PLACE_OFFSET == 20 && NEXT_KEY_OFFSET == 24);
    assert!(cfg!(target_endian = "little"));
};

/// The [`ArrayHeader::key_marks`] of a list made with this room: PHP's
/// array for a list written with as many elements has room for them from
/// the start ([`find_php_room`]).
#[inline(always)]
fn find_room_marks(room_count: u32) -> u8 {
    if u64::from(room_count) <= FIRST_PHP_ROOM {
        return 0;
    }
    (room_count.next_power_of_two().trailing_zeros() as u8) << KEPT_ROOM_SHIFT
}

/// The empty array: one for all, never counted and never written to.
static EMPTY_ARRAY: ArrayHeader = ArrayHeader {
    use_count: UNCOUNTED_USES,
    block_kind: ARRAY_KIND,
    block_form: LIST_FORM,
    key_marks: 0,
    collector_marks: 0,
    element_count: 0,
    used_count: 0,
    room_count: 0,
    pointer_place: 0,
    next_key: NO_NEXT_KEY,
};

/// A key, after PHP's rules (`'8'` is 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrayKey<'key> {
    WholeNumber(i64),
    TextKey(&'key [u8]),
}

/// Why an array can't be written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrayFailure {
    /// A memory limit.
    MemoryShortage,
    /// `$list[] = ...` past the largest key.
    NextKeyTaken,
}

/// Whether two strings of one length, 16 bytes at most, hold the same
/// bytes: two pieces of each that overlap, or the first, middle and last
/// byte of three at most.
#[allow(dead_code)]
#[inline(always)]
fn is_short_same(left_bytes: &[u8], right_bytes: &[u8]) -> bool {
    if let (Some(left_first), Some(left_last), Some(right_first), Some(right_last)) = (
        left_bytes.first_chunk::<8>(),
        left_bytes.last_chunk::<8>(),
        right_bytes.first_chunk::<8>(),
        right_bytes.last_chunk::<8>(),
    ) {
        u64::from_le_bytes(*left_first) == u64::from_le_bytes(*right_first)
            && u64::from_le_bytes(*left_last) == u64::from_le_bytes(*right_last)
    } else if let (Some(left_first), Some(left_last), Some(right_first), Some(right_last)) = (
        left_bytes.first_chunk::<4>(),
        left_bytes.last_chunk::<4>(),
        right_bytes.first_chunk::<4>(),
        right_bytes.last_chunk::<4>(),
    ) {
        u32::from_le_bytes(*left_first) == u32::from_le_bytes(*right_first)
            && u32::from_le_bytes(*left_last) == u32::from_le_bytes(*right_last)
    } else {
        let middle_index = left_bytes.len() / 2;
        left_bytes.first() == right_bytes.first()
            && left_bytes.get(middle_index) == right_bytes.get(middle_index)
            && left_bytes.last() == right_bytes.last()
    }
}

/// One use of an array's block.
#[repr(transparent)]
pub struct ArrayValue {
    header_address: NonNull<ArrayHeader>,
}

/// An array looked at, for as long as something else uses it.
#[derive(Clone, Copy)]
pub struct ArrayView<'array> {
    header_address: NonNull<ArrayHeader>,
    array_life: PhantomData<&'array ArrayHeader>,
}

impl core::fmt::Debug for ArrayView<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "array of {}", self.count_elements())
    }
}

/// The same keys and values in the same order, to the last bit: for the
/// arrays written in a script.
impl PartialEq for ArrayValue {
    fn eq(&self, other_value: &Self) -> bool {
        let (left_view, right_view) = (self.find_view(), other_value.find_view());
        if left_view == right_view {
            return true;
        }
        if left_view.count_elements() != right_view.count_elements() {
            return false;
        }
        let (mut left_place, mut right_place) = (0, 0);
        while let (Some(left_index), Some(right_index)) = (
            left_view.find_next_place(left_place),
            right_view.find_next_place(right_place),
        ) {
            (left_place, right_place) = (left_index + 1, right_index + 1);
            let is_same_item = match (
                left_view.find_place_value(left_index),
                right_view.find_place_value(right_index),
            ) {
                (Some(left_item), Some(right_item)) => is_same_written(left_item, right_item),
                _ => false,
            };
            if !is_same_item
                || left_view.find_place_key(left_index) != right_view.find_place_key(right_index)
            {
                return false;
            }
        }
        true
    }
}

/// Whether a key is these bytes, for one that is not that very string.
#[inline(always)]
fn is_same_key(key_text: &KeyText, key_bytes: &[u8]) -> bool {
    key_text.is_same_key(pack_key_bytes(key_bytes), key_bytes)
}

fn is_same_written(left_item: &ItemValue, right_item: &ItemValue) -> bool {
    match (left_item.view_value(), right_item.view_value()) {
        (ValueView::FloatNumber(left_float), ValueView::FloatNumber(right_float)) => {
            left_float.to_bits() == right_float.to_bits()
        }
        (ValueView::ArrayItems(_), ValueView::ArrayItems(_)) => {
            match (
                left_item.clone().take_array(),
                right_item.clone().take_array(),
            ) {
                (Ok(left_array), Ok(right_array)) => left_array == right_array,
                _ => false,
            }
        }
        (left_view, right_view) => left_view == right_view,
    }
}

/// The same block.
impl PartialEq for ArrayView<'_> {
    fn eq(&self, other_view: &Self) -> bool {
        self.header_address == other_view.header_address
    }
}

/// What a search that did not find a key knows of it
/// ([`ArrayValue::search_own_text`]): its hash, and the position of the
/// index its place goes to. [`ArrayValue::add_missed_text`] adds the
/// element with it, so the key is hashed once and the index walked once.
#[derive(Clone, Copy)]
pub struct MissedKey {
    key_hash: u32,
    index_position: u32,
}

/// The last bytes of a string key that is not packed and its length as one
/// number: what the place it was last found at is kept by. A packed one
/// is a number as it is.
#[inline(always)]
fn join_end_word(end_word: u64, key_length: usize) -> u64 {
    end_word ^ (key_length as u64) << 56
}

/// The last string key a table was searched for and does not have:
/// the script that asks `isset`, `empty` and `??` for one key, or that
/// takes an element out and writes it again, asks for the key it asked
/// for before. Four numbers, all of what the search needs to say so again
/// with nothing of the table read and nothing hashed: the table's
/// address with the key's length above it, the key ([`SearchedKey::read_exact`]),
/// and what [`MissedKey`] has. Forgotten ([`forget_last_miss`]) when the
/// index of any table changes and when any table's memory is given back,
/// so it is never of a table that has the key since.
pub type LastMiss = [u64; 4];

/// Where the length is in the first number of a [`LastMiss`]: no address
/// is that large.
const MISS_LENGTH_SHIFT: u32 = 56;

/// A string key a table is searched for: its bytes, or a string the
/// caller holds ([`HeldKey`]), of which less is read.
pub trait SearchedKey: Copy {
    /// The key as one number, which others may have: the word a table
    /// keeps for a packed one, else [`join_end_word`].
    fn read_word(self) -> u64;
    /// The word a table keeps for the key, 0 for one that is not packed.
    fn read_packed(self) -> u64;
    /// [`hash_array_key`] of the key.
    fn hash_key(self, hash_seed: (u64, u64)) -> u32;
    /// Whether the string of a table's key has the same bytes.
    fn is_held_key(self, held_text: &KeyText) -> bool;
    /// The key as two numbers that no other key of its length has, and
    /// its length; `None` for one of more than 16 bytes.
    fn read_exact(self) -> Option<([u64; 2], usize)>;
}

/// The bytes of a string, no whole number, looked for as a key.
#[derive(Clone, Copy)]
pub struct ByteKey<'text> {
    key_bytes: &'text [u8],
    /// The key as a table keeps it, 0 for one that is not packed
    /// ([`pack_key_bytes`]).
    packed_word: u64,
}

impl<'text> ByteKey<'text> {
    #[inline(always)]
    pub fn create_key(key_bytes: &'text [u8]) -> ByteKey<'text> {
        ByteKey {
            key_bytes,
            packed_word: pack_key_bytes(key_bytes),
        }
    }
}

impl SearchedKey for ByteKey<'_> {
    #[inline(always)]
    fn read_packed(self) -> u64 {
        self.packed_word
    }

    #[inline(always)]
    fn read_word(self) -> u64 {
        if self.packed_word != 0 {
            return self.packed_word;
        }
        let end_word = match self.key_bytes.last_chunk::<8>() {
            Some(last_bytes) => u64::from_le_bytes(*last_bytes),
            None => 0,
        };
        join_end_word(end_word, self.key_bytes.len())
    }

    #[inline(always)]
    fn hash_key(self, hash_seed: (u64, u64)) -> u32 {
        if self.packed_word != 0 {
            return hash_key_word(hash_seed, self.packed_word) | TEXT_KEY_FLAG;
        }
        hash_long_key(hash_seed, self.key_bytes)
    }

    #[inline(always)]
    fn is_held_key(self, held_text: &KeyText) -> bool {
        held_text.is_same_key(self.packed_word, self.key_bytes)
    }

    #[inline(always)]
    fn read_exact(self) -> Option<([u64; 2], usize)> {
        let key_length = self.key_bytes.len();
        if self.packed_word != 0 {
            return Some(([self.packed_word, 0], key_length));
        }
        match (
            self.key_bytes.first_chunk::<8>(),
            self.key_bytes.last_chunk::<8>(),
        ) {
            (Some(first_bytes), Some(last_bytes)) if key_length <= 16 => Some((
                [
                    u64::from_le_bytes(*first_bytes),
                    u64::from_le_bytes(*last_bytes),
                ],
                key_length,
            )),
            _ => None,
        }
    }
}

/// A string of interpreter mode, no whole number and of 16 bytes at
/// most, looked for as a key: what a search needs is worked out of the two
/// words its block has it in, and it is compared with a table's keys as
/// they are, so nothing waits for a string just made to be in memory
/// whole.
#[cfg(not(nphp_runtime))]
#[derive(Clone, Copy)]
pub struct HeldKey<'text> {
    key_text: &'text TextValue,
    /// The key as a table keeps it, 0 for one that is not packed.
    packed_word: u64,
    key_length: usize,
}

#[cfg(not(nphp_runtime))]
impl<'text> HeldKey<'text> {
    /// `None` for a longer string, and for one that starts as a whole
    /// number does.
    #[inline(always)]
    pub fn create_key(key_text: &'text TextValue) -> Option<HeldKey<'text>> {
        let (first_byte, key_length) = key_text.read_key_start()?;
        (first_byte > b'9').then_some(HeldKey {
            key_text,
            packed_word: key_text.pack_word(),
            key_length,
        })
    }

    /// The bytes as one number, the first the lowest.
    #[inline(always)]
    fn read_bytes(self) -> u128 {
        self.key_text.read_packed().unwrap_or_default().0
    }

    /// The last 8 bytes of a key that is not packed.
    #[inline(always)]
    fn read_end(self) -> u64 {
        (self.read_bytes() >> ((8 * (self.key_length - 8)) & 127)) as u64
    }
}

#[cfg(not(nphp_runtime))]
impl SearchedKey for HeldKey<'_> {
    #[inline(always)]
    fn read_packed(self) -> u64 {
        self.packed_word
    }

    #[inline(always)]
    fn read_word(self) -> u64 {
        if self.packed_word != 0 {
            return self.packed_word;
        }
        join_end_word(self.read_end(), self.key_length)
    }

    #[inline(always)]
    fn hash_key(self, hash_seed: (u64, u64)) -> u32 {
        if self.packed_word != 0 {
            return hash_key_word(hash_seed, self.packed_word) | TEXT_KEY_FLAG;
        }
        let packed_hash = NameHasher::hash_packed(hash_seed, self.read_bytes(), self.key_length);
        (packed_hash >> 32) as u32 | TEXT_KEY_FLAG
    }

    #[inline(always)]
    fn is_held_key(self, held_text: &KeyText) -> bool {
        if self.packed_word != 0 {
            return held_text.read_word() == self.packed_word;
        }
        held_text
            .find_block()
            .is_some_and(|held_text| held_text.is_same_text(self.key_text))
    }

    #[inline(always)]
    fn read_exact(self) -> Option<([u64; 2], usize)> {
        let key_length = self.key_length;
        Some((
            if self.packed_word != 0 {
                [self.packed_word, 0]
            } else {
                [self.read_bytes() as u64, self.read_end()]
            },
            key_length,
        ))
    }
}

/// The hash of the word a table keeps for a whole number or a packed
/// string ([`crate::key_texts`]): both halves of a product of 128 bits by
/// numbers nobody outside knows.
#[inline(always)]
pub fn hash_key_word(hash_seed: (u64, u64), key_word: u64) -> u32 {
    let number_product = u128::from(key_word ^ hash_seed.0) * u128::from(hash_seed.1 | 1);
    // Hidden, or the compiler takes the upper half of each before it joins
    // them: one step more for every key.
    let joined_halves = hide_word(number_product as u64 ^ (number_product >> 64) as u64);
    (joined_halves >> 32) as u32
}

/// The hash of a string that is not packed.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
fn hash_long_key(hash_seed: (u64, u64), key_bytes: &[u8]) -> u32 {
    (NameHasher::hash_bytes(hash_seed, key_bytes) >> 32) as u32 | TEXT_KEY_FLAG
}

/// The hash of a key, with [`TEXT_KEY_FLAG`] when it is a string.
#[inline(always)]
pub fn hash_array_key(hash_seed: (u64, u64), array_key: ArrayKey<'_>) -> u32 {
    match array_key {
        ArrayKey::WholeNumber(key_number) => {
            hash_key_word(hash_seed, key_number as u64) & !TEXT_KEY_FLAG
        }
        ArrayKey::TextKey(key_bytes) => ByteKey::create_key(key_bytes).hash_key(hash_seed),
    }
}

/// How many places the index of a table with this room has: a power of
/// two, always more than the room, so a search always ends.
#[inline(always)]
pub const fn find_index_count(room_count: u32) -> u32 {
    if (room_count as usize) < SMALL_INDEX_COUNTS.len() {
        return SMALL_INDEX_COUNTS[room_count as usize] as u32;
    }
    measure_index_count(room_count)
}

const fn measure_index_count(room_count: u32) -> u32 {
    (room_count + room_count / 2 + 1).next_power_of_two()
}

/// [`find_index_count`] of the first rooms, those whose index has at most
/// 128 places: read in fewer steps than it is worked out, as each table
/// that is made, searched or let go of asks it.
static SMALL_INDEX_COUNTS: [u8; 86] = {
    let mut index_counts = [0; 86];
    let mut room_count = 0;
    while room_count < index_counts.len() {
        index_counts[room_count] = measure_index_count(room_count as u32) as u8;
        room_count += 1;
    }
    index_counts
};
const _: () = assert!(
    measure_index_count(SMALL_INDEX_COUNTS.len() as u32 - 1) == 128
        && SMALL_INDEX_COUNTS.len() as u32 <= MOST_BYTE_ROOM
);

/// How many bytes a block with this room takes.
#[inline(always)]
pub const fn find_block_size(is_table: bool, room_count: u32) -> usize {
    let room_count = room_count as usize;
    if is_table {
        ARRAY_HEADER_SIZE + TABLE_PLACE_SIZE * room_count + find_index_size(room_count as u32)
    } else {
        ARRAY_HEADER_SIZE + ARRAY_ITEM_SIZE * room_count
    }
}

#[inline(always)]
const fn find_index_size(room_count: u32) -> usize {
    if (room_count as usize) < SMALL_INDEX_COUNTS.len() {
        return SMALL_INDEX_COUNTS[room_count as usize] as usize;
    }
    let place_size = if room_count <= MOST_BYTE_ROOM { 1 } else { 4 };
    measure_index_count(room_count) as usize * place_size
}

/// An index with no place.
///
/// # Safety
/// `index_start` is [`find_index_size`] bytes of the caller's.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
unsafe fn clear_index_bytes(index_start: *mut u8, index_size: usize) {
    // Safety: the caller's promise. The smaller ones are cleared with no
    // call.
    unsafe {
        match index_size {
            4 => index_start.cast::<u32>().write_unaligned(0),
            8 => index_start.cast::<u64>().write_unaligned(0),
            16..=128 if cfg!(not(nphp_borrows_lists)) => {
                // Each larger one has twice as many positions. Of a
                // number it does not know, the compiler makes no call.
                let no_places = [hide_word(0); 2];
                for part_index in 0..index_size / 16 {
                    index_start
                        .cast::<[u64; 2]>()
                        .add(part_index)
                        .write_unaligned(no_places);
                }
            }
            _ => index_start.write_bytes(0, index_size),
        }
    }
}

/// The first byte of the index of a table that was made with none, as no
/// place of so small a table has that number: the first search that needs
/// the index makes it ([`ArrayView::find_index`]). A search in a table of
/// a few places looks at their keys and needs none
/// ([`ArrayView::find_unmade_word`]). Until then the hashes of its keys,
/// whole numbers or packed strings, only say which of the two they are:
/// whatever needs more of a hash asks for the index first. A table of one
/// key never is one: its block is kept with its hash for the next one
/// ([`keep_first_block`]).
pub const UNMADE_INDEX: u8 = u8::MAX;
const _: () = assert!(MOST_BYTE_ROOM < UNMADE_INDEX as u32);

/// Fills the index of a table, all zeros, from the hashes of its places.
///
/// # Safety
/// `index_start` is [`find_index_size`] bytes for `room_count`, on 4 bytes
/// when it is more than [`MOST_BYTE_ROOM`]; there are at most `room_count`
/// hashes.
pub unsafe fn fill_table_index(
    key_hashes: impl Iterator<Item = u32>,
    room_count: u32,
    index_start: *mut u8,
) {
    let index_mask = find_index_count(room_count) - 1;
    for (place_index, key_hash) in key_hashes.enumerate() {
        // Safety: the caller's promise: the place is in the index.
        unsafe {
            add_index_place(
                index_start,
                room_count,
                index_mask,
                key_hash,
                place_index as u32,
            )
        };
    }
}

/// How many bits of a place of a wide index (4 bytes a place, a room over
/// [`MOST_BYTE_ROOM`]) say which place of the table it is: one more than
/// the place fits in them. The bits above them are the top bits of the
/// key's hash, the bit that says the key is a string among them, so a
/// search passes a place of another key without reading the table's
/// hashes or keys (improvement 18.3).
#[inline(always)]
const fn find_place_bits(room_count: u32) -> u32 {
    32 - room_count.leading_zeros()
}

/// What a wide index keeps for a place and its key's hash.
#[inline(always)]
const fn join_index_place(room_count: u32, key_hash: u32, place_number: u32) -> u32 {
    let place_bits = find_place_bits(room_count);
    (key_hash >> place_bits << place_bits) | place_number
}

/// # Safety
/// As [`fill_table_index`], and the index has a free place.
#[inline(always)]
unsafe fn add_index_place(
    index_start: *mut u8,
    room_count: u32,
    index_mask: u32,
    key_hash: u32,
    place_index: u32,
) {
    let mut index_position = key_hash & index_mask;
    // Safety: the mask keeps the position in the index.
    unsafe {
        if room_count <= MOST_BYTE_ROOM {
            while *index_start.add(index_position as usize) != 0 {
                index_position = (index_position + 1) & index_mask;
            }
            *index_start.add(index_position as usize) = place_index as u8 + 1;
        } else {
            let index_start = index_start as *mut u32;
            while *index_start.add(index_position as usize) != 0 {
                index_position = (index_position + 1) & index_mask;
            }
            *index_start.add(index_position as usize) =
                join_index_place(room_count, key_hash, place_index + 1);
        }
    }
}

/// The place an index has at a position: 0, or one more than a place.
///
/// # Safety
/// As [`fill_table_index`], and the position is in the index.
#[inline(always)]
unsafe fn read_index_place(index_start: *mut u8, room_count: u32, index_position: u32) -> u32 {
    // Safety: the caller's promise.
    unsafe {
        if room_count <= MOST_BYTE_ROOM {
            u32::from(*index_start.add(index_position as usize))
        } else {
            *(index_start as *const u32).add(index_position as usize)
                & ((1 << find_place_bits(room_count)) - 1)
        }
    }
}

/// Writes the place an index has at a position, for a key with this
/// hash: 0 for no place.
///
/// # Safety
/// As [`read_index_place`].
#[inline(always)]
unsafe fn write_index_place(
    index_start: *mut u8,
    room_count: u32,
    index_position: u32,
    (key_hash, place_number): (u32, u32),
) {
    // Safety: the caller's promise; a place number of a small room is
    // below 256.
    unsafe {
        if room_count <= MOST_BYTE_ROOM {
            *index_start.add(index_position as usize) = place_number as u8;
        } else {
            *(index_start as *mut u32).add(index_position as usize) = if place_number == 0 {
                0
            } else {
                join_index_place(room_count, key_hash, place_number)
            };
        }
    }
}

/// Whether a hash is a string key's.
#[allow(dead_code)]
pub fn is_text_hash(key_hash: u32) -> bool {
    key_hash & TEXT_KEY_FLAG != 0
}

impl<'array> ArrayView<'array> {
    #[inline(always)]
    pub fn count_elements(self) -> usize {
        self.find_header().element_count as usize
    }

    /// How many places there are to look at.
    #[inline(always)]
    pub fn count_places(self) -> usize {
        self.find_header().used_count as usize
    }

    /// Whether the array is a list with an element in each of its places,
    /// whose next key is its next place, and for which PHP has no more
    /// room than such a list takes: what adding its elements one by one
    /// to a new array makes.
    pub fn is_fresh_list(self) -> bool {
        let array_header = self.find_header();
        let used_count = array_header.used_count;
        array_header.block_form == LIST_FORM
            && used_count != 0
            && array_header.element_count == used_count
            && array_header.next_key == i64::from(used_count)
            && find_php_room(array_header)
                == u64::from(used_count)
                    .next_power_of_two()
                    .max(FIRST_PHP_ROOM)
    }

    /// What a list's header keeps of the room PHP has for it
    /// ([`find_php_room`]): a compiled program writes it in the block of
    /// an array written in the script.
    pub fn find_key_marks(self) -> u8 {
        self.find_header().key_marks
    }

    /// Whether each place of the array holds an element: none was taken
    /// out, and no key of a list is past its next place.
    pub fn is_filled_whole(self) -> bool {
        let array_header = self.find_header();
        array_header.element_count == array_header.used_count
    }

    /// Whether the array has no element and is as a new one but for its
    /// next key: a list for which PHP has the room of a new array.
    pub fn is_new_empty(self) -> bool {
        let array_header = self.find_header();
        array_header.element_count == 0
            && array_header.block_form == LIST_FORM
            && array_header.key_marks == 0
    }

    /// A new array with no element that keeps this one's next key: PHP's
    /// copy of an array with no element (`zend_array_dup`). `None` past a
    /// memory limit.
    pub fn renew_empty(self) -> Option<ArrayValue> {
        let new_array = ArrayValue::create_first_room(false)?;
        // Safety: the header of an array of ours.
        unsafe { (*new_array.header_address.as_ptr()).next_key = self.find_header().next_key };
        Some(new_array)
    }

    /// The key `$list[] = ...` takes, as an array's header has it.
    pub fn find_next_key(self) -> i64 {
        self.find_header().next_key
    }

    #[inline(always)]
    pub fn is_list(self) -> bool {
        self.find_header().block_form & TABLE_FORM == 0
    }

    /// Whether its hashes are of [`WRITTEN_SEED`].
    #[inline(always)]
    fn is_written(self) -> bool {
        self.find_header().block_form & WRITTEN_BIT != 0
    }

    /// Whether some of its elements may be references ([`SHARED_FORM`]).
    #[inline(always)]
    pub fn has_references(self) -> bool {
        self.find_header().block_form & SHARED_FORM != 0
    }

    /// Whether it is a list as `[1, 2]` makes one: every place has its
    /// element, `[] = ...` writes after the last, and the array's own
    /// pointer is at the first.
    #[inline(always)]
    pub fn is_plain_list(self) -> bool {
        let array_header = self.find_header();
        array_header.block_form == LIST_FORM
            && array_header.element_count == array_header.used_count
            && array_header.pointer_place == 0
            && array_header.next_key & NEXT_KEY_BITS == i64::from(array_header.used_count)
    }

    /// The whole number at a list's place; `None` for anything else.
    #[inline(always)]
    pub fn read_list_number(self, key_number: i64) -> Option<i64> {
        if !self.is_list() || key_number as u64 >= self.count_places() as u64 {
            return None;
        }
        match self.find_place_value(key_number as usize)?.view_value() {
            ValueView::IntegerNumber(found_number) => Some(found_number),
            _ => None,
        }
    }

    /// How many bytes its block holds.
    pub fn count_block_bytes(self) -> usize {
        find_block_size(!self.is_list(), self.find_header().room_count)
    }

    /// The value at a place; `None` past the last one, and where an
    /// element was taken out.
    #[inline(always)]
    pub fn find_place_value(self, place_index: usize) -> Option<&'array ItemValue> {
        if place_index >= self.count_places() {
            return None;
        }
        // Safety: the place is one of those used, which all hold a value.
        let item_value = unsafe { &*self.find_items().add(place_index) };
        (!item_value.is_unset()).then_some(item_value.see_through())
    }

    /// The element at a place, a reference when it is one; `None` as
    /// [`Self::find_place_value`].
    #[inline(always)]
    pub fn find_place_element(self, place_index: usize) -> Option<&'array ItemValue> {
        if place_index >= self.count_places() {
            return None;
        }
        // Safety: as above.
        let item_value = unsafe { &*self.find_items().add(place_index) };
        (!item_value.is_unset()).then_some(item_value)
    }

    /// The value a call gets of a place of the array of its values: a
    /// reference only where [`ArrayValue::settle_arguments`] left one, in a
    /// list that doesn't say it has any.
    #[allow(dead_code)]
    pub fn find_call_value(self, place_index: usize) -> Option<&'array ItemValue> {
        match self.has_references() {
            true => self.find_place_value(place_index),
            false => self.find_place_element(place_index),
        }
    }

    /// The value and the string key of a place of a table: `None` for a
    /// list's, one past the last, one with no value and one whose key is
    /// a whole number.
    #[inline(always)]
    pub fn find_keyed_value(
        self,
        place_index: usize,
    ) -> Option<(&'array ItemValue, &'array KeyText)> {
        let array_header = self.find_header();
        if self.is_list() || place_index >= array_header.used_count as usize {
            return None;
        }
        // Safety: the place is one of those used of a table, which hold a
        // value, a key and a hash; a key with the flag of a string that
        // is not 0 is a string's block, as in [`Self::find_place_key`].
        unsafe {
            let item_value = &*self.find_items().add(place_index);
            let key_address = self.find_keys().add(place_index);
            if item_value.is_unset()
                || *self.find_hashes().add(place_index) & TEXT_KEY_FLAG == 0
                || *key_address == 0
            {
                return None;
            }
            Some((item_value.see_through(), &*(key_address as *const KeyText)))
        }
    }

    /// What the next turn of a `foreach` is given: the first place with a
    /// value from `place_index` on, that value, and its key, a whole
    /// number or a string. `None` past the last place.
    #[inline(always)]
    pub fn find_walked_place(
        self,
        place_index: usize,
    ) -> Option<(usize, &'array ItemValue, Result<i64, &'array KeyText>)> {
        let array_header = self.find_header();
        let place_count = array_header.used_count as usize;
        let is_list = self.is_list();
        let mut place_index = place_index;
        // Safety: the places below the count of those used hold values,
        // and in a table their keys and hashes; a key with the flag of a
        // string that is not 0 is a string's block, as in
        // [`Self::find_place_key`].
        unsafe {
            let item_address = self.find_items();
            loop {
                if place_index >= place_count {
                    return None;
                }
                let item_value = &*item_address.add(place_index);
                if !item_value.is_unset() {
                    let item_value = item_value.see_through();
                    if is_list {
                        return Some((place_index, item_value, Ok(place_index as i64)));
                    }
                    let key_address = self.find_keys().add(place_index);
                    let key_number = *key_address;
                    let is_number = *self.find_hashes().add(place_index) & TEXT_KEY_FLAG == 0
                        || key_number == 0;
                    let place_key = if is_number {
                        Ok(key_number as i64)
                    } else {
                        Err(&*(key_address as *const KeyText))
                    };
                    return Some((place_index, item_value, place_key));
                }
                place_index += 1;
            }
        }
    }

    /// How many elements are at the places before one: where that place's
    /// own goes when the places of those taken out are closed up.
    fn count_elements_before(self, end_place: usize) -> usize {
        (0..end_place.min(self.count_places()))
            .filter(|&place_index| self.find_place_element(place_index).is_some())
            .count()
    }

    /// The first place with a value from `place_index` on.
    #[inline(always)]
    pub fn find_next_place(self, place_index: usize) -> Option<usize> {
        (place_index..self.count_places())
            .find(|&place_index| self.find_place_value(place_index).is_some())
    }

    /// Where `current`, `next` and the others leave the array's own
    /// pointer, where they are quick: in an array with an element in each
    /// of its places, whose pointer is at one of them and stays at one,
    /// and which nothing else uses when the pointer moves. `None` for any
    /// other.
    #[inline(always)]
    pub fn find_moved_place(self, pointer_use: PointerUse) -> Option<usize> {
        let array_header = self.find_header();
        let used_count = array_header.used_count;
        let old_place = array_header.pointer_place;
        if array_header.element_count != used_count || old_place >= used_count {
            return None;
        }
        let new_place = match pointer_use {
            PointerUse::ReadValue | PointerUse::ReadPosition | PointerUse::ReadKey => old_place,
            PointerUse::MoveNext => old_place + 1,
            PointerUse::MovePrevious => old_place.checked_sub(1)?,
            PointerUse::MoveFirst => 0,
            PointerUse::MoveLast => used_count - 1,
        };
        (new_place < used_count && (new_place == old_place || array_header.use_count == 1))
            .then_some(new_place as usize)
    }

    /// Where the array's own pointer is.
    pub fn find_pointer_place(self) -> usize {
        self.find_header().pointer_place as usize
    }

    /// The place of the element the array's own pointer is at: the next one
    /// there is, when its own was taken out.
    #[inline(always)]
    pub fn find_pointed_place(self) -> Option<usize> {
        self.find_next_place(self.find_header().pointer_place as usize)
    }

    /// The first of its values, one after the other, when it is a list; the
    /// others are at once after it. `None` for one with references.
    #[allow(dead_code)]
    pub fn find_first_item(self) -> Option<*const ItemValue> {
        (self.find_header().block_form == LIST_FORM && self.count_places() == self.count_elements())
            .then(|| self.find_items() as *const ItemValue)
    }

    /// Whether its keys are those `[...$array]` gives its elements: whole
    /// numbers from 0 on, or strings; and its pointer at the first.
    fn is_renumbered(self) -> bool {
        let array_header = self.find_header();
        if array_header.pointer_place != 0 || self.count_places() != self.count_elements() {
            return false;
        }
        if self.is_list() {
            return array_header.next_key == self.count_places() as i64;
        }
        array_header.next_key == NO_NEXT_KEY
            && (0..self.count_places())
                .all(|place_index| self.find_place_text(place_index).is_some())
    }

    /// Whether one of its keys is a string.
    pub fn has_text_keys(self) -> bool {
        !self.is_list()
            && (0..self.count_places()).any(|place_index| {
                self.find_place_value(place_index).is_some()
                    && self.find_place_text(place_index).is_some()
            })
    }
    /// The array at an address, looked at for as long as the caller says.
    ///
    /// # Safety
    /// A live array's block is there, and something uses it for that long.
    pub unsafe fn from_address(block_address: u64) -> ArrayView<'array> {
        ArrayView {
            // Safety: the caller's promise.
            header_address: unsafe { NonNull::new_unchecked(block_address as *mut ArrayHeader) },
            array_life: PhantomData,
        }
    }

    /// The array as one more use of its block.
    #[inline(always)]
    pub fn share_array(self) -> ArrayValue {
        core::mem::ManuallyDrop::new(ArrayValue {
            header_address: self.header_address,
        })
        .deref()
        .clone()
    }

    /// The key at a place that has a value.
    #[inline(always)]
    pub fn find_place_key(self, place_index: usize) -> ArrayKey<'array> {
        if self.is_list() || place_index >= self.count_places() {
            return ArrayKey::WholeNumber(place_index as i64);
        }
        // Safety: the place is used, and its value is there (the caller's
        // to look at first; without one its key is 0, no string).
        unsafe {
            let key_number = *self.find_keys().add(place_index);
            if *self.find_hashes().add(place_index) & TEXT_KEY_FLAG == 0 || key_number == 0 {
                return ArrayKey::WholeNumber(key_number as i64);
            }
            ArrayKey::TextKey((*(self.find_keys().add(place_index) as *const KeyText)).find_bytes())
        }
    }

    /// The string a place's key is; `None` for a whole number.
    pub fn find_place_text(self, place_index: usize) -> Option<&'array KeyText> {
        match self.find_place_key(place_index) {
            // Safety: the place's key is a string's block.
            ArrayKey::TextKey(_) => unsafe {
                Some(&*(self.find_keys().add(place_index) as *const KeyText))
            },
            ArrayKey::WholeNumber(_) => None,
        }
    }

    /// Whether a table is known to have strings as its keys only.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn lacks_number_keys(self) -> bool {
        self.find_header().key_marks & TEXT_KEYS_MARK != 0
    }

    /// The words and the hashes of a table's used places, one after the
    /// other; `None` for a list.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn read_key_rows(self) -> Option<(&'array [u64], &'array [u32])> {
        if self.is_list() {
            return None;
        }
        // Safety: every place in use has both.
        unsafe {
            Some((
                core::slice::from_raw_parts(self.find_keys(), self.count_places()),
                core::slice::from_raw_parts(self.find_hashes(), self.count_places()),
            ))
        }
    }

    /// The place of a key.
    #[inline(always)]
    pub fn find_key_place(self, array_key: ArrayKey<'_>) -> Option<usize> {
        let array_header = self.find_header();
        if self.is_list() {
            let ArrayKey::WholeNumber(key_number) = array_key else {
                return None;
            };
            // Below 0 is past every place.
            let place_index = usize::try_from(key_number as u64).ok()?;
            return self.find_place_value(place_index).map(|_| place_index);
        }
        // Nothing is found in an array that has nothing: no key is hashed
        // for it (`isset` and `??` on an array just made, or emptied).
        if array_header.element_count == 0 {
            return None;
        }
        self.find_table_place(array_key)
    }

    #[inline(always)]
    pub fn find_item(self, array_key: ArrayKey<'_>) -> Option<&'array ItemValue> {
        self.find_key_place(array_key)
            .map(|place_index| self.read_found_place(place_index))
    }

    /// [`Self::find_item`] for a string that is no whole number, with the
    /// search for a key found before in the caller's own code.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_text_quickly(self, key_bytes: &[u8]) -> Option<&'array ItemValue> {
        let array_header = self.find_header();
        if self.is_list() || array_header.element_count == 0 {
            return None;
        }
        self.find_quick_text(ByteKey::create_key(key_bytes))
            .map(|place_index| self.read_found_place(place_index))
    }

    /// [`Self::find_text_quickly`] for a packed string, by its word.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_word_quickly(self, key_word: u64) -> Option<&'array ItemValue> {
        self.find_quick_word(key_word)
            .map(|place_index| self.read_found_place(place_index))
    }

    /// The place of a packed string, by its word.
    #[inline(always)]
    pub fn find_quick_word(self, key_word: u64) -> Option<usize> {
        let array_header = self.find_header();
        if self.is_list() || array_header.element_count == 0 {
            return None;
        }
        if array_header.used_count <= MOST_SCANNED_PLACES {
            return self.scan_text_place(key_word);
        }
        if self.uses_text_hints() {
            let hinted_place = self.find_word_hint(key_word).load(Ordering::Relaxed) as usize;
            // Safety: a place below the count of those used has its key, its
            // hash and its value; the flag says the key is a string.
            if hinted_place < array_header.used_count as usize
                && unsafe {
                    *self.find_keys().add(hinted_place) == key_word
                        && *self.find_hashes().add(hinted_place) & TEXT_KEY_FLAG != 0
                        && !(*self.find_items().add(hinted_place)).is_unset()
                }
            {
                return Some(hinted_place);
            }
        }
        self.find_word_slowly(key_word)
    }

    /// [`Self::find_quick_word`] by the hash, and keeps the place.
    #[inline(never)]
    fn find_word_slowly(self, key_word: u64) -> Option<usize> {
        let place_index = self.find_word_place::<true>(key_word).ok()?;
        if self.uses_text_hints() {
            self.find_word_hint(key_word)
                .store(place_index as u16, Ordering::Relaxed);
        }
        Some(place_index)
    }

    /// [`Self::find_text_quickly`] for a string of interpreter mode.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn find_held_text(self, held_key: HeldKey<'_>) -> Option<&'array ItemValue> {
        let array_header = self.find_header();
        if self.is_list() || array_header.element_count == 0 {
            return None;
        }
        self.find_quick_text(held_key)
            .map(|place_index| self.read_found_place(place_index))
    }

    /// The value of a string of 16 bytes at most that is a key of this
    /// table, at the place kept for a string like it
    /// ([`Self::find_text_hint`]): a few loads and compares, with no
    /// call. `None` says nothing of the table.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_hinted_text(self, searched_key: ByteKey<'_>) -> Option<&'array ItemValue> {
        let key_bytes = searched_key.key_bytes;
        let array_header = self.find_header();
        if array_header.block_form == LIST_FORM
            || self.has_references()
            || array_header.key_marks & NUMBER_KEYS_MARK != 0
            || key_bytes.len() > 16
        {
            return None;
        }
        if array_header.used_count > MOST_TEXT_HINTED_PLACES {
            return None;
        }
        let hinted_place = self.find_text_hint(searched_key).load(Ordering::Relaxed) as usize;
        if hinted_place >= array_header.used_count as usize {
            return None;
        }
        // Safety: a place below the count of those used has its key, its
        // hash and its value; the flag says the key is a string.
        unsafe {
            let item_value = &*self.find_items().add(hinted_place);
            // An element taken out has no key any more.
            if *self.find_hashes().add(hinted_place) & TEXT_KEY_FLAG == 0 || item_value.is_unset() {
                return None;
            }
            let held_text = &*(self.find_keys().add(hinted_place) as *const KeyText);
            let is_same_text = if searched_key.packed_word != 0 {
                held_text.read_word() == searched_key.packed_word
            } else {
                let held_bytes = held_text.find_bytes();
                held_bytes.len() == key_bytes.len() && is_short_same(held_bytes, key_bytes)
            };
            is_same_text.then_some(item_value)
        }
    }

    /// The value of a whole number's key, when the array has it.
    #[inline(always)]
    pub fn find_number_item(self, key_number: i64) -> Option<&'array ItemValue> {
        // Safety: the address of a value of this array, for as long as
        // the view is one.
        self.find_number_quickly(key_number)
            .map(|item_address| unsafe { &*item_address.as_ptr() })
    }

    /// The value of a whole number's key where it is found with no search
    /// and no call ([`Self::find_number_nearby`]); `None` says nothing of
    /// a table.
    #[inline(always)]
    pub fn find_nearby_number(self, key_number: i64) -> Option<&'array ItemValue> {
        // Safety: the address of a value of this array, for as long as
        // the view is one.
        self.find_number_nearby(key_number)
            .map(|item_address| unsafe { &*item_address.as_ptr() })
    }

    /// The values of a list in their places, those taken out among them:
    /// `None` for a table.
    #[inline(always)]
    pub fn read_list_items(self) -> Option<&'array [ItemValue]> {
        // Safety: the places below the count of those used hold values,
        // for as long as the view is one.
        unsafe {
            let array_header = self.header_address.as_ptr();
            ((*array_header).block_form == LIST_FORM).then(|| {
                core::slice::from_raw_parts(self.find_items(), (*array_header).used_count as usize)
            })
        }
    }

    /// The values of every place there is to look at, in their places,
    /// those taken out among them, of a list or a table.
    #[inline(always)]
    pub fn read_place_items(self) -> &'array [ItemValue] {
        // Safety: the places below the count of those used hold values,
        // for as long as the view is one.
        unsafe { core::slice::from_raw_parts(self.find_items(), self.count_places()) }
    }

    /// [`Self::find_nearby_number`] for the string of a key.
    #[inline(always)]
    pub fn find_nearby_text(self, key_hash: u32, known_key: u64) -> Option<&'array ItemValue> {
        // Safety: as [`Self::find_nearby_number`].
        self.find_text_nearby(key_hash, known_key)
            .map(|item_address| unsafe { &*item_address.as_ptr() })
    }

    /// [`Self::find_number_address`] with a list's place found where it
    /// is asked for, with no call.
    #[inline(always)]
    fn find_number_quickly(self, key_number: i64) -> Option<NonNull<ItemValue>> {
        // Safety: a place below the count of those used has its value.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).block_form == LIST_FORM {
                if (key_number as u64) < u64::from((*array_header).used_count) {
                    let item_address = self.find_items().add(key_number as usize);
                    if !(*item_address).is_unset() {
                        return Some(NonNull::new_unchecked(item_address));
                    }
                }
                return None;
            }
        }
        self.find_number_address(key_number)
    }

    /// The value of a string key whose hash (of this process) is known,
    /// when the array has it. `known_key`: the very string of the key as
    /// the array may keep it ([`KeyText::find_word`]); `known_text` and `find_bytes` give the
    /// key's bytes, read only where the array keeps another string.
    #[inline(always)]
    pub fn find_text_item<'key, KnownText>(
        self,
        key_hash: u32,
        known_key: Option<u64>,
        known_text: (&'key KnownText, fn(&'key KnownText) -> &'key [u8]),
    ) -> Option<&'array ItemValue> {
        // Safety: as [`Self::find_number_item`].
        self.find_text_address(key_hash, known_key, known_text)
            .map(|item_address| unsafe { &*item_address.as_ptr() })
    }

    /// [`Self::find_number_item`], as an address: a list's place, or a
    /// table's where this key was last found ([`Self::find_place_hint`]),
    /// in about twenty instructions, else by its hash.
    #[inline(always)]
    fn find_number_address(self, key_number: i64) -> Option<NonNull<ItemValue>> {
        if let Some(item_address) = self.find_number_nearby(key_number) {
            return Some(item_address);
        }
        // Safety: a view is of a block with its header.
        if unsafe { (*self.header_address.as_ptr()).block_form } == LIST_FORM {
            return None;
        }
        self.find_number_slowly(key_number)
    }

    /// The address of a whole number's value where it is found with no
    /// search and no call: a list's place, or a table's where this key
    /// was last found. `None` says nothing of a table: the key may be at
    /// another place.
    #[inline(always)]
    fn find_number_nearby(self, key_number: i64) -> Option<NonNull<ItemValue>> {
        // Safety: a place below the count of those used has its value,
        // and in a table its key and its hash, at these distances from
        // the header.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let item_start = self.find_items();
            let used_count = (*array_header).used_count as usize;
            if (*array_header).block_form == LIST_FORM {
                if (key_number as u64) < used_count as u64 {
                    let item_address = item_start.add(key_number as usize);
                    if !(*item_address).is_unset() {
                        return Some(NonNull::new_unchecked(item_address));
                    }
                }
                return None;
            }
            if self.has_references() || used_count > MOST_HINTED_PLACES as usize {
                return None;
            }
            let hinted_place = self.find_place_hint(key_number).load(Ordering::Relaxed) as usize;
            if hinted_place < used_count {
                let room_count = (*array_header).room_count as usize;
                let key_start = item_start.add(room_count) as *const u64;
                let hash_start = key_start.add(room_count) as *const u32;
                let item_address = item_start.add(hinted_place);
                if *key_start.add(hinted_place) == key_number as u64
                    && *hash_start.add(hinted_place) & TEXT_KEY_FLAG == 0
                    && !(*item_address).is_unset()
                {
                    return Some(NonNull::new_unchecked(item_address));
                }
            }
        }
        None
    }

    /// [`Self::find_number_nearby`] for the string of a key, which the
    /// array may keep.
    #[inline(always)]
    fn find_text_nearby(self, key_hash: u32, known_key: u64) -> Option<NonNull<ItemValue>> {
        // Safety: as [`Self::find_number_nearby`]; a key is 8 bytes, the
        // same for one string, kept by the array or by the caller.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).block_form == LIST_FORM {
                return None;
            }
            if self.has_references() || (*array_header).used_count > MOST_HINTED_PLACES {
                return None;
            }
            let hinted_place = self
                .find_place_hint(i64::from(key_hash))
                .load(Ordering::Relaxed) as usize;
            if hinted_place < (*array_header).used_count as usize {
                let item_start = self.find_items();
                let room_count = (*array_header).room_count as usize;
                let key_start = item_start.add(room_count) as *const u64;
                let hash_start = key_start.add(room_count) as *const u32;
                let item_address = item_start.add(hinted_place);
                if *key_start.add(hinted_place) == known_key
                    && *hash_start.add(hinted_place) & TEXT_KEY_FLAG != 0
                    && !(*item_address).is_unset()
                {
                    return Some(NonNull::new_unchecked(item_address));
                }
            }
        }
        None
    }

    /// [`Self::find_number_address`] for a table whose key is not where
    /// it was last found: by its hash.
    #[inline(never)]
    fn find_number_slowly(self, key_number: i64) -> Option<NonNull<ItemValue>> {
        if self.find_header().element_count == 0 {
            return None;
        }
        if self.has_references() {
            return self.find_shared_item(ArrayKey::WholeNumber(key_number));
        }
        let place_index = self.find_hashed_number(key_number)?;
        // Safety: a lookup's place is below the count of those used.
        Some(unsafe { NonNull::new_unchecked(self.find_items().add(place_index)) })
    }

    /// The address of the value of a key's element, or of its reference's,
    /// in an array with [`SHARED_FORM`].
    #[cold]
    #[inline(never)]
    fn find_shared_item(self, array_key: ArrayKey<'_>) -> Option<NonNull<ItemValue>> {
        let place_index = self.find_key_place(array_key)?;
        // Safety: a lookup's place is below the count of those used.
        unsafe {
            let item_address = self.find_items().add(place_index);
            Some(NonNull::from((*item_address).see_through_mut()))
        }
    }

    /// [`Self::find_text_item`], as an address: on its own, as
    /// [`Self::find_number_address`].
    #[inline(always)]
    fn find_text_address<'key, KnownText>(
        self,
        key_hash: u32,
        known_key: Option<u64>,
        (known_text, find_bytes): (&'key KnownText, fn(&'key KnownText) -> &'key [u8]),
    ) -> Option<NonNull<ItemValue>> {
        // A list has no string as a key, and neither has a table whose
        // keys are known to be whole numbers: nothing is hashed for them.
        if self.lacks_text_keys() {
            return None;
        }
        if let Some(known_key) = known_key
            && let Some(item_address) = self.find_text_nearby(key_hash, known_key)
        {
            return Some(item_address);
        }
        self.find_text_slowly(key_hash, find_bytes(known_text))
    }

    /// [`Self::find_text_address`] for a table that keeps another string
    /// of the key, or has it elsewhere than where it was last found.
    ///
    /// Straight to the table's index, with no look at the place the key
    /// was last found at: a key that is not there (`isset`, `??`) ends
    /// at the first empty place of the index, having called nothing.
    #[inline(never)]
    fn find_text_slowly(self, key_hash: u32, key_bytes: &[u8]) -> Option<NonNull<ItemValue>> {
        let searched_key = ByteKey::create_key(key_bytes);
        let array_header = self.find_header();
        if array_header.element_count == 0 {
            return None;
        }
        if self.has_references() {
            return self.find_shared_item(ArrayKey::TextKey(key_bytes));
        }
        let found_place = if array_header.block_form == WRITTEN_FORM {
            self.find_written_text(key_bytes)
        } else {
            if !self.uses_place_hints() {
                let recent_place = self.read_recent_place(u64::from(key_hash));
                if self.has_text_key(recent_place, searched_key) {
                    // Safety: a place with a key is below those used.
                    return Some(unsafe {
                        NonNull::new_unchecked(self.find_items().add(recent_place))
                    });
                }
            }
            self.find_hash_place(key_hash, |key_place| {
                // Safety: the place of a string key, by its hash.
                searched_key.is_held_key(unsafe { &*(key_place as *const KeyText) })
            })
        };
        let place_index = found_place?;
        self.write_place_hint(i64::from(key_hash), place_index);
        // Safety: a lookup's place is below the count of those used.
        Some(unsafe { NonNull::new_unchecked(self.find_items().add(place_index)) })
    }

    /// A string key's place in a table written in the script, whose
    /// hashes start from another seed.
    #[cold]
    #[inline(never)]
    fn find_written_text(self, key_bytes: &[u8]) -> Option<usize> {
        self.find_table_place(ArrayKey::TextKey(key_bytes))
    }

    /// The value at a place one of this view's lookups just gave: each
    /// gives only a place that is used and has a value, so it is not
    /// looked at again.
    #[inline(always)]
    fn read_found_place(self, place_index: usize) -> &'array ItemValue {
        debug_assert!(self.find_place_value(place_index).is_some());
        // Safety: a lookup's place is below the count of those used.
        unsafe { (*self.find_items().add(place_index)).see_through() }
    }

    /// The place of a string key whose hash (of this process) is known,
    /// at once when the array keeps the very string of the key
    /// (`is_same_text` knows it).
    #[inline(always)]
    pub fn find_known_place<'key>(
        self,
        key_hash: u32,
        is_same_text: impl Fn(&KeyText) -> bool,
        find_bytes: impl Fn() -> &'key [u8],
    ) -> Option<usize> {
        if self.is_list() {
            return None;
        }
        // Where this key was found last in this table, as a whole
        // number's place is kept ([`Self::find_place_hint`]): used only
        // when that place has a string key, a value, and this very key.
        // A larger table than those places are for is searched at once:
        // the key's hash is known, and what the search of a key used
        // again reads is what it read before.
        let hinted_place = if self.uses_place_hints() {
            self.find_place_hint(i64::from(key_hash))
                .load(Ordering::Relaxed) as usize
        } else {
            usize::MAX
        };
        if hinted_place < self.find_header().used_count as usize {
            // Safety: a place below the count of those used has its key,
            // its hash and its value; a string's key, with a value, is a
            // live string.
            unsafe {
                if (self.find_header().key_marks & TEXT_KEYS_MARK != 0
                    || *self.find_hashes().add(hinted_place) & TEXT_KEY_FLAG != 0)
                    && !(*self.find_items().add(hinted_place)).is_unset()
                {
                    let held_text = &*(self.find_keys().add(hinted_place) as *const KeyText);
                    if is_same_text(held_text) || is_same_key(held_text, find_bytes()) {
                        return Some(hinted_place);
                    }
                }
            }
        }
        let found_place = if self.is_written() {
            self.find_table_place(ArrayKey::TextKey(find_bytes()))
        } else {
            self.find_hash_place(key_hash, |key_place| {
                // Safety: the place of a string key, by its hash.
                let held_text = unsafe { &*(key_place as *const KeyText) };
                is_same_text(held_text) || is_same_key(held_text, find_bytes())
            })
        };
        if let Some(place_index) = found_place
            && self.uses_place_hints()
        {
            self.find_place_hint(i64::from(key_hash))
                .store(place_index as u16, Ordering::Relaxed);
        }
        found_place
    }

    /// Whether the places this table's keys were last found at are
    /// looked for among those of all tables: not for a table that uses
    /// more places than [`MOST_HINTED_PLACES`], which has
    /// [`Self::read_recent_place`].
    #[inline(always)]
    fn uses_place_hints(self) -> bool {
        self.find_header().used_count <= MOST_HINTED_PLACES
    }

    /// [`Self::uses_place_hints`] for a string looked for by its bytes
    /// ([`Self::find_text_hint`]): up to [`MOST_TEXT_HINTED_PLACES`].
    #[inline(always)]
    fn uses_text_hints(self) -> bool {
        self.find_header().used_count <= MOST_TEXT_HINTED_PLACES
    }

    /// Keeps the place a whole-number key (or a string's hash) of this
    /// table was found at: among those of all tables, or of the large
    /// ones.
    #[inline(always)]
    fn write_place_hint(self, key_number: i64, place_index: usize) {
        if self.uses_place_hints() {
            self.find_place_hint(key_number)
                .store(place_index as u16, Ordering::Relaxed);
        } else {
            self.write_recent_place(key_number as u64, place_index);
        }
    }

    #[inline(always)]
    fn find_table_place(self, array_key: ArrayKey<'_>) -> Option<usize> {
        match array_key {
            ArrayKey::WholeNumber(key_number) => {
                // Where a key like this one was found last: the same
                // place, when the script reads or writes an element
                // again (`$counts[$key] ??= 0; $counts[$key] += 1;`).
                if self.uses_place_hints() {
                    let hinted_place = self.find_place_hint(key_number).load(Ordering::Relaxed);
                    if self.has_number_key(hinted_place as usize, key_number) {
                        return Some(hinted_place as usize);
                    }
                }
                self.find_number_place(key_number)
            }
            ArrayKey::TextKey(key_bytes) => self.find_text_place(key_bytes),
        }
    }

    /// Where the place a whole-number key of this table was last found
    /// at is kept, by the key and the table's address. A place is used
    /// only where the table has that very key ([`Self::has_number_key`]),
    /// so that of another table, or of a table that changed, is looked
    /// for again by its hash.
    #[inline(always)]
    fn find_place_hint(self, key_number: i64) -> &'static AtomicU16 {
        let number_hints = find_number_hints();
        // With no multiplication: the place is read on the way to the
        // element, which waits for it. The key is spread so that the
        // small keys of tables made one after the other take no place
        // of each other's.
        let block_number = self.header_address.as_ptr() as usize >> 4;
        let key_bits = key_number as usize;
        &number_hints[(block_number ^ key_bits ^ (key_bits << 5)) & (number_hints.len() - 1)]
    }

    /// Whether a place of this table has this whole number as its key,
    /// and a value.
    #[inline(always)]
    fn has_number_key(self, place_index: usize, key_number: i64) -> bool {
        // Safety: a place below the count of those used has its key, its
        // hash and its value.
        // In a table of whole-number keys only, the row of hashes is not
        // read to know that a key is none of a string's.
        let array_header = self.find_header();
        place_index < array_header.used_count as usize
            && unsafe {
                *self.find_keys().add(place_index) == key_number as u64
                    && (array_header.key_marks & NUMBER_KEYS_MARK != 0
                        || *self.find_hashes().add(place_index) & TEXT_KEY_FLAG == 0)
                    && !(*self.find_items().add(place_index)).is_unset()
            }
    }

    /// The place of a whole number in a table: apart from that of a string,
    /// which needs more registers than there are.
    #[inline(never)]
    fn find_number_place(self, key_number: i64) -> Option<usize> {
        self.find_hashed_number(key_number)
    }

    /// The place of a whole number in a table that uses at most
    /// [`MOST_SCANNED_PLACES`] places, read one after the other: no hash
    /// is worked out and the index is not read. `None` for a table that
    /// uses more, of which nothing is known; `Some(None)` when the
    /// table has no such key.
    #[inline(always)]
    fn scan_number_place(self, key_number: i64) -> Option<Option<usize>> {
        let used_count = self.find_header().used_count;
        if used_count > MOST_SCANNED_PLACES {
            return None;
        }
        Some(
            (0..used_count as usize)
                .find(|&place_index| self.has_number_key(place_index, key_number)),
        )
    }

    /// [`Self::find_number_place`], in its caller's code.
    #[inline(always)]
    fn find_hashed_number(self, key_number: i64) -> Option<usize> {
        let found_place = match self.scan_number_place(key_number) {
            Some(scanned_place) => scanned_place,
            None => {
                // No whole number is a key of a table of string keys
                // only: nothing is hashed for it.
                if self.find_header().key_marks & TEXT_KEYS_MARK != 0 {
                    return None;
                }
                if !self.uses_place_hints() {
                    return self.find_large_number(key_number);
                }
                self.find_unmade_word(key_number as u64, false).or_else(|| {
                    let key_hash =
                        hash_array_key(self.find_seed(), ArrayKey::WholeNumber(key_number));
                    self.walk_made_index(key_hash, |key_place| {
                        // Safety: the place of a key.
                        unsafe { *key_place == key_number as u64 }
                    })
                    .1
                })
            }
        };
        if let Some(place_index) = found_place {
            self.find_place_hint(key_number)
                .store(place_index as u16, Ordering::Relaxed);
        }
        found_place
    }

    /// [`Self::find_hashed_number`] for a table of more places than
    /// [`MOST_HINTED_PLACES`]: where its keys were last found, then by
    /// the key's hash. A function of its own: only large tables come
    /// here, and in the code of each search this made the interpreter's
    /// loop longer, and every small array slower.
    #[inline(never)]
    fn find_large_number(self, key_number: i64) -> Option<usize> {
        let recent_place = self.read_recent_place(key_number as u64);
        if self.has_number_key(recent_place, key_number) {
            return Some(recent_place);
        }
        let key_hash = hash_array_key(self.find_seed(), ArrayKey::WholeNumber(key_number));
        let found_place = self.find_hash_place(key_hash, |key_place| {
            // Safety: the place of a key.
            unsafe { *key_place == key_number as u64 }
        });
        if let Some(place_index) = found_place {
            self.write_recent_place(key_number as u64, place_index);
        }
        found_place
    }

    /// The place of a string key of a table. A compiled program's
    /// runtime calls it, but where [`Self::find_text_quickly`] is used:
    /// the search in every caller's own code made each program 7 KB
    /// larger.
    #[cfg_attr(all(nphp_runtime, not(nphp_takes_spares)), inline(never))]
    #[cfg_attr(any(not(nphp_runtime), nphp_takes_spares), inline(always))]
    fn find_text_place(self, key_bytes: &[u8]) -> Option<usize> {
        #[cfg(all(nphp_runtime, not(nphp_takes_spares)))]
        {
            // A key of a small table, with nothing saved for the rest.
            if self.find_header().key_marks & NUMBER_KEYS_MARK != 0 {
                return None;
            }
            if self.find_header().used_count <= MOST_SCANNED_PLACES {
                let key_word = ByteKey::create_key(key_bytes).read_packed();
                if key_word != 0 {
                    return self.scan_text_place(key_word);
                }
            }
            self.find_other_text(key_bytes)
        }
        #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
        self.find_quick_text(ByteKey::create_key(key_bytes))
    }

    /// [`Self::find_text_place`] for the other tables and keys.
    #[cfg(all(nphp_runtime, not(nphp_takes_spares)))]
    #[inline(never)]
    fn find_other_text(self, key_bytes: &[u8]) -> Option<usize> {
        self.find_quick_text(ByteKey::create_key(key_bytes))
    }

    /// [`Self::find_text_place`] in the caller's own code: nothing is
    /// looked for in a table of whole-number keys, and a key found at
    /// the place it was last found at is not hashed.
    #[inline(always)]
    fn find_quick_text(self, key_bytes: impl SearchedKey) -> Option<usize> {
        if self.find_header().key_marks & NUMBER_KEYS_MARK != 0 {
            return None;
        }
        // In a few places its word is found at once, or known not to be.
        let key_word = key_bytes.read_packed();
        if key_word != 0 && self.find_header().used_count <= MOST_SCANNED_PLACES {
            return self.scan_text_place(key_word);
        }
        // Where a key like this one was found last, as for a whole
        // number: the key is not hashed and the index not walked when the
        // script uses an element again (`$labels[$key] = $text;` then
        // `$labels[$key]`).
        if self.uses_text_hints() {
            let hinted_place = self.find_text_hint(key_bytes).load(Ordering::Relaxed) as usize;
            if self.has_text_key(hinted_place, key_bytes) {
                return Some(hinted_place);
            }
        }
        self.search_hashed_text(key_bytes).ok()
    }

    /// The place of a packed string key in a table that uses at most
    /// [`MOST_SCANNED_PLACES`] places, as [`Self::scan_number_place`]
    /// finds a whole number's: a key the table does not have costs no
    /// hash and no walk of the index.
    #[inline(never)]
    fn scan_text_place(self, key_word: u64) -> Option<usize> {
        // Safety: a place below the count of those used has its key and
        // its hash, which says of what kind the key is; the key of a
        // string taken out is 0, which no packed one is.
        (0..self.count_places()).find(|&place_index| unsafe {
            *self.find_keys().add(place_index) == key_word
                && *self.find_hashes().add(place_index) & TEXT_KEY_FLAG != 0
        })
    }

    /// The place of a string key of a table, or what a search that finds
    /// nothing knows of the key: at the place it was last found at, with
    /// no hash, or by its hash.
    #[inline(always)]
    fn search_text_place(self, key_bytes: impl SearchedKey) -> Result<usize, MissedKey> {
        if self.uses_text_hints() {
            let hinted_place = self.find_text_hint(key_bytes).load(Ordering::Relaxed) as usize;
            if self.has_text_key(hinted_place, key_bytes) {
                return Ok(hinted_place);
            }
        }
        self.search_hashed_text(key_bytes)
    }

    /// [`Self::search_text_place`] when the key is not where the keys of
    /// all tables were last found: where those of the large ones were,
    /// for a large table, then by its hash.
    #[inline(never)]
    fn search_hashed_text(self, key_bytes: impl SearchedKey) -> Result<usize, MissedKey> {
        if let Some(missed_key) = self.read_last_miss(key_bytes) {
            return Err(missed_key);
        }
        if !self.uses_text_hints() {
            let recent_place = self.read_recent_place(key_bytes.read_word());
            if self.has_text_key(recent_place, key_bytes) {
                return Ok(recent_place);
            }
        }
        let key_hash = key_bytes.hash_key(self.find_seed());
        // In a table with no index every key is a packed one.
        let found_unmade = self.find_unmade_word(key_bytes.read_packed(), true);
        let (index_position, found_place) = if found_unmade.is_some() {
            (0, found_unmade)
        } else {
            self.walk_made_index(key_hash, |key_place| {
                // Safety: the place of a string key, by its hash.
                key_bytes.is_held_key(unsafe { &*(key_place as *const KeyText) })
            })
        };
        match found_place {
            Some(place_index) => {
                self.write_text_hint(key_bytes, place_index);
                Ok(place_index)
            }
            None => {
                let missed_key = MissedKey {
                    key_hash,
                    index_position,
                };
                self.keep_last_miss(key_bytes, missed_key);
                Err(missed_key)
            }
        }
    }

    /// What is known of a key of this table that was the last one a table
    /// was found not to have.
    #[inline(always)]
    fn read_last_miss(self, key_bytes: impl SearchedKey) -> Option<MissedKey> {
        let [table_word, first_number, last_number, found_numbers] = read_miss_numbers();
        // Most often another table's, or none: known by its address.
        let table_address = self.header_address.as_ptr() as u64;
        if table_word & ((1 << MISS_LENGTH_SHIFT) - 1) != table_address {
            return None;
        }
        let (key_numbers, key_length) = key_bytes.read_exact()?;
        (table_word >> MISS_LENGTH_SHIFT == key_length as u64
            && key_numbers == [first_number, last_number])
        .then_some(MissedKey {
            key_hash: found_numbers as u32,
            index_position: (found_numbers >> 32) as u32,
        })
    }

    /// Keeps that this table does not have a key ([`LastMiss`]).
    #[inline(always)]
    fn keep_last_miss(self, key_bytes: impl SearchedKey, missed_key: MissedKey) {
        if let Some(([first_number, last_number], key_length)) = key_bytes.read_exact() {
            write_miss_numbers([
                self.header_address.as_ptr() as u64 | (key_length as u64) << MISS_LENGTH_SHIFT,
                first_number,
                last_number,
                u64::from(missed_key.key_hash) | u64::from(missed_key.index_position) << 32,
            ]);
        }
    }

    /// Whether the table is known to have whole numbers as its keys
    /// only: no string is the key of an element of it.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn has_number_keys(self) -> bool {
        self.find_header().key_marks & NUMBER_KEYS_MARK != 0
    }

    /// Whether no string is the key of an element: a list, a table known
    /// to have whole numbers as its keys only, or an array with nothing.
    /// `false` says nothing of a table.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn lacks_text_keys(self) -> bool {
        let array_header = self.find_header();
        self.is_list()
            || array_header.key_marks & NUMBER_KEYS_MARK != 0
            || array_header.element_count == 0
    }

    /// [`Self::find_place_hint`] for a string: by a few of its bytes,
    /// its length and the table's address. A place is used only where
    /// the table has a key with the same bytes ([`Self::has_text_key`]).
    #[inline(always)]
    fn find_text_hint(self, key_bytes: impl SearchedKey) -> &'static AtomicU16 {
        self.find_word_hint(key_bytes.read_word())
    }

    /// [`Self::find_text_hint`] of a word: a packed string's is its own.
    #[inline(always)]
    fn find_word_hint(self, key_word: u64) -> &'static AtomicU16 {
        let number_hints = find_number_hints();
        let block_number = self.header_address.as_ptr() as u64 >> 4;
        let hint_bits = number_hints.len().trailing_zeros();
        let mixed_word = (key_word ^ block_number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        &number_hints[(mixed_word >> (64 - hint_bits)) as usize]
    }

    /// Keeps the place a string key of this table was found at, by its
    /// bytes: among those of all tables, or of the large ones.
    #[inline(always)]
    fn write_text_hint(self, key_bytes: impl SearchedKey, place_index: usize) {
        if self.uses_text_hints() {
            self.find_text_hint(key_bytes)
                .store(place_index as u16, Ordering::Relaxed);
        } else {
            self.write_recent_place(key_bytes.read_word(), place_index);
        }
    }

    /// Where the place a key of this table, a large one, was last found
    /// at is kept, and the number that says the place is of this table
    /// and this key: both worked out of the table's address and
    /// `key_word` (a whole number, a string's hash or
    /// [`SearchedKey::read_word`]). There are few such places, for the keys a
    /// script has just used (`$counts[$key] ??= 0; $counts[$key] += 1;`).
    #[inline(always)]
    fn find_recent_place(self, key_word: u64) -> (&'static AtomicU64, u32) {
        let recent_places = find_recent_places();
        let mixed_word =
            (self.header_address.as_ptr() as u64 ^ key_word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let place_bits = recent_places.len().trailing_zeros();
        (
            &recent_places[(mixed_word >> (64 - place_bits)) as usize],
            (mixed_word ^ mixed_word >> 32) as u32,
        )
    }

    /// The place a key of this large table was last found at, when one
    /// is kept for it: a place past every table's when none is. Nothing
    /// of the table is read. The place is used only where the table has
    /// that very key, as one of [`Self::find_place_hint`] is. In its
    /// caller's code, as [`Self::write_recent_place`] is: every caller
    /// is a function of its own that a small table's search does not
    /// come to, so nothing of this is in the interpreter's loop.
    #[inline(always)]
    fn read_recent_place(self, key_word: u64) -> usize {
        let (recent_place, place_tag) = self.find_recent_place(key_word);
        let recent_word = recent_place.load(Ordering::Relaxed);
        if (recent_word >> 32) as u32 == place_tag {
            recent_word as u32 as usize
        } else {
            usize::MAX
        }
    }

    /// Keeps the place a key of this large table was found at.
    #[inline(always)]
    fn write_recent_place(self, key_word: u64, place_index: usize) {
        let (recent_place, place_tag) = self.find_recent_place(key_word);
        recent_place.store(
            u64::from(place_tag) << 32 | place_index as u64,
            Ordering::Relaxed,
        );
    }

    /// Whether a place of this table has a string of these bytes as its
    /// key, and a value.
    #[inline(always)]
    fn has_text_key(self, place_index: usize, key_bytes: impl SearchedKey) -> bool {
        // Safety: a place below the count of those used has its key, its
        // hash and its value; the flag says the key is a string.
        // In a table of string keys only, the row of hashes is not read
        // to know that a key is a string's.
        let array_header = self.find_header();
        place_index < array_header.used_count as usize
            && unsafe {
                (array_header.key_marks & TEXT_KEYS_MARK != 0
                    || *self.find_hashes().add(place_index) & TEXT_KEY_FLAG != 0)
                    && !(*self.find_items().add(place_index)).is_unset()
                    && key_bytes
                        .is_held_key(&*(self.find_keys().add(place_index) as *const KeyText))
            }
    }

    /// What the hashes of the table's keys start from.
    #[inline(always)]
    fn find_seed(self) -> (u64, u64) {
        if self.is_written() {
            WRITTEN_SEED
        } else {
            find_hash_seed()
        }
    }

    /// The place whose key has this hash and `is_same_key` knows.
    #[inline(always)]
    fn find_hash_place(
        self,
        key_hash: u32,
        is_same_key: impl Fn(*const u64) -> bool,
    ) -> Option<usize> {
        self.walk_index(key_hash, is_same_key).1
    }

    /// The place of a whole number, or of the packed string of this word
    /// when `is_text`, in a table of a few places that has no index yet
    /// ([`UNMADE_INDEX`]), each of which has an element: to look at all of
    /// its keys takes fewer steps than to make the index does. When it gives
    /// `None` the table has its index.
    #[inline(always)]
    fn find_unmade_word(self, key_word: u64, is_text: bool) -> Option<usize> {
        // Safety: a table's index has a byte at least.
        if unsafe { *self.find_index_start() } != UNMADE_INDEX {
            return None;
        }
        self.search_unmade_table(key_word, is_text)
    }

    /// [`Self::find_unmade_word`] of a table whose index starts as one that
    /// is not made, which a large table's may too.
    #[inline(never)]
    fn search_unmade_table(self, key_word: u64, is_text: bool) -> Option<usize> {
        let array_header = self.find_header();
        let place_count = array_header.used_count as usize;
        if cfg!(not(nphp_borrows_lists))
            && array_header.room_count <= MOST_BYTE_ROOM
            && (1..=MOST_COMPARED_KEYS).contains(&place_count)
            && is_path_fused()
        {
            // Safety: each place in use has its key and its hash, which says
            // of what kind they are. The processor has AVX2.
            let found_place = unsafe {
                if is_text_hash(*self.find_hashes()) == is_text {
                    find_key_word(self.find_keys(), place_count, key_word)
                } else {
                    None
                }
            };
            if found_place.is_some() {
                return found_place;
            }
        }
        self.make_index();
        None
    }

    /// Walks the index from where a hash starts: the position it stops
    /// at, and the place there whose key has this hash and `is_same_key`
    /// knows, or `None` at the first position with no place.
    ///
    /// In a wide index a place of another key is passed by its own bits
    /// ([`find_place_bits`]), with nothing of the table read; the key is
    /// compared only where those bits fit.
    #[inline(always)]
    fn walk_index(
        self,
        key_hash: u32,
        is_same_key: impl Fn(*const u64) -> bool,
    ) -> (u32, Option<usize>) {
        self.find_index();
        self.walk_made_index(key_hash, is_same_key)
    }

    /// [`Self::walk_index`] of a table that has its index.
    #[inline(always)]
    fn walk_made_index(
        self,
        key_hash: u32,
        is_same_key: impl Fn(*const u64) -> bool,
    ) -> (u32, Option<usize>) {
        let room_count = self.find_header().room_count;
        let index_mask = find_index_count(room_count) - 1;
        let mut index_position = key_hash & index_mask;
        // Safety: a table's block has its keys, hashes and index after its
        // values; the mask keeps the position in the index, whose places
        // are 0 or one more than a place that has an element, so its key
        // (an element taken out is taken out of the index too).
        unsafe {
            let index_start = self.find_index_start();
            if room_count <= MOST_BYTE_ROOM {
                loop {
                    let place_number = u32::from(*index_start.add(index_position as usize));
                    if place_number == 0 {
                        return (index_position, None);
                    }
                    let place_index = place_number as usize - 1;
                    if *self.find_hashes().add(place_index) == key_hash
                        && is_same_key(self.find_keys().add(place_index))
                    {
                        return (index_position, Some(place_index));
                    }
                    index_position = (index_position + 1) & index_mask;
                }
            }
            let index_start = index_start as *const u32;
            let place_bits = find_place_bits(room_count);
            loop {
                let index_word = *index_start.add(index_position as usize);
                if index_word == 0 {
                    return (index_position, None);
                }
                if (index_word ^ key_hash) >> place_bits == 0 {
                    let place_index = (index_word & ((1 << place_bits) - 1)) as usize - 1;
                    if is_same_key(self.find_keys().add(place_index)) {
                        return (index_position, Some(place_index));
                    }
                }
                index_position = (index_position + 1) & index_mask;
            }
        }
    }

    #[inline(always)]
    fn find_header(self) -> &'array ArrayHeader {
        // Safety: a view is made of a live block, which starts with its
        // header.
        unsafe { self.header_address.as_ref() }
    }

    #[inline(always)]
    pub(crate) fn find_items(self) -> *mut ItemValue {
        // Safety: the values follow the header.
        unsafe {
            (self.header_address.as_ptr() as *mut u8).add(ARRAY_HEADER_SIZE) as *mut ItemValue
        }
    }

    /// The keys of a table, 8 bytes each.
    #[inline(always)]
    fn find_keys(self) -> *mut u64 {
        // Safety: the keys follow the room for the values.
        unsafe {
            self.find_items()
                .add(self.find_header().room_count as usize) as *mut u64
        }
    }

    #[inline(always)]
    fn find_hashes(self) -> *mut u32 {
        // Safety: the hashes follow the room for the keys.
        unsafe { self.find_keys().add(self.find_header().room_count as usize) as *mut u32 }
    }

    /// The index, to search it or to change it: made first when the table
    /// was made with none ([`UNMADE_INDEX`]).
    #[cfg_attr(nphp_borrows_lists, inline(never))]
    #[cfg_attr(not(nphp_borrows_lists), inline(always))]
    fn find_index(self) -> *mut u8 {
        let index_start = self.find_index_start();
        // Safety: a table's index has a byte at least.
        if unsafe { *index_start } == UNMADE_INDEX {
            self.make_index();
        }
        index_start
    }

    /// Fills the hashes and the index of a table made with none, when it is
    /// one: its places in use are those it was made with, as whatever takes
    /// one out asks for the index first.
    #[cold]
    #[inline(never)]
    fn make_index(self) {
        let array_header = self.find_header();
        let room_count = array_header.room_count;
        if room_count > MOST_BYTE_ROOM {
            // The byte is part of a wide index's place.
            return;
        }
        let index_start = self.find_index_start();
        // Safety: the index is inside the block, and each place in use has
        // its hash. The bytes are looked at only through this address. A
        // table written in the script never starts with that byte, so this
        // block is one that may be written to.
        unsafe {
            // At least 4 bytes for two keys, and a power of two. Of a number it does not
            // know, the compiler makes no call.
            let no_places = hide_number(0);
            for part_index in 0..find_index_size(room_count) / 4 {
                index_start
                    .cast::<u32>()
                    .add(part_index)
                    .write_unaligned(no_places);
            }
            let (key_start, hash_start) = (self.find_keys(), self.find_hashes());
            let hash_seed = find_hash_seed();
            let key_hashes = (0..self.count_places()).map(|place_index| {
                let hash_place = hash_start.add(place_index);
                let word_hash = hash_key_word(hash_seed, *key_start.add(place_index));
                // As [`hash_array_key`] of the key gives it.
                *hash_place = word_hash & !TEXT_KEY_FLAG | *hash_place & TEXT_KEY_FLAG;
                *hash_place
            });
            fill_table_index(key_hashes, room_count, index_start);
        }
    }

    /// Where the index is, made or not.
    #[inline(always)]
    fn find_index_start(self) -> *mut u8 {
        // Safety: the index follows the room for the hashes.
        unsafe {
            self.find_hashes()
                .add(self.find_header().room_count as usize) as *mut u8
        }
    }
}

impl Default for ArrayValue {
    fn default() -> ArrayValue {
        ArrayValue::create_empty()
    }
}

impl core::fmt::Debug for ArrayValue {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.find_view().fmt(formatter)
    }
}

impl Clone for ArrayValue {
    #[inline(always)]
    fn clone(&self) -> ArrayValue {
        // Safety: the block is live. The count can't reach
        // UNCOUNTED_USES: that takes more places than all the memory a
        // script may hold has room for.
        //
        // Whether an array is counted is hard for the processor to
        // guess where a script takes now the empty array, now another
        // (`$list = LISTS[$number]`): the count is written either way,
        // to a place of this call's own for an array that has none.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let use_count = (*array_header).use_count;
            let mut spare_count = 0;
            find_count_place(array_header, use_count, &raw mut spare_count)
                .write_volatile(use_count.wrapping_add(1));
        }
        ArrayValue {
            header_address: self.header_address,
        }
    }
}

impl Drop for ArrayValue {
    #[inline(always)]
    fn drop(&mut self) {
        // Safety: the block is live until its last use ends.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let use_count = (*array_header).use_count;
            if use_count == 1 {
                release_block(array_header);
            } else {
                // As in `clone`: written either way.
                let mut spare_count = 0;
                find_count_place(array_header, use_count, &raw mut spare_count)
                    .write_volatile(use_count.wrapping_sub(1));
            }
        }
    }
}

/// Where the use count of an array is written: in its block, or at
/// `spare_place` for one that is never counted ([`UNCOUNTED_USES`]),
/// whose block may be in memory that can't be written to. One or the
/// other with no jump: the caller writes it as a place that must be
/// written (`write_volatile`), or the compiler takes the write to the
/// spare place out and jumps over the other.
///
/// # Safety
/// `array_header` is a live block's.
#[inline(always)]
unsafe fn find_count_place(
    array_header: *mut ArrayHeader,
    use_count: u32,
    spare_place: *mut u32,
) -> *mut u32 {
    // Safety: the address of a field of a live block; nothing is read.
    let block_place = unsafe { &raw mut (*array_header).use_count };
    core::hint::select_unpredictable(use_count == UNCOUNTED_USES, spare_place, block_place)
}

/// Frees an array nothing uses any more, with all it held. The arrays
/// inside it that nothing else uses wait in a chain (their `next_key`), so
/// no depth of arrays takes the stack. It never unwinds (`extern "C"`):
/// where a value is written over an array, the new one would have to wait
/// on the stack for that, written there in parts and read whole, which the
/// processor is slow at.
#[inline(never)]
unsafe extern "C" fn release_block(first_header: *mut ArrayHeader) {
    // Safety: a block with no use left is ours, with its one value,
    // which is taken once.
    unsafe {
        // Arrays of one element, one inside the other (what
        // `$group['a']['b'][] = ...` makes): each is let go of, and its
        // block kept, with no chain.
        let mut array_header = first_header;
        while (*array_header).room_count == FIRST_ROOM && (*array_header).used_count == 1 {
            let array_view = ArrayView {
                header_address: NonNull::new_unchecked(array_header),
                array_life: PhantomData,
            };
            let item_address = array_view.find_items();
            let mut inner_header = core::ptr::null_mut();
            if (*item_address).is_block() {
                match ItemValue::take_from(item_address)
                    .settle_reference()
                    .take_array()
                {
                    Ok(inner_array) if (*inner_array.header_address.as_ptr()).use_count == 1 => {
                        inner_header = inner_array.header_address.as_ptr();
                        core::mem::forget(inner_array);
                    }
                    Ok(inner_array) => drop(inner_array),
                    Err(item_value) => drop(item_value),
                }
            }
            if !keep_first_block(array_view) {
                release_emptied_block(array_view);
            }
            if inner_header.is_null() {
                return;
            }
            array_header = inner_header;
        }
        release_block_chain(array_header);
    }
}

/// [`release_block`] for any array.
#[inline(never)]
unsafe fn release_block_chain(first_header: *mut ArrayHeader) {
    // Safety: each block in the chain has no use left, so its header, its
    // values and its keys are ours; each value is taken once.
    unsafe {
        (*first_header).next_key = 0;
        let mut waiting_header = first_header;
        while !waiting_header.is_null() {
            let array_header = waiting_header;
            waiting_header = (*array_header).next_key as *mut ArrayHeader;
            let array_view = ArrayView {
                header_address: NonNull::new_unchecked(array_header),
                array_life: PhantomData,
            };
            let used_count = array_view.count_places();
            let item_start = array_view.find_items();
            // Of numbers alone, as many a list is, nothing is let go of. A
            // reference is a block: no need to look for one.
            let block_count =
                if array_view.has_references() || has_block_items(array_view.read_place_items()) {
                    used_count
                } else {
                    0
                };
            for place_index in 0..block_count {
                let item_address = item_start.add(place_index);
                if !(*item_address).is_block() || (*item_address).release_shared_text() {
                    continue;
                }
                // With the array of a reference only this one used.
                let item_value = ItemValue::take_from(item_address).settle_reference();
                match item_value.take_array() {
                    Ok(inner_array) => {
                        let inner_header = inner_array.header_address.as_ptr();
                        if (*inner_header).use_count == 1 {
                            core::mem::forget(inner_array);
                            (*inner_header).next_key = waiting_header as i64;
                            waiting_header = inner_header;
                        }
                    }
                    Err(item_value) => drop(item_value),
                }
            }
            if (*array_header).room_count == FIRST_ROOM && keep_first_block(array_view) {
                continue;
            }
            release_emptied_block(array_view);
        }
    }
}

/// Frees a block whose values are let go of: its keys, then its memory.
///
/// # Safety
/// The block has no use left, and its values were taken.
#[inline(always)]
unsafe fn release_emptied_block(array_view: ArrayView<'_>) {
    // Safety: the caller's promise.
    unsafe {
        let array_header = array_view.header_address.as_ptr();
        if !array_view.is_list() {
            release_table_keys(array_view);
        }
        let block_size = find_block_size(!array_view.is_list(), (*array_header).room_count);
        forget_last_miss();
        release_bytes(array_header as *mut u8, block_size);
    }
}

/// Lets go of the keys of a table. Those of whole numbers, and strings
/// that are in the table itself, have nothing to let go of.
///
/// # Safety
/// The block is the caller's, and its keys are not read after.
#[inline(always)]
unsafe fn release_table_keys(array_view: ArrayView<'_>) {
    let key_marks = array_view.find_header().key_marks;
    if key_marks & NUMBER_KEYS_MARK == 0 {
        // Safety: the caller's promise.
        unsafe { release_text_keys(array_view, key_marks & TEXT_KEYS_MARK != 0) }
    }
}

/// [`release_table_keys`] of a table that has strings among its keys:
/// `has_texts_alone` when all are.
///
/// # Safety
/// As [`release_table_keys`]'s.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
unsafe fn release_text_keys(array_view: ArrayView<'_>, has_texts_alone: bool) {
    // Safety: the caller's promise; every place in use has a key, whose
    // word is 0 once it was let go of.
    unsafe {
        let place_count = array_view.count_places();
        let (key_start, hash_start) = (array_view.find_keys(), array_view.find_hashes());
        let key_words = core::slice::from_raw_parts(key_start, place_count);
        if has_texts_alone && place_count >= FIRST_ROOM as usize && are_packed_words(key_words) {
            return;
        }
        for place_index in 0..place_count {
            let key_word = *key_start.add(place_index);
            // One jump: whether a whole number is odd, as a packed string's
            // word is, can't be guessed.
            const _: () = assert!(is_packed_word(1) && TEXT_KEY_FLAG == 1 << 31);
            let text_bit = u64::from(*hash_start.add(place_index) >> 31);
            if hide_word(!key_word & text_bit) != 0 && key_word != 0 {
                core::ptr::drop_in_place(key_start.add(place_index) as *mut KeyText);
            }
        }
    }
}

/// The 8 bytes of a value beside its type, whatever they are: a block's
/// address in a string.
///
/// # Safety
/// A value is there.
#[allow(dead_code)]
#[inline(always)]
unsafe fn read_item_word(item_address: *const ItemValue) -> u64 {
    const { assert!(size_of::<ItemValue>() == 16) };
    let word_address = item_address
        .cast::<u8>()
        .wrapping_add(8 - crate::array_items::MARK_OFFSET)
        .cast::<u64>();
    // Safety: the caller's promise. `null` has no such bytes, so the
    // compiler is not to know anything of what is read.
    unsafe {
        let item_word: u64;
        core::arch::asm!(
            "mov {}, [{}]",
            out(reg) item_word,
            in(reg) word_address,
            options(readonly, nostack, preserves_flags)
        );
        item_word
    }
}

/// Lets go of the strings among the values of an array that has no array.
///
/// # Safety
/// The block is the caller's, and its values are not read after.
#[allow(dead_code)]
#[cfg_attr(all(nphp_runtime, not(nphp_takes_spares)), inline(never))]
#[cfg_attr(any(not(nphp_runtime), nphp_takes_spares), inline(always))]
unsafe fn release_text_items(item_start: *mut ItemValue, place_count: usize) {
    let mut place_index = 0;
    while place_index < place_count {
        // Safety: the caller's promise; each is let go of once.
        unsafe {
            let item_address = item_start.add(place_index);
            place_index += 1;
            if !(*item_address).is_block() {
                continue;
            }
            // One string again and again, as `array_fill` puts it there: a
            // use at a time, each would wait for the one before it.
            let block_word = read_item_word(item_address);
            let mut same_count = 0;
            while place_index < place_count
                && read_item_word(item_address.add(same_count + 1)) == block_word
                && (*item_address.add(same_count + 1)).is_block()
            {
                same_count += 1;
                place_index += 1;
            }
            if same_count != 0 && !(*item_address).count_text_uses(-(same_count as i32)) {
                place_index -= same_count;
            }
            if !(*item_address).release_shared_text() {
                core::ptr::drop_in_place(item_address);
            }
        }
    }
}

/// Keeps a freed block of the first room for the next array made of one
/// element ([`ArrayValue::insert_first`]): a list, or a table of one
/// element with its key, which the next table of that key takes as it is.
/// The block it takes the place of is freed. `false`, with nothing done,
/// for a table that isn't such a one.
///
/// What is kept: at most [`KEPT_BLOCK_COUNT`] blocks of the first room
/// for each thread (a compiled program has one), about 1.3 KiB, and a key
/// of at most [`MOST_KEPT_KEY`] bytes with each.
///
/// # Safety
/// The block has the first room and no use left, and its values were
/// taken.
#[inline(always)]
unsafe fn keep_first_block(array_view: ArrayView<'_>) -> bool {
    // Safety: the caller's promise; a table's first place has its key
    // and its hash when the table has one place and one element.
    unsafe {
        let array_header = array_view.header_address.as_ptr();
        let place_index = if array_view.is_list() {
            KEPT_LIST_PLACE
        } else {
            if (*array_header).used_count != 1
                || (*array_header).element_count != 1
                || (*array_header).block_form != TABLE_FORM
            {
                return false;
            }
            let key_address = array_view.find_keys();
            if *array_view.find_hashes() & TEXT_KEY_FLAG != 0
                && (*key_address == 0
                    || (*(key_address as *const KeyText)).find_bytes().len() > MOST_KEPT_KEY)
            {
                return false;
            }
            find_kept_place(*key_address)
        };
        let old_block = swap_kept_block(place_index, array_header as *mut u8);
        if !old_block.is_null() {
            release_kept_block(old_block as *mut ArrayHeader);
        }
        true
    }
}

/// Where a freed table of one element is kept, by its key as a table
/// holds it: the number, or the address of the string's block. So a table
/// is taken again for the very string it was made with (a key written in
/// the script is one), with no hash worked out. The highest bits of the
/// product depend on all of the word's: on each letter of a short key.
#[inline(always)]
const fn find_kept_place(key_word: u64) -> usize {
    const _: () = assert!(KEPT_LIST_PLACE == 1 << (64 - KEPT_PLACE_SHIFT));
    (key_word.wrapping_mul(KEPT_PLACE_FACTOR) >> KEPT_PLACE_SHIFT) as usize
}

/// The kept table of one element whose key is `key_word` (a string's
/// block when `is_text`), taken from its place; null when none is kept.
///
/// # Safety
/// What is kept are blocks [`keep_first_block`] kept.
#[inline(always)]
unsafe fn take_kept_table(key_word: u64, is_text: bool) -> *mut ArrayHeader {
    let kept_place = find_kept_place(key_word);
    let kept_header = read_kept_block(kept_place) as *mut ArrayHeader;
    if kept_header.is_null() {
        return kept_header;
    }
    // Safety: a kept table has its key and its hash at its first place.
    unsafe {
        let kept_view = ArrayView {
            header_address: NonNull::new_unchecked(kept_header),
            array_life: PhantomData,
        };
        if *kept_view.find_keys() != key_word
            || (*kept_view.find_hashes() & TEXT_KEY_FLAG != 0) != is_text
        {
            return core::ptr::null_mut();
        }
    }
    swap_kept_block(kept_place, core::ptr::null_mut());
    kept_header
}

/// Makes a kept block the array of `item_value` alone, with the key the
/// block has.
///
/// # Safety
/// The block was kept, and is kept no more; `is_table` says what it is.
#[inline(always)]
unsafe fn fill_kept_block(
    kept_header: *mut ArrayHeader,
    (is_table, next_key): (bool, i64),
    item_value: ItemValue,
) -> ArrayValue {
    // Safety: a kept block has the first room and holds no value; a kept
    // table has its key and its hash at its first place.
    unsafe {
        let kept_view = ArrayView {
            header_address: NonNull::new_unchecked(kept_header),
            array_life: PhantomData,
        };
        kept_header.write(ArrayHeader {
            use_count: 1,
            block_kind: ARRAY_KIND,
            block_form: if is_table { TABLE_FORM } else { LIST_FORM },
            key_marks: if !is_table {
                0
            } else if *kept_view.find_hashes() & TEXT_KEY_FLAG == 0 {
                NUMBER_KEYS_MARK
            } else {
                TEXT_KEYS_MARK
            },
            collector_marks: 0,
            element_count: 1,
            used_count: 1,
            room_count: FIRST_ROOM,
            pointer_place: 0,
            next_key,
        });
        item_value.write_new(kept_view.find_items());
        if is_table {
            // The index as a new table of this key has it.
            forget_last_miss();
            let index_start = kept_view.find_index_start();
            index_start.cast::<u64>().write_unaligned(0);
            let index_mask = find_index_count(FIRST_ROOM) - 1;
            *index_start.add((*kept_view.find_hashes() & index_mask) as usize) = 1;
        }
        ArrayValue {
            header_address: NonNull::new_unchecked(kept_header),
        }
    }
}

/// Frees a block [`keep_first_block`] kept.
///
/// # Safety
/// The block is one it kept, and no place keeps it any more.
#[cold]
#[inline(never)]
unsafe fn release_kept_block(array_header: *mut ArrayHeader) {
    // Safety: a kept block is one whose values were taken; a kept table
    // has one place, with its key.
    unsafe {
        release_emptied_block(ArrayView {
            header_address: NonNull::new_unchecked(array_header),
            array_life: PhantomData,
        });
    }
}

/// Frees the blocks this thread keeps for the next arrays of one
/// element: for the tests that count a thread's memory.
#[cfg(test)]
fn release_kept_blocks() {
    for place_index in 0..KEPT_BLOCK_COUNT {
        let kept_block = swap_kept_block(place_index, core::ptr::null_mut());
        if !kept_block.is_null() {
            // Safety: the place kept it, and keeps it no more.
            unsafe { release_kept_block(kept_block as *mut ArrayHeader) };
        }
    }
}

/// Lets go of a place's key when it is a string.
unsafe fn release_key(array_view: ArrayView<'_>, place_index: usize) {
    // Safety: the caller gives a used place of a table it may change.
    unsafe {
        let key_address = array_view.find_keys().add(place_index);
        if *array_view.find_hashes().add(place_index) & TEXT_KEY_FLAG != 0 && *key_address != 0 {
            drop((key_address as *mut KeyText).read());
            *key_address = 0;
        }
    }
}

/// Takes a place out of the index of a table of [`FIRST_ROOM`], which is
/// one word: [`clear_index_position`] in a few steps, when no place comes
/// right after it in the index, as most often. `false`, with nothing
/// done, when one does.
///
/// # Safety
/// As [`find_index_position`].
#[inline(always)]
unsafe fn clear_small_place(array_view: ArrayView<'_>, place_index: usize) -> bool {
    const _: () = assert!(find_index_size(FIRST_ROOM) == 8);
    const EVERY_BYTE: u64 = 0x0101_0101_0101_0101;
    // Safety: the index is 8 bytes.
    unsafe {
        let index_word = array_view.find_index_start() as *mut u64;
        let index_bytes = u64::from_le(index_word.read_unaligned());
        if index_bytes as u8 == UNMADE_INDEX {
            // Not one word of places yet.
            return false;
        }
        // The byte of the place is 0 once each byte is compared with it;
        // the lowest one marked is the first such.
        let other_bytes = index_bytes ^ (EVERY_BYTE * (place_index as u64 + 1));
        let marked_bytes = other_bytes.wrapping_sub(EVERY_BYTE) & !other_bytes & EVERY_BYTE << 7;
        let bit_offset = marked_bytes.trailing_zeros() & 0x38;
        if index_bytes.rotate_right(bit_offset + 8) & 0xFF != 0 || marked_bytes == 0 {
            return false;
        }
        index_word.write_unaligned((index_bytes & !(0xFF << bit_offset)).to_le());
    }
    forget_last_miss();
    true
}

/// The position of the index that has a place of a table.
///
/// # Safety
/// The place has an element (or had one, and the index has it still) in
/// a table the caller may change.
#[inline(always)]
unsafe fn find_index_position(array_view: ArrayView<'_>, place_index: usize) -> u32 {
    let room_count = array_view.find_header().room_count;
    let index_mask = find_index_count(room_count) - 1;
    // Safety: the caller's promise: the index has the place, at or after
    // where its hash starts, and the mask keeps the positions in it.
    unsafe {
        let index_start = array_view.find_index();
        let mut index_position = *array_view.find_hashes().add(place_index) & index_mask;
        while read_index_place(index_start, room_count, index_position) != place_index as u32 + 1 {
            index_position = (index_position + 1) & index_mask;
        }
        index_position
    }
}

/// Takes the place at a position out of the index of a table, and moves
/// each place that follows back to where a search for its key still
/// reaches it. So the index has no place of an element taken out: a
/// search for another key passes nothing of it, and a table whose
/// elements are taken out and added by turns keeps its searches as short
/// as they were (improvement 18.3).
///
/// # Safety
/// The position has a place of a table the caller may change; each place
/// of the index has its hash.
unsafe fn clear_index_position(array_view: ArrayView<'_>, index_position: u32) -> u32 {
    forget_last_miss();
    let room_count = array_view.find_header().room_count;
    let index_mask = find_index_count(room_count) - 1;
    // Safety: the caller's promise; the mask keeps the positions in the
    // index, which has a position with no place, where this ends.
    unsafe {
        let index_start = array_view.find_index_start();
        let hash_start = array_view.find_hashes();
        let mut free_position = index_position;
        let mut next_position = (index_position + 1) & index_mask;
        loop {
            let place_number = read_index_place(index_start, room_count, next_position);
            if place_number == 0 {
                break;
            }
            // A place moves back when its search starts at the free
            // position or before it: as far from where it is, or farther.
            let key_hash = *hash_start.add(place_number as usize - 1);
            let first_distance = next_position.wrapping_sub(key_hash) & index_mask;
            let free_distance = next_position.wrapping_sub(free_position) & index_mask;
            if first_distance >= free_distance {
                write_index_place(
                    index_start,
                    room_count,
                    free_position,
                    (key_hash, place_number),
                );
                free_position = next_position;
            }
            next_position = (next_position + 1) & index_mask;
        }
        write_index_place(index_start, room_count, free_position, (0, 0));
        free_position
    }
}

/// Gives back the last places of a table when their elements were taken
/// out, as PHP does: a script that adds and takes out by turns stays
/// where it is, and never has its places closed up for it.
///
/// # Safety
/// The table is one the caller may change, and the index has no place
/// of an element taken out.
#[inline(always)]
unsafe fn free_last_places(array_view: ArrayView<'_>) {
    // Safety: the caller's promise; a place below the count of those
    // used has a value, or the mark of none.
    unsafe {
        let array_header = array_view.header_address.as_ptr();
        let item_start = array_view.find_items();
        let mut used_count = (*array_header).used_count;
        while used_count > 0 && (*item_start.add(used_count as usize - 1)).is_unset() {
            used_count -= 1;
        }
        (*array_header).used_count = used_count;
        (*array_header).pointer_place = (*array_header).pointer_place.min(used_count);
        move_walks(array_view, (array_view, false), |walked_place| {
            walked_place.min(used_count as usize)
        });
    }
}

impl ArrayValue {
    #[inline(always)]
    pub fn create_empty() -> ArrayValue {
        ArrayValue {
            header_address: NonNull::from(&EMPTY_ARRAY),
        }
    }

    /// The array a script's `[...]` adds its elements to, whether it is a
    /// table from the start and how many there are; 0 for one element with
    /// a key, whose key says what the block is.
    #[inline(always)]
    pub fn create_started((is_table, element_count): (bool, usize)) -> Option<ArrayValue> {
        if element_count == 0 {
            return Some(ArrayValue::create_empty());
        }
        ArrayValue::create_with_room(is_table, element_count)
    }

    /// The array of one element with a whole number as its key, as
    /// [`Self::insert_item`] makes it of an array with none; `None` past
    /// a memory limit.
    #[inline(always)]
    pub fn create_with_number(key_number: i64, item_value: ItemValue) -> Option<ArrayValue> {
        let array_key = ArrayKey::WholeNumber(key_number);
        // A list keeps no hash.
        let key_hash = match key_number {
            0 => 0,
            _ => hash_array_key(find_hash_seed(), array_key),
        };
        let mut new_array = ArrayValue::create_empty();
        new_array
            .insert_first((array_key, key_hash), None, item_value)
            .ok()?;
        Some(new_array)
    }

    /// The array of one element with a string as its key, whose hash (of
    /// this process) is known; `None` past a memory limit.
    #[inline(always)]
    pub fn create_with_text(
        (key_bytes, key_hash): (&[u8], u32),
        key_text: KeyText,
        item_value: ItemValue,
    ) -> Option<ArrayValue> {
        let mut new_array = ArrayValue::create_empty();
        new_array
            .insert_first(
                (ArrayKey::TextKey(key_bytes), key_hash),
                Some(key_text),
                item_value,
            )
            .ok()?;
        Some(new_array)
    }

    /// The array of one element with a string as its key, when a freed
    /// one made with this very string ([`KeyText::find_word`]) is kept: no hash is
    /// worked out and no memory asked for. `Err`, with the value given
    /// back, when none is kept: [`Self::create_with_text`] makes it.
    #[inline(always)]
    pub fn create_from_kept(key_word: u64, item_value: ItemValue) -> Result<ArrayValue, ItemValue> {
        // Safety: what is kept are blocks kept for this.
        unsafe {
            let kept_header = take_kept_table(key_word, true);
            if kept_header.is_null() {
                return Err(item_value);
            }
            Ok(fill_kept_block(
                kept_header,
                (true, EMPTY_ARRAY.next_key),
                item_value,
            ))
        }
    }

    /// An array with no element and room for `room_count`; `None` past a
    /// memory limit.
    pub fn create_with_room(is_table: bool, room_count: usize) -> Option<ArrayValue> {
        if room_count as u64 > MOST_ROOM {
            return None;
        }
        let room_count = room_count as u32;
        let block_size = find_block_size(is_table, room_count);
        let header_address = NonNull::new(allocate_bytes(block_size) as *mut ArrayHeader)?;
        // Safety: the block is ours, and as large as asked.
        Some(unsafe { ArrayValue::start_block(header_address, (is_table, room_count)) })
    }

    /// [`Self::create_with_room`] for the array a function gives: in the
    /// block of the one whose place it takes, when nothing else uses that
    /// one and it has the same room, or a little more
    /// ([`Self::fits_given_room`]).
    #[inline(always)]
    pub fn create_given(is_table: bool, room_count: usize) -> Option<ArrayValue> {
        if let Some(spare_item) = ItemValue::take_spare_item() {
            let same_block = ArrayValue::take_spare_block(spare_item, is_table, |spare_room| {
                ArrayValue::fits_given_room((is_table, room_count), spare_room)
            });
            if let Some(array_value) = same_block {
                if !is_table {
                    array_value.mark_asked_room(room_count);
                }
                return Some(array_value);
            }
            ArrayValue::release_whole(spare_item);
        }
        ArrayValue::create_with_room(is_table, room_count)
    }

    /// [`Self::create_given`] for a list with places that hold nothing,
    /// whose length is another each time: a small block may have more room
    /// than it needs.
    #[inline(always)]
    fn create_holed(room_count: usize) -> Option<ArrayValue> {
        let mut same_block = None;
        if let Some(spare_item) = ItemValue::take_spare_item() {
            let most_room = MOST_SPARE_ROOM.max(room_count);
            same_block = ArrayValue::take_spare_block(spare_item, false, |spare_room| {
                (room_count..=most_room).contains(&spare_room)
            });
            if same_block.is_none() {
                ArrayValue::release_whole(spare_item);
            }
        }
        let array_value = match same_block {
            Some(array_value) => array_value,
            None => ArrayValue::create_with_room(false, room_count)?,
        };
        array_value.mark_asked_room(room_count);
        Some(array_value)
    }

    /// Marks a list just made as one with the room that was asked for, as
    /// PHP's array has it: its block may have more.
    #[inline(always)]
    fn mark_asked_room(&self, room_count: usize) {
        // Safety: the header of a list of ours.
        unsafe {
            (*self.header_address.as_ptr()).key_marks = find_room_marks(room_count as u32);
        }
    }

    /// Lets go of the array a new one takes the place of, which can't have
    /// its block, before that one is made: with the steps for an array of
    /// values alone that nothing else uses. The value is left as it is when
    /// it holds another one.
    #[inline(never)]
    fn release_whole(spare_item: &mut ItemValue) {
        let Some(spare_array) = spare_item.find_array_mut() else {
            return;
        };
        let is_table = spare_array.find_view().find_header().block_form == TABLE_FORM;
        if !spare_array.release_contents(is_table) {
            return;
        }
        let spare_array = core::mem::replace(spare_item, ItemValue::NO_VALUE).take_array();
        if let Ok(spare_array) = spare_array {
            let room_count = spare_array.find_view().find_header().room_count;
            let block_size = find_block_size(is_table, room_count);
            // Safety: a block of ours of that room, which holds nothing.
            unsafe { release_bytes(spare_array.into_block().as_ptr() as *mut u8, block_size) };
        }
    }

    /// An array with no element in the block of the one a value is, which
    /// is then no value; `None`, with nothing done, when something else
    /// uses that one, it holds an array, or its form or room is another.
    #[inline(always)]
    pub fn create_over(
        spare_item: &mut ItemValue,
        (is_table, room_count): (bool, usize),
    ) -> Option<ArrayValue> {
        ArrayValue::take_spare_block(spare_item, is_table, |spare_room| {
            ArrayValue::fits_spare_room((is_table, room_count), spare_room)
        })
    }

    /// Whether a block with room for `spare_room` is as good for an array
    /// of `room_count` as its own: a table's may be a little more.
    #[inline(always)]
    fn fits_spare_room((is_table, room_count): (bool, usize), spare_room: usize) -> bool {
        spare_room == room_count
            || is_table
                && room_count < spare_room
                && find_index_count(room_count as u32) == find_index_count(spare_room as u32)
    }

    /// [`Self::fits_spare_room`] of the array a function gives, whose
    /// length may be another each time: a small list's may be more too.
    #[inline(always)]
    fn fits_given_room((is_table, room_count): (bool, usize), spare_room: usize) -> bool {
        ArrayValue::fits_spare_room((is_table, room_count), spare_room)
            || !is_table && (room_count..=MOST_SPARE_ROOM).contains(&spare_room)
    }

    /// [`Self::create_given`], which lets go of no value of the array
    /// whose block it takes: that is left to what writes the new ones, in
    /// one pass ([`HeldItems`]). Those may be arrays too.
    #[inline(always)]
    fn open_given(is_table: bool, room_count: usize) -> Option<(ArrayValue, HeldItems)> {
        if let Some(spare_item) = ItemValue::take_spare_item() {
            let block_form = if is_table { TABLE_FORM } else { LIST_FORM };
            if let Some(spare_array) = spare_item.find_array_mut()
                && let spare_view = spare_array.find_view()
                && let spare_header = spare_view.find_header()
                && spare_header.use_count == 1
                && spare_header.block_form == block_form
                && let spare_room = spare_header.room_count
                && ArrayValue::fits_given_room((is_table, room_count), spare_room as usize)
            {
                let held_count = spare_view.count_places();
                if is_table {
                    // Safety: the block is ours alone, and nothing reads
                    // its keys after.
                    unsafe { release_table_keys(spare_view) };
                }
                forget_last_miss();
                let spare_array = core::mem::replace(spare_item, ItemValue::NO_VALUE).take_array();
                // Safety: a block of ours of that room, whose values
                // `HeldItems` has.
                let array_value = unsafe {
                    ArrayValue::start_block(spare_array.ok()?.into_block(), (is_table, spare_room))
                };
                if !is_table {
                    array_value.mark_asked_room(room_count);
                }
                let held_items = HeldItems {
                    held_count,
                    spare_item: Some(spare_item),
                };
                return Some((array_value, held_items));
            }
            ArrayValue::release_whole(spare_item);
        }
        let held_items = HeldItems {
            held_count: 0,
            spare_item: None,
        };
        ArrayValue::create_with_room(is_table, room_count)
            .map(|array_value| (array_value, held_items))
    }

    /// [`Self::create_over`] of an array whose room `fits_room` takes.
    #[inline(always)]
    fn take_spare_block(
        spare_item: &mut ItemValue,
        is_table: bool,
        fits_room: impl FnOnce(usize) -> bool,
    ) -> Option<ArrayValue> {
        if let Some(spare_array) = spare_item.find_array_mut()
            && let spare_room = spare_array.find_view().find_header().room_count
            && fits_room(spare_room as usize)
            && spare_array.release_contents(is_table)
        {
            let spare_array = core::mem::replace(spare_item, ItemValue::NO_VALUE).take_array();
            // Safety: a block of ours of that room, which holds nothing.
            return Some(unsafe {
                ArrayValue::start_block(spare_array.ok()?.into_block(), (is_table, spare_room))
            });
        }
        None
    }

    /// The list a value is, as one just made with the values it has, when
    /// nothing else uses it, it has `item_count` of them, and
    /// they are those `has_items` says are wanted; `None`, with nothing
    /// done, for another value.
    #[inline(always)]
    pub fn renew_list(
        spare_item: &mut ItemValue,
        item_count: usize,
        has_items: impl FnOnce(&[ItemValue]) -> bool,
    ) -> Option<ArrayValue> {
        let array_view = spare_item.find_array_mut()?.find_view();
        let array_header = array_view.find_header();
        if array_header.use_count != 1
            || array_header.block_form != LIST_FORM
            || array_header.used_count as usize != item_count
            || !has_items(array_view.read_place_items())
        {
            return None;
        }
        let spare_room = array_header.room_count;
        let spare_array = core::mem::replace(spare_item, ItemValue::NO_VALUE).take_array();
        // Safety: a block of ours of that room, whose first places all have
        // a value.
        unsafe {
            let same_list =
                ArrayValue::start_block(spare_array.ok()?.into_block(), (false, spare_room));
            same_list.mark_asked_room(item_count);
            let array_header = same_list.header_address.as_ptr();
            (*array_header).used_count = item_count as u32;
            (*array_header).element_count = item_count as u32;
            (*array_header).next_key = item_count as i64;
            Some(same_list)
        }
    }

    /// Lets go of the table the one just made takes the place of, when
    /// nothing else uses it, as writing the new one there would: what is in
    /// it is known to be a table's.
    #[inline(always)]
    pub fn release_spare(spare_item: &mut ItemValue) {
        if let Some(spare_array) = spare_item.find_array_mut()
            && spare_array.release_contents(true)
        {
            let spare_array = core::mem::replace(spare_item, ItemValue::NO_VALUE).take_array();
            if let Ok(spare_array) = spare_array {
                let block_size =
                    find_block_size(true, spare_array.find_view().find_header().room_count);
                // Safety: a block of ours of that room, which holds nothing.
                unsafe { release_bytes(spare_array.into_block().as_ptr() as *mut u8, block_size) };
            }
        }
    }

    /// Lets go of all an array of this form has, of whole numbers, strings
    /// and the like alone, when nothing else uses it: the block is then to
    /// be written anew. `false`, with nothing done, for another one.
    #[inline(always)]
    fn release_contents(&mut self, is_table: bool) -> bool {
        let array_view = self.find_view();
        let array_header = array_view.find_header();
        let block_form = if is_table { TABLE_FORM } else { LIST_FORM };
        if array_header.use_count != 1 || array_header.block_form != block_form {
            return false;
        }
        let most_mark = find_most_mark(array_view.read_place_items());
        if most_mark > FIRST_BLOCK_MARK {
            return false;
        }
        // Safety: the block is ours alone, so what is in it is let go of
        // once, and nothing reads it after.
        unsafe {
            if most_mark == FIRST_BLOCK_MARK {
                release_text_items(array_view.find_items(), array_view.count_places());
            }
            if is_table {
                release_table_keys(array_view);
            }
        }
        forget_last_miss();
        true
    }

    /// The address of the block, with the use this had of it.
    #[inline(always)]
    fn into_block(self) -> NonNull<ArrayHeader> {
        core::mem::ManuallyDrop::new(self).header_address
    }

    /// The array with no element and this form and room.
    ///
    /// # Safety
    /// The block is large enough, and the caller's.
    #[inline(always)]
    unsafe fn start_block(
        header_address: NonNull<ArrayHeader>,
        (is_table, room_count): (bool, u32),
    ) -> ArrayValue {
        let key_marks = if is_table {
            0
        } else {
            find_room_marks(room_count)
        };
        // Safety: the block is ours, and as large as asked.
        unsafe {
            // In whole words: what reads a part of the header next has to
            // wait when two writes made it.
            let block_form = if is_table { TABLE_FORM } else { LIST_FORM };
            let use_word = 1
                | u64::from(ARRAY_KIND) << 32
                | u64::from(block_form) << 40
                | u64::from(key_marks) << 48;
            // No element, no place used; the room, with the pointer at 0.
            let header_words = [use_word, 0, u64::from(room_count), NO_NEXT_KEY as u64];
            header_address.cast::<[u64; 4]>().write(header_words);
            let array_value = ArrayValue { header_address };
            if is_table {
                array_value.clear_index();
            }
            array_value
        }
    }

    #[inline(always)]
    pub fn find_view(&self) -> ArrayView<'_> {
        ArrayView {
            header_address: self.header_address,
            array_life: PhantomData,
        }
    }

    /// The array at an address [`Self::into_address`] gave, which takes
    /// that use.
    ///
    /// # Safety
    /// The address is such a one, not given yet; or a block of a program's
    /// constant data.
    #[allow(dead_code)]
    pub unsafe fn from_address(block_address: u64) -> ArrayValue {
        ArrayValue {
            // Safety: the caller's promise.
            header_address: unsafe { NonNull::new_unchecked(block_address as *mut ArrayHeader) },
        }
    }

    /// The block's address, which keeps this use of it.
    #[allow(dead_code)]
    pub fn into_address(self) -> u64 {
        let block_address = self.header_address.as_ptr() as u64;
        core::mem::forget(self);
        block_address
    }

    /// Whether nothing else uses the array, so it is written to where it is.
    #[inline(always)]
    pub fn is_unshared(&self) -> bool {
        self.find_view().find_header().use_count == 1
    }

    /// Whether a `foreach` by reference walks it, or walked it.
    #[inline(always)]
    pub fn is_walked(&self) -> bool {
        self.find_view().find_header().collector_marks & WALKED_MARK != 0
    }

    /// Says whether a `foreach` by reference walks the array, which is no
    /// constant.
    pub fn mark_walked(&mut self, is_walked: bool) {
        assert!(self.find_view().find_header().use_count != UNCOUNTED_USES);
        // Safety: the header of an array that can be written.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if is_walked {
                (*array_header).collector_marks |= WALKED_MARK;
            } else {
                (*array_header).collector_marks &= !WALKED_MARK;
            }
        }
    }

    /// `$list = []` for a list nothing else uses, with room for
    /// [`MOST_KEPT_ROOM`] values at most: its values are let go of and its
    /// room stays, for the values the script gives it next. A list that
    /// has references is a plain one again after, unless a `foreach` walks
    /// it. `false`, with nothing done, for any other array.
    #[inline(always)]
    pub fn empty_list(&mut self) -> bool {
        // Safety: the header and the used places of an array of the
        // caller's own; each value is taken once, when the list has no
        // place any more.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).use_count != 1
                || ((*array_header).block_form != LIST_FORM
                    && ((*array_header).block_form != LIST_FORM | SHARED_FORM
                        || (*array_header).collector_marks & WALKED_MARK != 0))
                || (*array_header).room_count > MOST_KEPT_ROOM
            {
                return false;
            }
            let used_count = (*array_header).used_count as usize;
            (*array_header).block_form = LIST_FORM;
            (*array_header).collector_marks &= !SOLE_MARK;
            (*array_header).element_count = 0;
            (*array_header).used_count = 0;
            (*array_header).pointer_place = 0;
            (*array_header).next_key = NO_NEXT_KEY;
            // A new array, to PHP: with the room of one.
            (*array_header).key_marks = 0;
            let item_start = self.find_view().find_items();
            for place_index in 0..used_count {
                let item_address = item_start.add(place_index);
                if (*item_address).is_block() {
                    drop(item_address.read());
                }
            }
        }
        true
    }

    /// `$list = [1, 2]`, an array written in the script, for a list as
    /// [`Self::empty_list`] takes it with room for the new values: they go
    /// where the old ones were, as the script most often adds to them next
    /// and the copy that would be made then is not. `false`, with nothing
    /// done, for any other array and for more than [`MOST_REFILLED_VALUES`]
    /// values.
    #[inline(always)]
    pub fn refill_list(&mut self, written_view: ArrayView<'_>) -> bool {
        self.refill_then_add(written_view, None) != 0
    }

    /// [`Self::refill_list`], then `$list[] = <item>` where the list has
    /// room for that one too: how many of the two are done.
    #[inline(always)]
    pub fn refill_then_add(
        &mut self,
        written_view: ArrayView<'_>,
        added_item: Option<ItemValue>,
    ) -> usize {
        let written_count = written_view.find_header().used_count;
        let room_count = self.find_view().find_header().room_count;
        if written_count > MOST_REFILLED_VALUES
            // One written with keys may have places with no element.
            || !written_view.is_plain_list()
            || room_count < written_count
            || !self.empty_list()
        {
            return 0;
        }
        if written_count == 0 && added_item.is_none() {
            return 1;
        }
        // Safety: the header of an array of its own, which has no place
        // used and room for as many as are written.
        unsafe {
            let (item_start, written_start) =
                (self.find_view().find_items(), written_view.find_items());
            for place_index in 0..written_count as usize {
                let (new_item, written_item) =
                    (item_start.add(place_index), written_start.add(place_index));
                if (*written_item).is_block() {
                    new_item.write((*written_item).clone());
                } else {
                    // A plain value is its bytes.
                    new_item.copy_from_nonoverlapping(written_item, 1);
                }
            }
            let mut new_count = written_count;
            let mut done_count = 1;
            if let Some(added_item) = added_item
                && written_count < room_count
            {
                added_item.write_new(item_start.add(written_count as usize));
                new_count += 1;
                done_count = 2;
            }
            if new_count != 0 {
                let array_header = self.header_address.as_ptr();
                (*array_header).element_count = new_count;
                (*array_header).used_count = new_count;
                (*array_header).next_key = i64::from(new_count);
            }
            done_count
        }
    }

    /// Makes a list nothing else uses the list of `item_value` alone, in
    /// the room it has: `false`, with nothing done, for any other array
    /// and for a list with no room.
    #[inline(always)]
    pub fn refill_with_one(&mut self, item_value: ItemValue) -> bool {
        // Safety: the header of the caller's array, which has room for
        // one value at least; [`Self::empty_list`] leaves no value in it.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).room_count == 0 || !self.empty_list() {
                return false;
            }
            item_value.write_new(self.find_view().find_items());
            (*array_header).used_count = 1;
            (*array_header).element_count = 1;
            (*array_header).next_key = 1;
        }
        true
    }

    /// Whether two values are one array in memory.
    #[inline(always)]
    pub fn is_same_block(&self, other_value: &ArrayValue) -> bool {
        self.header_address == other_value.header_address
    }

    /// Keeps `key_text` for the string key at a place, in the place of
    /// the array's own string of the same bytes: one string in memory the
    /// less, and a key [`ArrayView::find_known_place`] knows at once.
    /// Whoever else uses the array sees no change. `false`, with nothing
    /// done, for a place whose key is not these bytes.
    pub fn share_place_key(&mut self, place_index: usize, key_text: KeyText) -> bool {
        let array_view = self.find_view();
        if array_view.find_header().use_count == UNCOUNTED_USES
            || array_view.find_header().block_form != TABLE_FORM
            || place_index >= array_view.count_places()
        {
            return false;
        }
        match array_view.find_place_text(place_index) {
            Some(held_text) if is_same_key(held_text, key_text.find_bytes()) => {}
            _ => return false,
        }
        // Safety: the place's key is a string, as above, which is let go
        // of for one of the same bytes: its hash stays.
        unsafe {
            let key_address = array_view.find_keys().add(place_index) as *mut KeyText;
            drop(key_address.replace(key_text));
        }
        true
    }

    /// The array at one of its places, which holds `null` then, when
    /// nothing else uses either of them; `None`, with nothing done, for any
    /// other. The array written in the script inside another one is written
    /// over it before that one is written over this.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn take_inner_array(&mut self, place_index: usize) -> Option<ArrayValue> {
        let is_alone = |array_view: ArrayView<'_>| {
            let array_header = array_view.find_header();
            array_header.use_count == 1 && array_header.collector_marks & WALKED_MARK == 0
        };
        let own_view = self.find_view();
        if !is_alone(own_view)
            || own_view.has_references()
            || place_index >= own_view.count_places()
        {
            return None;
        }
        // Safety: one of the used places of the caller's own array.
        let place_item = unsafe { &mut *own_view.find_items().add(place_index) };
        if !is_alone(place_item.view_array()?) {
            return None;
        }
        core::mem::replace(place_item, ItemValue::NULL_VALUE)
            .take_array()
            .ok()
    }

    /// The values of the array, to write over where they are, when nothing
    /// else uses it and it has the keys of `other_view` at the same places
    /// and no other place, none of them taken out: what a copy of that
    /// array has when only its values were changed since. `None` for any
    /// other. The same string kept twice counts as two keys.
    #[inline(always)]
    pub fn find_refilled_items(&mut self, other_view: ArrayView<'_>) -> Option<&mut [ItemValue]> {
        if self.find_view().find_header().used_count > other_view.find_header().used_count {
            // Safety: the count is that of the places used, each of which
            // has its value after the array was cut to them.
            return self.cut_to_places(other_view).then(|| unsafe {
                core::slice::from_raw_parts_mut(
                    self.find_view().find_items(),
                    other_view.count_places(),
                )
            });
        }
        let own_view = self.find_view();
        let (own_header, other_header) = (own_view.find_header(), other_view.find_header());
        let used_count = own_header.used_count as usize;
        if own_header.use_count != 1
            || own_header.block_form != other_header.block_form
            || own_view.has_references()
            // A list's room in PHP, which a copy has too.
            || (own_header.block_form == LIST_FORM
                && own_header.key_marks != other_header.key_marks)
            || own_header.element_count != own_header.used_count
            || own_header.element_count != other_header.element_count
            || own_header.used_count != other_header.used_count
            // PHP's copy of an array whose pointer is past its end starts
            // again at its first element.
            || (other_header.pointer_place != 0
                && other_header.pointer_place >= other_header.used_count)
            || own_header.next_key != other_header.next_key
        {
            return None;
        }
        let other_pointer = other_header.pointer_place;
        // Safety: both arrays have this many used places; a table has a
        // key of 8 bytes and a hash of 4 for each. The array is the
        // caller's own, and each of its used places holds a value.
        unsafe {
            if !own_view.is_list() {
                let (own_keys, other_keys) = (own_view.find_keys(), other_view.find_keys());
                let (own_hashes, other_hashes) = (own_view.find_hashes(), other_view.find_hashes());
                for place_index in 0..used_count {
                    if *own_keys.add(place_index) != *other_keys.add(place_index)
                        || *own_hashes.add(place_index) != *other_hashes.add(place_index)
                    {
                        return None;
                    }
                }
            }
            // The array's own pointer is where the copy's is, wherever
            // `next` and the others left it since.
            (*self.header_address.as_ptr()).pointer_place = other_pointer;
            Some(core::slice::from_raw_parts_mut(
                own_view.find_items(),
                used_count,
            ))
        }
    }

    /// Takes out what was added after the keys of `other_view`, as in
    /// `$row = ['a' => 1]; $row['b'] = 2;` in a loop, when nothing else
    /// uses the array and its first keys are those of `other_view` at the
    /// same places, none of them taken out: it is then a copy of that
    /// array but for its values, in a block with room for what the script
    /// adds next. `false`, with nothing done, for any other array.
    #[inline(never)]
    fn cut_to_places(&mut self, other_view: ArrayView<'_>) -> bool {
        let own_view = self.find_view();
        let (own_header, other_header) = (own_view.find_header(), other_view.find_header());
        let is_table = !own_view.is_list();
        let (used_count, kept_count) = (own_view.count_places(), other_view.count_places());
        if own_header.use_count != 1
            || own_header.room_count > MOST_KEPT_ROOM
            || own_header.element_count != own_header.used_count
            || own_header.collector_marks & WALKED_MARK != 0
            || own_header.block_form != if is_table { TABLE_FORM } else { LIST_FORM }
            || is_table == other_view.is_list()
            || other_view.has_references()
            || other_header.element_count != other_header.used_count
            || other_header.pointer_place != 0
            || kept_count == 0
        {
            return false;
        }
        // Safety: both arrays have more places than `kept_count`, or as
        // many; a table has a key of 8 bytes and a hash of 4 for each. The
        // array is the caller's own: each place above is taken out of the
        // index before its key and its value are let go of, once.
        unsafe {
            if is_table {
                let (own_keys, other_keys) = (own_view.find_keys(), other_view.find_keys());
                let (own_hashes, other_hashes) = (own_view.find_hashes(), other_view.find_hashes());
                for place_index in 0..kept_count {
                    // The hashes of an array written in the script start
                    // from another number.
                    if *own_keys.add(place_index) != *other_keys.add(place_index)
                        || is_text_hash(*own_hashes.add(place_index))
                            != is_text_hash(*other_hashes.add(place_index))
                    {
                        return false;
                    }
                }
            }
            let has_small_index = own_header.room_count == FIRST_ROOM;
            for place_index in kept_count..used_count {
                if is_table {
                    if !has_small_index || !clear_small_place(own_view, place_index) {
                        clear_index_position(own_view, find_index_position(own_view, place_index));
                    }
                    release_key(own_view, place_index);
                }
                let place_item = own_view.find_items().add(place_index);
                if (*place_item).is_block() {
                    drop(place_item.replace(ItemValue::NO_VALUE));
                } else {
                    // It holds no memory: written over as it is.
                    place_item.write(ItemValue::NO_VALUE);
                }
            }
            let array_header = self.header_address.as_ptr();
            (*array_header).used_count = kept_count as u32;
            (*array_header).element_count = kept_count as u32;
            (*array_header).pointer_place = 0;
            (*array_header).next_key = other_header.next_key;
            (*array_header).key_marks = other_header.key_marks;
        }
        true
    }

    /// The element of a string that is no whole number, to change, in a
    /// table nothing else uses: `Some(None)` when the table has no such
    /// key, `None` for any other array.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_own_text(&mut self, key_bytes: &[u8]) -> Option<Option<NonNull<ItemValue>>> {
        // Safety: the header of the array, and a place the search gave.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).use_count != 1 || (*array_header).block_form != TABLE_FORM {
                return None;
            }
            let array_view = self.find_view();
            Some(array_view.find_text_place(key_bytes).map(|place_index| {
                NonNull::new_unchecked(array_view.find_items().add(place_index))
            }))
        }
    }

    /// The element of a string that is no whole number, to write, in a
    /// table nothing else uses, or what [`Self::add_missed_text`] adds
    /// it with when the table has no such key: the key is hashed once and
    /// the index walked once for both. `None` for any other array.
    #[inline(always)]
    pub fn search_own_text(
        &mut self,
        key_bytes: impl SearchedKey,
    ) -> Option<Result<NonNull<ItemValue>, MissedKey>> {
        // Safety: the header of the array, and a place the search gave.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).use_count != 1 || (*array_header).block_form != TABLE_FORM {
                return None;
            }
            let array_view = self.find_view();
            Some(array_view.search_text_place(key_bytes).map(|place_index| {
                NonNull::new_unchecked(array_view.find_items().add(place_index))
            }))
        }
    }

    /// Whether there is a place past those used: a new element makes the
    /// array no larger.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn has_free_place(&self) -> bool {
        let array_header = self.find_view().find_header();
        array_header.used_count < array_header.room_count
    }

    /// Adds the element of a string key [`Self::search_own_text`] did not
    /// find, where there is room for it: its address. The key and the
    /// value back, with nothing done, for a table with no room, which
    /// [`Self::insert_item`] makes.
    ///
    /// # Safety
    /// `missed_key` is what the search of this array gave for the bytes
    /// of `key_text`, and nothing of the array changed since.
    #[inline(always)]
    pub unsafe fn add_missed_text(
        &mut self,
        missed_key: MissedKey,
        key_text: KeyText,
        item_value: ItemValue,
    ) -> Result<NonNull<ItemValue>, (KeyText, ItemValue)> {
        // Safety: the caller's promise: a table of its own, whose index
        // has no place at the position the search stopped at.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let (used_count, room_count) = ((*array_header).used_count, (*array_header).room_count);
            if used_count >= room_count {
                return Err((key_text, item_value));
            }
            forget_last_miss();
            let array_view = self.find_view();
            let place_index = used_count as usize;
            // The read that follows a write finds it at once.
            array_view.write_text_hint(ByteKey::create_key(key_text.find_bytes()), place_index);
            let item_address = array_view.find_items().add(place_index);
            item_value.write_new(item_address);
            *array_view.find_keys().add(place_index) = key_text.into_word();
            *array_view.find_hashes().add(place_index) = missed_key.key_hash;
            write_index_place(
                array_view.find_index_start(),
                room_count,
                missed_key.index_position,
                (missed_key.key_hash, used_count + 1),
            );
            (*array_header).key_marks &= !NUMBER_KEYS_MARK;
            (*array_header).used_count = used_count + 1;
            (*array_header).element_count += 1;
            Ok(NonNull::new_unchecked(item_address))
        }
    }

    /// The place of a key that is there, in an array made the caller's own
    /// (another use of it keeps the old one).
    #[inline(always)]
    pub fn find_own_place(
        &mut self,
        array_key: ArrayKey<'_>,
    ) -> Result<Option<usize>, ArrayFailure> {
        let place_index = self.find_view().find_key_place(array_key);
        if place_index.is_some() {
            self.make_own()?;
        }
        Ok(place_index)
    }

    /// [`ArrayView::find_number_item`], to change, in an array nothing
    /// else uses; the array back when something does, and when it has no
    /// such element.
    #[inline(always)]
    pub fn find_number_item_mut(
        &mut self,
        key_number: i64,
    ) -> Result<&mut ItemValue, &mut ArrayValue> {
        if self.is_unshared()
            && let Some(item_address) = self.find_view().find_number_quickly(key_number)
        {
            // Safety: the array is the caller's own, and the value is one
            // of its own.
            return Ok(unsafe { &mut *item_address.as_ptr() });
        }
        Err(self)
    }

    /// [`ArrayView::find_nearby_number`], to change, in an array nothing
    /// else uses.
    #[inline(always)]
    pub fn find_nearby_number_mut(&mut self, key_number: i64) -> Option<&mut ItemValue> {
        if !self.is_unshared() {
            return None;
        }
        // Safety: the array is the caller's own, and the value is one of
        // its own.
        self.find_view()
            .find_number_nearby(key_number)
            .map(|item_address| unsafe { &mut *item_address.as_ptr() })
    }

    /// [`ArrayView::find_nearby_text`], to change, in an array nothing
    /// else uses.
    #[inline(always)]
    pub fn find_nearby_text_mut(
        &mut self,
        key_hash: u32,
        known_key: u64,
    ) -> Option<&mut ItemValue> {
        if !self.is_unshared() {
            return None;
        }
        // Safety: as [`Self::find_nearby_number_mut`].
        self.find_view()
            .find_text_nearby(key_hash, known_key)
            .map(|item_address| unsafe { &mut *item_address.as_ptr() })
    }

    /// [`ArrayView::find_text_item`], to change, in an array nothing else
    /// uses; the array back as [`Self::find_number_item_mut`] gives it.
    #[inline(always)]
    pub fn find_text_item_mut<'key, KnownText>(
        &mut self,
        key_hash: u32,
        known_key: Option<u64>,
        known_text: (&'key KnownText, fn(&'key KnownText) -> &'key [u8]),
    ) -> Result<&mut ItemValue, &mut ArrayValue> {
        if self.is_unshared()
            && let Some(item_address) = self
                .find_view()
                .find_text_address(key_hash, known_key, known_text)
        {
            // Safety: as [`Self::find_number_item_mut`].
            return Ok(unsafe { &mut *item_address.as_ptr() });
        }
        Err(self)
    }

    /// The value at a place a lookup gave, to change, when nothing else
    /// uses the array: `None` when something does, and past the places.
    #[inline(always)]
    pub fn find_own_item(&mut self, place_index: usize) -> Option<&mut ItemValue> {
        let array_header = self.find_view().find_header();
        if array_header.use_count != 1 || place_index >= array_header.used_count as usize {
            return None;
        }
        // Safety: the array is the caller's own, and the place is used.
        Some(unsafe { (*self.find_view().find_items().add(place_index)).see_through_mut() })
    }

    /// The value at a place [`Self::find_own_place`] or
    /// [`Self::insert_item`] gave, to change.
    #[inline(always)]
    pub fn find_place_mut(&mut self, place_index: usize) -> &mut ItemValue {
        assert!(self.is_unshared() && place_index < self.find_view().count_places());
        // Safety: the array is the caller's own, and the place is used.
        unsafe { (*self.find_view().find_items().add(place_index)).see_through_mut() }
    }

    /// Makes the element at a place [`Self::find_own_place`] or
    /// [`Self::insert_item`] gave a reference, if it is none: one use of
    /// it more. `None` past a memory limit.
    pub fn share_place(&mut self, place_index: usize) -> Option<ReferenceValue> {
        assert!(self.is_unshared());
        self.share_walked_place(place_index)
    }

    /// [`Self::share_place`] in an array a `foreach` by reference walks,
    /// which others may use too: they get the reference with it.
    pub fn share_walked_place(&mut self, place_index: usize) -> Option<ReferenceValue> {
        let array_view = self.find_view();
        assert!(
            array_view.find_header().use_count != UNCOUNTED_USES
                && place_index < array_view.count_places()
        );
        // Safety: the array is no constant, and the place is used: its
        // value goes to the reference, which takes its place.
        unsafe {
            let item_address = self.find_view().find_items().add(place_index);
            if let Some(shared_value) = (*item_address).view_reference() {
                return Some(shared_value.clone());
            }
            let held_value = (*item_address).clone();
            let shared_value = ReferenceValue::create_reference(held_value)?;
            (*item_address).write_over(ItemValue::create_shared(shared_value.clone()));
            self.mark_references();
            Some(shared_value)
        }
    }

    /// The number at a place of the array, whole or not; `None` for any
    /// other value and past the last place.
    #[inline(always)]
    pub fn read_place_number(&self, place_index: usize) -> Option<ItemValue> {
        let array_view = self.find_view();
        if place_index >= array_view.count_places() {
            return None;
        }
        // Safety: the place is one of the array's.
        let held_item = unsafe { &*array_view.find_items().add(place_index) };
        held_item.is_number().then(|| held_item.clone())
    }

    /// The element at a whole number of a list of the caller's own, when it
    /// is a reference: one use of it more.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_shared_element(&self, key_number: i64) -> Option<ReferenceValue> {
        let array_view = self.find_view();
        let array_header = array_view.find_header();
        if array_header.use_count != 1
            || array_header.block_form != LIST_FORM | SHARED_FORM
            || key_number as u64 >= u64::from(array_header.used_count)
        {
            return None;
        }
        // Safety: the place is one of the list's.
        unsafe { &*array_view.find_items().add(key_number as usize) }
            .view_reference()
            .cloned()
    }

    /// The places of an array of the caller's own, to change plain values
    /// in; `None` for one others use.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_unshared_items(&mut self) -> Option<&mut [ItemValue]> {
        let array_view = self.find_view();
        // Safety: nothing else uses the array, which stays borrowed.
        (array_view.find_header().use_count == 1).then(|| unsafe {
            core::slice::from_raw_parts_mut(array_view.find_items(), array_view.count_places())
        })
    }

    /// Puts `new_number` over the number at a place of an array of the
    /// caller's own.
    #[inline(always)]
    pub fn write_place_number(&mut self, place_index: usize, new_number: ItemValue) {
        let array_view = self.find_view();
        assert!(array_view.find_header().use_count == 1 && place_index < array_view.count_places());
        // Safety: the array is the caller's own, and the place is one of
        // its places; a number has nothing to let go of.
        unsafe {
            let item_address = array_view.find_items().add(place_index);
            debug_assert!((*item_address).is_number());
            item_address.write(new_number);
        }
    }

    /// `name(...$list)`: makes those elements references that parameters
    /// `&$name` take (`shared_parameters`, [`SpreadSharing`]), the first at
    /// the call's place `first_position`.
    #[cold]
    #[inline(never)]
    pub fn share_elements(
        &mut self,
        first_position: usize,
        spread_sharing: SpreadSharing<'_>,
    ) -> Result<(), ArrayFailure> {
        let last_position = first_position + self.find_view().count_elements();
        if !(first_position..last_position).any(|position| spread_sharing.is_shared(position)) {
            return Ok(());
        }
        self.make_own()?;
        let mut argument_position = first_position;
        for place_index in 0..self.find_view().count_places() {
            if self.find_view().find_place_value(place_index).is_none() {
                continue;
            }
            // The call fails.
            if self.find_view().find_place_text(place_index).is_some() {
                break;
            }
            if spread_sharing.is_shared(argument_position) {
                self.share_place(place_index)
                    .ok_or(ArrayFailure::MemoryShortage)?;
            }
            argument_position += 1;
        }
        Ok(())
    }

    /// Adds the elements of another array to a call's values: its
    /// references too, and those nothing else uses.
    #[cold]
    #[inline(never)]
    pub fn add_arguments(&mut self, other_view: ArrayView<'_>) -> Result<(), ArrayFailure> {
        // The call fails.
        if other_view.has_text_keys() {
            return self.add_spread(other_view, 0);
        }
        self.make_own()?;
        for place_index in 0..other_view.count_places() {
            let Some(item_value) = other_view.find_place_element(place_index) else {
                continue;
            };
            let own_place = self.open_next_place()?;
            match item_value.view_reference() {
                Some(shared_value) => self.write_reference(own_place, shared_value.clone()),
                None => self
                    .find_place_mut(own_place)
                    .write_over(item_value.clone()),
            }
        }
        Ok(())
    }

    /// The values of a call, as what it calls gets them, in a plain list:
    /// references for parameters `&$name` alone, where the array has them.
    /// `give_warning` is told of each other value of such a parameter, by
    /// its place. An array with strings for keys, which no call takes, is
    /// given back. `None` past a memory limit.
    #[cold]
    #[inline(never)]
    pub fn settle_arguments(
        &self,
        spread_sharing: SpreadSharing<'_>,
        mut give_warning: impl FnMut(usize),
    ) -> Option<ArrayValue> {
        let array_view = self.find_view();
        if array_view.has_text_keys() {
            return Some(self.clone());
        }
        let mut next_place = 0;
        ArrayValue::create_list(array_view.count_elements(), |argument_position| {
            // Can't fail: the array has that many elements.
            let place_index = array_view
                .find_next_place(next_place)
                .expect("one more element");
            next_place = place_index + 1;
            // Safety: the place is one of the array's, just found.
            let held_item = unsafe { &*array_view.find_items().add(place_index) };
            let is_shared = spread_sharing.is_shared(argument_position);
            let is_given = is_shared && held_item.is_reference() && !spread_sharing.gives_values();
            if is_shared && !is_given && spread_sharing.gives_warnings() {
                give_warning(argument_position);
            }
            if is_given {
                held_item.clone()
            } else {
                held_item.see_through().clone()
            }
        })
    }

    /// Looks at whether a list [`Self::create_list`] made has references.
    pub fn note_references(&mut self) {
        let array_view = self.find_view();
        // Safety: every place of such a list has its value, and the list is
        // the caller's own.
        unsafe {
            let has_reference = (0..array_view.count_places())
                .any(|place_index| (*array_view.find_items().add(place_index)).is_reference());
            if has_reference {
                self.write_shared_form(true);
            }
        }
    }

    /// Puts a reference at a place [`Self::share_place`] is for, in the
    /// place of what it had.
    pub fn write_reference(&mut self, place_index: usize, shared_value: ReferenceValue) {
        assert!(self.is_unshared() && place_index < self.find_view().count_places());
        self.mark_references();
        // Safety: the array is the caller's own, and the place is used.
        unsafe {
            (*self.find_view().find_items().add(place_index))
                .write_over(ItemValue::create_shared(shared_value));
        }
    }

    /// Makes the element at a place a value like any other again, when it
    /// is a reference nothing else uses. The caller's own array.
    pub fn settle_place(&mut self, place_index: usize) {
        if !self.is_unshared() || place_index >= self.find_view().count_places() {
            return;
        }
        // Safety: the array is the caller's own, and the place is used;
        // its value is taken once, for the one put there.
        unsafe {
            let item_address = self.find_view().find_items().add(place_index);
            if !(*item_address).is_reference() {
                return;
            }
            item_address.write(item_address.read().settle_reference());
            let array_header = self.header_address.as_ptr();
            if !(*item_address).is_reference() && (*array_header).collector_marks & SOLE_MARK != 0 {
                (*array_header).collector_marks &= !SOLE_MARK;
                (*array_header).block_form &= !SHARED_FORM;
            }
        }
    }

    /// Makes every reference nothing else uses a value like any other
    /// again, in an array of the caller's own: a plain array again, when
    /// none is left.
    pub fn settle_references(&mut self) {
        if !self.find_view().has_references() || !self.is_unshared() {
            return;
        }
        // Safety: as in [`Self::settle_place`].
        unsafe {
            let mut has_reference = false;
            for place_index in 0..self.find_view().count_places() {
                let item_address = self.find_view().find_items().add(place_index);
                if (*item_address).is_reference() {
                    item_address.write(item_address.read().settle_reference());
                    has_reference |= (*item_address).is_reference();
                }
            }
            self.write_shared_form(has_reference);
        }
    }

    /// Before the array of the caller gets one more reference.
    pub fn mark_references(&mut self) {
        // Safety: the header of an array of the caller's own.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).block_form & SHARED_FORM == 0 {
                (*array_header).block_form |= SHARED_FORM;
                (*array_header).collector_marks |= SOLE_MARK;
            } else {
                (*array_header).collector_marks &= !SOLE_MARK;
            }
        }
    }

    /// Says whether an array of the caller's own has references, once
    /// they were looked at.
    ///
    /// # Safety
    /// It has none when `has_reference` says so.
    unsafe fn write_shared_form(&mut self, has_reference: bool) {
        // Safety: the header of an array of the caller's own.
        unsafe {
            let array_header = self.header_address.as_ptr();
            (*array_header).collector_marks &= !SOLE_MARK;
            if has_reference {
                (*array_header).block_form |= SHARED_FORM;
            } else {
                (*array_header).block_form &= !SHARED_FORM;
            }
        }
    }

    /// Makes an array another use of which has its pointer past the end one
    /// of its own, with the pointer at the start again: PHP's copy.
    #[inline(always)]
    pub fn leave_end(&mut self) -> Result<(), ArrayFailure> {
        let array_header = self.find_view().find_header();
        // At the first element in almost every array, and in each that has
        // no element: one test.
        if array_header.pointer_place == 0 || array_header.pointer_place < array_header.used_count {
            return Ok(());
        }
        self.make_own()
    }

    /// `current`, `next` and the others where they are quick
    /// ([`ArrayView::find_moved_place`]): the place the pointer is at
    /// then, moved there. `None`, with nothing done, for any other array,
    /// which [`Self::move_pointer`] is for.
    #[inline(always)]
    pub fn move_pointer_quickly(&mut self, pointer_use: PointerUse) -> Option<usize> {
        let new_place = self.find_view().find_moved_place(pointer_use)?;
        self.set_pointer_place(new_place);
        Some(new_place)
    }

    /// Puts the array's own pointer at a place [`ArrayView::find_moved_place`]
    /// gave for it.
    #[inline(always)]
    pub fn set_pointer_place(&mut self, new_place: usize) {
        // Safety: the header of an array, written only when the pointer
        // moves, which is found for an array of the caller's own alone.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).pointer_place != new_place as u32 {
                (*array_header).pointer_place = new_place as u32;
            }
        }
    }

    /// Moves the array's own pointer (`next`, `prev`, `reset`, `end`), in an
    /// array made the caller's own when it has to change.
    pub fn move_pointer(&mut self, pointer_use: PointerUse) -> Result<(), ArrayFailure> {
        let array_view = self.find_view();
        let used_count = array_view.count_places();
        if array_view.count_elements() == 0 {
            return Ok(());
        }
        let old_place = array_view.find_header().pointer_place as usize;
        // PHP copies a shared array first, and a copy starts again.
        let start_place = if old_place >= used_count && !self.is_unshared() {
            0
        } else {
            old_place
        };
        let find_last_place = |end_place: usize| {
            (0..end_place)
                .rev()
                .find(|&place_index| array_view.find_place_value(place_index).is_some())
        };
        let found_place = match pointer_use {
            PointerUse::MoveNext => array_view
                .find_next_place(start_place)
                .and_then(|item_place| array_view.find_next_place(item_place + 1)),
            PointerUse::MovePrevious => array_view
                .find_next_place(start_place)
                .and_then(find_last_place),
            PointerUse::MoveFirst => array_view.find_next_place(0),
            PointerUse::MoveLast => find_last_place(used_count),
            PointerUse::ReadValue | PointerUse::ReadPosition | PointerUse::ReadKey => return Ok(()),
        };
        // Past the end, `next` and `prev` leave the pointer where it is, as
        // PHP does: it may be farther than the end ([`find_closed_end`]).
        if start_place >= used_count && found_place.is_none() {
            return Ok(());
        }
        let new_place = found_place.unwrap_or(used_count);
        // A copy that started again and came to its end is a copy still:
        // the array it was made of may get more elements.
        if new_place != old_place || start_place != old_place {
            self.make_own()?;
            // Safety: the header of the caller's own array.
            unsafe { (*self.header_address.as_ptr()).pointer_place = new_place as u32 };
        }
        Ok(())
    }

    /// `$list[] = <item>`.
    #[inline(always)]
    pub fn append_item(&mut self, item_value: ItemValue) -> Result<(), ArrayFailure> {
        match self.append_quickly(item_value) {
            None => Ok(()),
            Some(item_value) => self.append_slowly(item_value).map(|_| ()),
        }
    }

    /// `$list[] = <item>` where there is room for it in a list of the
    /// caller's own; the item back otherwise.
    #[inline(always)]
    pub fn append_quickly(&mut self, item_value: ItemValue) -> Option<ItemValue> {
        // Safety: the header of the caller's array; the place after the
        // last one is in its room.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let used_count = (*array_header).used_count;
            if (*array_header).use_count == 1
                && (*array_header).block_form == LIST_FORM
                && used_count < (*array_header).room_count
                // A list whose last elements were taken off may have another.
                && (*array_header).next_key & NEXT_KEY_BITS == i64::from(used_count)
            {
                item_value.write_new(self.find_view().find_items().add(used_count as usize));
                (*array_header).used_count = used_count + 1;
                (*array_header).element_count += 1;
                (*array_header).next_key = i64::from(used_count) + 1;
                return None;
            }
        }
        Some(item_value)
    }

    /// `$list[] = <number>` for whole numbers that go up by one from
    /// `first_number`: as many as asked for, as the list has room for and
    /// as are whole numbers, in a list of the caller's own. How many were
    /// added: 0 for any other array.
    #[inline(never)]
    pub fn append_number_run(&mut self, first_number: i64, wanted_count: usize) -> usize {
        // Safety: the header of the caller's array; the places written
        // are after its last one and in its room.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let used_count = (*array_header).used_count;
            if (*array_header).use_count != 1
                || (*array_header).block_form != LIST_FORM
                || (*array_header).next_key & NEXT_KEY_BITS != i64::from(used_count)
            {
                return 0;
            }
            // The numbers up to the largest one, and no further.
            let most_count = usize::try_from(i64::MAX.saturating_sub(first_number))
                .unwrap_or(usize::MAX)
                .saturating_add(1);
            let free_count = ((*array_header).room_count - used_count) as usize;
            let added_count = wanted_count.min(free_count).min(most_count);
            let item_start = self.find_view().find_items().add(used_count as usize);
            write_number_run(item_start, added_count, first_number, 1);
            // At most the room of an array, which a `u32` counts.
            let new_count = used_count + added_count as u32;
            (*array_header).used_count = new_count;
            (*array_header).element_count += added_count as u32;
            if added_count != 0 {
                (*array_header).next_key = i64::from(new_count);
            }
            added_count
        }
    }

    /// A list with no element and the first room, whose next key is 0:
    /// what [`Self::make_next_room`] makes of the empty array. The block
    /// is a kept one when there is one. `None` past a memory limit.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn create_list_room() -> Option<ArrayValue> {
        let kept_header =
            swap_kept_block(KEPT_LIST_PLACE, core::ptr::null_mut()) as *mut ArrayHeader;
        let new_array = if kept_header.is_null() {
            ArrayValue::create_first_room(false)?
        } else {
            ArrayValue {
                // Safety: the place kept it, and keeps it no more.
                header_address: unsafe { NonNull::new_unchecked(kept_header) },
            }
        };
        // Safety: the header of a list of ours, of the first room,
        // which holds no value.
        unsafe {
            new_array.header_address.as_ptr().write(ArrayHeader {
                use_count: 1,
                block_kind: ARRAY_KIND,
                block_form: LIST_FORM,
                key_marks: 0,
                collector_marks: 0,
                element_count: 0,
                used_count: 0,
                room_count: FIRST_ROOM,
                pointer_place: 0,
                next_key: 0,
            });
        }
        Some(new_array)
    }

    /// Makes this an array of its own with room for `$list[] = ...`, if it is
    /// a list whose next key is its next place: `false` for any other, and
    /// past a memory limit.
    #[allow(dead_code)]
    pub fn make_next_room(&mut self) -> bool {
        let array_header = self.find_view().find_header();
        let used_count = array_header.used_count;
        let next_key = array_header.next_key;
        if array_header.block_form != LIST_FORM
            || (next_key != i64::from(used_count) && (next_key != NO_NEXT_KEY || used_count != 0))
        {
            return false;
        }
        if array_header.room_count == 0 {
            let Some(new_array) = ArrayValue::create_list_room() else {
                return false;
            };
            *self = new_array;
            return true;
        }
        if self
            .open_list_place(ArrayKey::WholeNumber(i64::from(used_count)))
            .ok()
            .flatten()
            .is_none()
        {
            return false;
        }
        // Safety: the header of an array of its own.
        unsafe { (*self.header_address.as_ptr()).next_key = i64::from(used_count) };
        true
    }

    /// `$list[][...] = ...`: a new element, `null`, to write.
    pub fn open_next_item(&mut self) -> Result<&mut ItemValue, ArrayFailure> {
        let place_index = self.open_next_place()?;
        // Safety: the place was just written.
        Ok(unsafe { &mut *self.find_view().find_items().add(place_index) })
    }

    /// [`Self::open_next_item`]'s place.
    pub fn open_next_place(&mut self) -> Result<usize, ArrayFailure> {
        self.append_slowly(ItemValue::NULL_VALUE)
    }

    /// A list of `value_count` values, each from `give_value` by its place;
    /// `None` past a memory limit.
    #[inline(always)]
    pub fn create_list(
        value_count: usize,
        mut give_value: impl FnMut(usize) -> ItemValue,
    ) -> Option<ArrayValue> {
        if value_count == 0 {
            return Some(ArrayValue::create_empty());
        }
        let array_value = ArrayValue::create_with_room(false, value_count)?;
        // Safety: a list of ours, with room for them all; it has a place
        // only once its value is written.
        unsafe {
            let item_start = array_value.find_view().find_items();
            for place_index in 0..value_count {
                item_start.add(place_index).write(give_value(place_index));
            }
            let array_header = array_value.header_address.as_ptr();
            (*array_header).used_count = value_count as u32;
            (*array_header).element_count = value_count as u32;
            (*array_header).next_key = value_count as i64;
        }
        Some(array_value)
    }

    /// A list with room for `room_count` values, of those `give_value`
    /// gives until it gives none, `room_count` at most. Its next key is
    /// its next place, also with no value (`ZEND_HASH_FILL_PACKED`).
    /// `None` past a memory limit.
    #[cfg_attr(nphp_borrows_lists, inline(never))]
    #[cfg_attr(not(nphp_borrows_lists), inline(always))]
    pub fn fill_list(
        room_count: usize,
        mut give_value: impl FnMut() -> Option<ItemValue>,
    ) -> Option<ArrayValue> {
        let array_value = if room_count == 0 {
            ArrayValue::create_first_room(false)?
        } else {
            ArrayValue::create_given(false, room_count)?
        };
        let mut used_count = 0;
        // Safety: a list of ours, with room for as many places; it has them
        // only once all are written.
        unsafe {
            let item_start = array_value.find_view().find_items();
            while used_count < room_count {
                let Some(item_value) = give_value() else {
                    break;
                };
                item_start.add(used_count).write(item_value);
                used_count += 1;
            }
            let array_header = array_value.header_address.as_ptr();
            (*array_header).used_count = used_count as u32;
            (*array_header).element_count = used_count as u32;
            (*array_header).next_key = used_count as i64;
        }
        Some(array_value)
    }

    /// A list of the values of another array's places, one at least, each
    /// with a value; `None` past a memory limit.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn copy_items(place_items: &[ItemValue]) -> Option<ArrayValue> {
        if has_block_items(place_items) {
            let mut list_filler = ListFiller::create_filler(place_items.len())?;
            for item_value in place_items {
                // Safety: as many as the list was made for.
                unsafe { list_filler.add_item(item_value.clone()) };
            }
            return Some(list_filler.finish_list());
        }
        let array_value = ArrayValue::create_given(false, place_items.len())?;
        // Safety: a list of ours with room for them; a value with no block
        // of its own is its bytes.
        unsafe {
            copy_item_bytes(place_items, array_value.find_view().find_items());
            let array_header = array_value.header_address.as_ptr();
            (*array_header).used_count = place_items.len() as u32;
            (*array_header).element_count = place_items.len() as u32;
            (*array_header).next_key = place_items.len() as i64;
        }
        Some(array_value)
    }

    /// `[..., ...$other]`: the elements of another array, those with whole
    /// numbers for keys after the last one, the others at their keys.
    /// `later_count`: how many elements are written after it.
    pub fn add_spread(
        &mut self,
        other_view: ArrayView<'_>,
        later_count: usize,
    ) -> Result<(), ArrayFailure> {
        let other_count = other_view.count_elements();
        if other_count == 0 {
            return Ok(());
        }
        let own_header = self.find_view().find_header();
        let is_new = own_header.used_count == 0 && own_header.next_key == NO_NEXT_KEY;
        if is_new && other_view.is_renumbered() {
            return self.take_spread(other_view, later_count);
        }
        let used_count = own_header.used_count;
        if own_header.block_form == LIST_FORM
            && (is_new || own_header.next_key == i64::from(used_count))
            && !other_view.has_text_keys()
        {
            self.reserve_list(used_count as usize + other_count + later_count)?;
            // Safety: the header and the places of a list of its own, with
            // room for them; each value is one use more.
            unsafe {
                let mut next_item = self.find_view().find_items().add(used_count as usize);
                for place_index in 0..other_view.count_places() {
                    if let Some(item_value) = other_view.find_place_element(place_index) {
                        next_item.write(item_value.copy_item());
                        next_item = next_item.add(1);
                    }
                }
                let array_header = self.header_address.as_ptr();
                let new_count = used_count + other_count as u32;
                (*array_header).used_count = new_count;
                (*array_header).element_count += other_count as u32;
                (*array_header).next_key = i64::from(new_count);
                if other_view.has_references() {
                    self.write_shared_form(true);
                }
            }
            return Ok(());
        }
        self.add_each(other_view)
    }

    /// The elements of [`Self::add_spread`], one by one.
    fn add_each(&mut self, other_view: ArrayView<'_>) -> Result<(), ArrayFailure> {
        // The hashes of an array written in the script are of another seed.
        // Code from `eval` in a compiled program works them out: its size
        // counts for every program that has it.
        let has_hashes =
            cfg!(not(nphp_borrows_lists)) && other_view.find_header().block_form == TABLE_FORM;
        if has_hashes {
            other_view.find_index();
        }
        for place_index in 0..other_view.count_places() {
            let Some(item_value) = other_view.find_place_element(place_index) else {
                continue;
            };
            // A reference this array has is replaced, not written through.
            if item_value.is_reference() || self.find_view().has_references() {
                self.add_reference(other_view, place_index)?;
                continue;
            }
            let Some(key_text) = other_view.find_place_text(place_index) else {
                self.append_item(item_value.clone())?;
                continue;
            };
            let array_key = other_view.find_place_key(place_index);
            if !has_hashes || self.find_view().find_header().block_form != TABLE_FORM {
                self.set_item(array_key, || Some(key_text.clone()), item_value.clone())?;
                continue;
            }
            // Safety: a place that is used of a table, which has its hash
            // and its key's word.
            let (key_hash, key_word) = unsafe {
                (
                    *other_view.find_hashes().add(place_index),
                    *other_view.find_keys().add(place_index),
                )
            };
            let is_same_text = |held_text: &KeyText| held_text.read_word() == key_word;
            let found_place = self
                .find_view()
                .find_known_place(key_hash, is_same_text, || key_text.find_bytes());
            match found_place {
                Some(found_place) => self.replace_item(found_place, item_value.clone())?,
                None => {
                    self.insert_hashed(
                        array_key,
                        Some(key_text.clone()),
                        item_value.clone(),
                        Some(key_hash),
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Adds, or writes over, the element of [`Self::add_each`] or
    /// [`Self::add_missing`] that is a reference, or goes to an array that
    /// may have some: the same reference, when something else uses it.
    #[cold]
    #[inline(never)]
    fn add_reference(
        &mut self,
        other_view: ArrayView<'_>,
        place_index: usize,
    ) -> Result<(), ArrayFailure> {
        let Some(item_value) = other_view.find_place_element(place_index) else {
            return Ok(());
        };
        let own_place = match other_view.find_place_text(place_index) {
            None => self.append_slowly(ItemValue::NULL_VALUE)?,
            Some(key_text) => {
                let array_key = other_view.find_place_key(place_index);
                match self.find_own_place(array_key)? {
                    Some(own_place) => own_place,
                    None => {
                        self.insert_item(array_key, Some(key_text.clone()), ItemValue::NULL_VALUE)?
                    }
                }
            }
        };
        self.write_element(own_place, item_value.copy_item());
        Ok(())
    }

    /// Puts an element at a place, in the place of the one it had: a
    /// reference stays one.
    fn write_element(&mut self, place_index: usize, item_value: ItemValue) {
        match item_value.take_reference() {
            Ok(shared_value) => self.write_reference(place_index, shared_value),
            Err(item_value) => {
                assert!(self.is_unshared() && place_index < self.find_view().count_places());
                // Safety: the array is the caller's own, and the place is
                // used.
                unsafe {
                    (*self.find_view().find_items().add(place_index)).write_over(item_value);
                }
            }
        }
    }

    /// The first elements of an array being made: another one's, whose keys
    /// stay. Alone, it is that array, once more.
    fn take_spread(
        &mut self,
        other_view: ArrayView<'_>,
        later_count: usize,
    ) -> Result<(), ArrayFailure> {
        let mut new_array = other_view.share_array();
        if later_count != 0 {
            let room_count = other_view.count_places() + later_count;
            if room_count as u64 > MOST_ROOM {
                return Err(ArrayFailure::MemoryShortage);
            }
            if other_view.is_written() {
                new_array.rebuild_block(true, room_count as u32)?;
            } else {
                new_array.copy_block(room_count as u32)?;
            }
        }
        *self = new_array;
        Ok(())
    }

    /// Makes this list one of its own with room for this many values.
    fn reserve_list(&mut self, wanted_room: usize) -> Result<(), ArrayFailure> {
        let own_header = self.find_view().find_header();
        let is_unshared = self.is_unshared();
        if is_unshared && own_header.room_count as usize >= wanted_room {
            return Ok(());
        }
        if own_header.used_count == 0 {
            *self = ArrayValue::create_with_room(false, wanted_room)
                .ok_or(ArrayFailure::MemoryShortage)?;
            return Ok(());
        }
        if wanted_room as u64 > MOST_ROOM {
            return Err(ArrayFailure::MemoryShortage);
        }
        if is_unshared {
            self.resize_list(wanted_room as u32)
        } else {
            self.copy_block(wanted_room as u32)
        }
    }

    /// Writes an element, new or not.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub fn set_item(
        &mut self,
        array_key: ArrayKey<'_>,
        create_text: impl FnOnce() -> Option<KeyText>,
        item_value: ItemValue,
    ) -> Result<(), ArrayFailure> {
        // A string in a table nothing else uses: hashed once, and the
        // index walked once, whether the element is there or not.
        if let ArrayKey::TextKey(key_bytes) = array_key
            && let Some(found_item) = self.search_own_text(ByteKey::create_key(key_bytes))
        {
            let missed_key = match found_item {
                Ok(item_address) => {
                    // Safety: the element of an array of the caller's own.
                    unsafe { (*item_address.as_ptr()).write_over(item_value) };
                    return Ok(());
                }
                Err(missed_key) => missed_key,
            };
            let key_text = create_text().ok_or(ArrayFailure::MemoryShortage)?;
            // Safety: what the search just gave, of this array, with
            // nothing of it changed since.
            return match unsafe { self.add_missed_text(missed_key, key_text, item_value) } {
                Ok(_) => Ok(()),
                Err((key_text, item_value)) => self
                    .insert_item(array_key, Some(key_text), item_value)
                    .map(|_| ()),
            };
        }
        if let Some(place_index) = self.find_view().find_key_place(array_key) {
            return self.replace_item(place_index, item_value);
        }
        let key_text = match array_key {
            ArrayKey::TextKey(_) => create_text(),
            ArrayKey::WholeNumber(_) => None,
        };
        self.insert_item(array_key, key_text, item_value)
            .map(|_| ())
    }

    /// [`Self::set_item`] in a compiled program's runtime, where the
    /// search and the writing of a string key are functions of their own
    /// ([`Self::write_own_text`], [`Self::add_own_text`]): in every
    /// caller's own code they made a program that carries `eval` or
    /// `include` 18 KB larger, memory it holds while it runs.
    #[cfg(nphp_runtime)]
    #[inline(always)]
    pub fn set_item(
        &mut self,
        array_key: ArrayKey<'_>,
        create_text: impl FnOnce() -> Option<KeyText>,
        item_value: ItemValue,
    ) -> Result<(), ArrayFailure> {
        let item_value = match array_key {
            ArrayKey::TextKey(key_bytes) => match self.write_own_text(key_bytes, item_value) {
                Ok(()) => return Ok(()),
                Err((Some(missed_key), item_value)) => {
                    let key_text = create_text().ok_or(ArrayFailure::MemoryShortage)?;
                    // Safety: what the search just gave, of this array,
                    // with nothing of it changed since.
                    return unsafe {
                        self.add_own_text(array_key, missed_key, key_text, item_value)
                    };
                }
                Err((None, item_value)) => item_value,
            },
            ArrayKey::WholeNumber(_) => item_value,
        };
        if let Some(place_index) = self.find_view().find_key_place(array_key) {
            return self.replace_item(place_index, item_value);
        }
        let key_text = match array_key {
            ArrayKey::TextKey(_) => create_text(),
            ArrayKey::WholeNumber(_) => None,
        };
        self.insert_item(array_key, key_text, item_value)
            .map(|_| ())
    }

    /// Writes over the element of a string key in a table nothing else
    /// uses ([`Self::search_own_text`]). The value back when it is not
    /// written: with what the search knows of the key when the table has
    /// no such key, with `None` for any other array.
    #[cfg(nphp_runtime)]
    #[inline(never)]
    fn write_own_text(
        &mut self,
        key_bytes: &[u8],
        item_value: ItemValue,
    ) -> Result<(), (Option<MissedKey>, ItemValue)> {
        match self.search_own_text(ByteKey::create_key(key_bytes)) {
            Some(Ok(item_address)) => {
                // Safety: the element of an array of the caller's own.
                unsafe { (*item_address.as_ptr()).write_over(item_value) };
                Ok(())
            }
            Some(Err(missed_key)) => Err((Some(missed_key), item_value)),
            None => Err((None, item_value)),
        }
    }

    /// Adds the element of a string key [`Self::write_own_text`] did not
    /// find: where the table has room for it, or with more room made.
    ///
    /// # Safety
    /// As [`Self::add_missed_text`].
    #[cfg(nphp_runtime)]
    #[inline(never)]
    unsafe fn add_own_text(
        &mut self,
        array_key: ArrayKey<'_>,
        missed_key: MissedKey,
        key_text: KeyText,
        item_value: ItemValue,
    ) -> Result<(), ArrayFailure> {
        // Safety: the caller's promise.
        match unsafe { self.add_missed_text(missed_key, key_text, item_value) } {
            Ok(_) => Ok(()),
            Err((key_text, item_value)) => self
                .insert_item(array_key, Some(key_text), item_value)
                .map(|_| ()),
        }
    }

    /// Writes over the element at a place that has one.
    #[inline(always)]
    pub fn replace_item(
        &mut self,
        place_index: usize,
        item_value: ItemValue,
    ) -> Result<(), ArrayFailure> {
        self.make_own()?;
        // The old value is let go of once the new one is in its place: it
        // may be the last use of a value that holds this one.
        self.find_place_mut(place_index).write_over(item_value);
        Ok(())
    }

    /// `$array[<whole number>] = <value>` in a table nothing else uses,
    /// over the element or, where there is room, as a new one: the key is
    /// hashed once and the index walked once, which
    /// [`Self::insert_item`] after a search does twice. The value back,
    /// with nothing done, for any other array and for a table with no
    /// room.
    #[inline(never)]
    pub fn store_number_item(
        &mut self,
        key_number: i64,
        item_value: ItemValue,
    ) -> Result<(), ItemValue> {
        match self.open_number_place(key_number) {
            // Safety: the element of an array of the caller's own.
            Some(item_address) => unsafe { (*item_address.as_ptr()).write_over(item_value) },
            None => return Err(item_value),
        }
        Ok(())
    }

    /// The element with a whole number as its key in a table nothing
    /// else uses, to write: the one it has, or a new one, `null`, where
    /// there is room. `None`, with nothing done, for any other array and
    /// for a table with no room.
    #[allow(dead_code)]
    #[inline(never)]
    pub fn open_number_item(&mut self, key_number: i64) -> Option<NonNull<ItemValue>> {
        self.open_number_place(key_number)
    }

    /// [`Self::open_number_item`], in the code of its caller: what a
    /// small table needs is done here, with few registers, and the walk
    /// of the index is [`Self::open_hashed_number`]'s.
    #[inline(always)]
    fn open_number_place(&mut self, key_number: i64) -> Option<NonNull<ItemValue>> {
        // Safety: a table of the caller's own; its keys, hashes and index
        // are after its values, and a table that uses no place has
        // nothing in its index.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).use_count != 1 || (*array_header).block_form != TABLE_FORM {
                return None;
            }
            let array_view = self.find_view();
            if (*array_header).used_count == 0 && (*array_header).room_count == FIRST_ROOM {
                // Its first place: nothing to look for, and the index
                // place is free.
                const _: () = assert!(find_index_count(FIRST_ROOM) == 8);
                let key_hash = hash_array_key(find_hash_seed(), ArrayKey::WholeNumber(key_number));
                let item_address = array_view.find_items();
                item_address.write(ItemValue::NULL_VALUE);
                *array_view.find_keys() = key_number as u64;
                *array_view.find_hashes() = key_hash;
                *array_view.find_index_start().add((key_hash & 7) as usize) = 1;
                forget_last_miss();
                // Its only key is this whole number.
                (*array_header).key_marks = NUMBER_KEYS_MARK;
                (*array_header).used_count = 1;
                (*array_header).element_count += 1;
                if key_number >= (*array_header).next_key {
                    (*array_header).next_key = key_number.saturating_add(1);
                }
                array_view
                    .find_place_hint(key_number)
                    .store(0, Ordering::Relaxed);
                return Some(NonNull::new_unchecked(item_address));
            }
            // In a table of a few places the key is found, when it is
            // there, with no hash.
            if let Some(Some(place_index)) = array_view.scan_number_place(key_number) {
                array_view
                    .find_place_hint(key_number)
                    .store(place_index as u16, Ordering::Relaxed);
                return Some(NonNull::new_unchecked(
                    array_view.find_items().add(place_index),
                ));
            }
            self.open_hashed_number(key_number)
        }
    }

    /// [`Self::open_number_place`] by the key's hash: the element it
    /// has, or a new one where there is room.
    ///
    /// # Safety
    /// The array is a table nothing else uses.
    #[inline(never)]
    unsafe fn open_hashed_number(&mut self, key_number: i64) -> Option<NonNull<ItemValue>> {
        // Safety: the caller's promise; the mask keeps a position in the
        // index, and an index place is 0 or one more than a used place.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let array_view = self.find_view();
            if !array_view.uses_place_hints() {
                let recent_place = array_view.read_recent_place(key_number as u64);
                if array_view.has_number_key(recent_place, key_number) {
                    return Some(NonNull::new_unchecked(
                        array_view.find_items().add(recent_place),
                    ));
                }
            }
            let key_hash = hash_array_key(find_hash_seed(), ArrayKey::WholeNumber(key_number));
            let room_count = (*array_header).room_count;
            // The walk makes the index when there is none yet.
            let index_start = array_view.find_index_start();
            let (index_position, found_place) = array_view.walk_index(key_hash, |key_place| {
                // Safety: the place of a key.
                *key_place == key_number as u64
            });
            if let Some(place_index) = found_place {
                array_view.write_place_hint(key_number, place_index);
                return Some(NonNull::new_unchecked(
                    array_view.find_items().add(place_index),
                ));
            }
            let used_count = (*array_header).used_count;
            if used_count >= room_count {
                return None;
            }
            let place_index = used_count as usize;
            let item_address = array_view.find_items().add(place_index);
            item_address.write(ItemValue::NULL_VALUE);
            *array_view.find_keys().add(place_index) = key_number as u64;
            *array_view.find_hashes().add(place_index) = key_hash;
            forget_last_miss();
            write_index_place(
                index_start,
                room_count,
                index_position,
                (key_hash, used_count + 1),
            );
            (*array_header).key_marks &= !TEXT_KEYS_MARK;
            (*array_header).used_count = used_count + 1;
            (*array_header).element_count += 1;
            if key_number >= (*array_header).next_key {
                (*array_header).next_key = key_number.saturating_add(1);
            }
            // The read that follows a write finds it at once.
            array_view.write_place_hint(key_number, place_index);
            Some(NonNull::new_unchecked(item_address))
        }
    }

    /// `unset($array[<whole number>])` in a table nothing else uses, as
    /// [`Self::remove_item`] does it, the index walked once. `false`,
    /// with nothing done, for any other array.
    #[inline(never)]
    pub fn remove_number_item(&mut self, key_number: i64) -> bool {
        // Safety: as [`Self::store_number_item`].
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).use_count != 1 || (*array_header).block_form != TABLE_FORM {
                return false;
            }
            let array_view = self.find_view();
            if (*array_header).used_count == 1 && (*array_header).room_count == FIRST_ROOM {
                // The table's only place: with it every place is free
                // again, and the index has nothing.
                if array_view.has_number_key(0, key_number) {
                    const _: () = assert!(find_index_size(FIRST_ROOM) == 8);
                    (*array_header).element_count = 0;
                    (*array_header).used_count = 0;
                    (*array_header).pointer_place = 0;
                    (array_view.find_index_start() as *mut u64).write_unaligned(0);
                    // The key missed last may have stood after this one.
                    forget_last_miss();
                    drop(array_view.find_items().replace(ItemValue::NO_VALUE));
                }
                return true;
            }
            self.remove_hashed_number(key_number);
            true
        }
    }

    /// [`Self::remove_number_item`] for a table that uses more than one
    /// place.
    ///
    /// # Safety
    /// The array is a table nothing else uses.
    #[inline(never)]
    unsafe fn remove_hashed_number(&mut self, key_number: i64) {
        // Safety: as [`Self::store_number_item`].
        unsafe {
            let array_header = self.header_address.as_ptr();
            let array_view = self.find_view();
            if (*array_header).key_marks & TEXT_KEYS_MARK != 0 {
                return;
            }
            // In a table of a few places the key is found with no hash:
            // the one its place has says where the index has it.
            let (index_position, place_index) = match array_view.scan_number_place(key_number) {
                Some(None) => return,
                Some(Some(place_index)) => {
                    (find_index_position(array_view, place_index), place_index)
                }
                None => {
                    let key_hash =
                        hash_array_key(find_hash_seed(), ArrayKey::WholeNumber(key_number));
                    let (index_position, found_place) =
                        array_view.walk_index(key_hash, |key_place| {
                            // Safety: the place of a key.
                            *key_place == key_number as u64
                        });
                    let Some(place_index) = found_place else {
                        return;
                    };
                    (index_position, place_index)
                }
            };
            (*array_header).element_count -= 1;
            clear_index_position(array_view, index_position);
            let old_item = array_view
                .find_items()
                .add(place_index)
                .replace(ItemValue::NO_VALUE);
            // The last places are free again, as in [`Self::remove_item`].
            if place_index as u32 + 1 == (*array_header).used_count
                || (*array_header).element_count == 0
            {
                free_last_places(array_view);
            }
            drop(old_item);
        }
    }

    /// `unset($array[<string>])` for a string that is no whole number, in
    /// a table nothing else uses: the key is hashed once and the index
    /// walked once, which [`Self::remove_item`] after its search does
    /// twice. `false`, with nothing done, for any other array.
    #[inline(always)]
    pub fn remove_text_item(&mut self, key_bytes: impl SearchedKey) -> bool {
        // Safety: as [`Self::store_number_item`]; a place the index has
        // has its key, a string's by its hash.
        unsafe {
            let array_header = self.header_address.as_ptr();
            if (*array_header).use_count != 1 || (*array_header).block_form != TABLE_FORM {
                return false;
            }
            if (*array_header).element_count == 0
                || (*array_header).key_marks & NUMBER_KEYS_MARK != 0
            {
                return true;
            }
            let array_view = self.find_view();
            // Where the key was last found, in a small table: its hash is
            // near, and none is worked out.
            let hinted_place = if array_view.uses_text_hints() {
                array_view.find_text_hint(key_bytes).load(Ordering::Relaxed) as usize
            } else {
                usize::MAX
            };
            let (key_hash, index_position, place_index) = if array_view
                .has_text_key(hinted_place, key_bytes)
            {
                // The hash is there once the index is.
                let index_position = find_index_position(array_view, hinted_place);
                (
                    *array_view.find_hashes().add(hinted_place),
                    index_position,
                    hinted_place,
                )
            } else {
                let key_hash = key_bytes.hash_key(find_hash_seed());
                let (index_position, found_place) = array_view.walk_index(key_hash, |key_place| {
                    key_bytes.is_held_key(&*(key_place as *const KeyText))
                });
                let Some(place_index) = found_place else {
                    return true;
                };
                (key_hash, index_position, place_index)
            };
            (*array_header).element_count -= 1;
            let free_position = clear_index_position(array_view, index_position);
            // The very key just taken out is the one the script asks for
            // next, or writes again: no hash is worked out for it, and
            // nothing walked. The walk that found it came to no position
            // with no place, and every one from it to the free one has a
            // place now.
            let missed_key = MissedKey {
                key_hash,
                index_position: free_position,
            };
            array_view.keep_last_miss(key_bytes, missed_key);
            release_key(array_view, place_index);
            let old_item = array_view
                .find_items()
                .add(place_index)
                .replace(ItemValue::NO_VALUE);
            if place_index as u32 + 1 == (*array_header).used_count
                || (*array_header).element_count == 0
            {
                free_last_places(array_view);
            }
            drop(old_item);
            true
        }
    }

    /// `unset($list[<key>])`: nothing happens when it isn't there.
    pub fn remove_item(&mut self, array_key: ArrayKey<'_>) -> Result<(), ArrayFailure> {
        let Some(place_index) = self.find_view().find_key_place(array_key) else {
            return self.renew_old_empty();
        };
        self.make_own()?;
        drop(self.remove_place(place_index));
        Ok(())
    }

    /// Takes out the element at a place, in an array of the caller's own.
    fn remove_place(&mut self, place_index: usize) -> ItemValue {
        // Safety: the place holds a value, and the array is ours; a
        // table's index has the place.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let array_view = self.find_view();
            (*array_header).element_count -= 1;
            let is_table = !array_view.is_list();
            if is_table {
                clear_index_position(array_view, find_index_position(array_view, place_index));
                release_key(array_view, place_index);
            }
            let old_item = array_view
                .find_items()
                .add(place_index)
                .replace(ItemValue::NO_VALUE);
            // The last place is free again (and those before it that have
            // no element, in a table), so that a script that adds and
            // takes out by turns stays where it is.
            let last_place = (*array_header).used_count as usize - 1;
            if !is_table {
                if place_index == last_place {
                    // As PHP: a list ends at its last element, so the
                    // places before this one that hold nothing go with
                    // it. The next key stays, and so does the room PHP
                    // had for the list.
                    self.keep_php_room();
                    let item_start = self.find_view().find_items();
                    let mut new_count = last_place;
                    while new_count > 0 && (*item_start.add(new_count - 1)).is_unset() {
                        new_count -= 1;
                    }
                    (*array_header).used_count = new_count as u32;
                    (*array_header).pointer_place =
                        (*array_header).pointer_place.min(new_count as u32);
                    move_walks(array_view, (array_view, false), |walked_place| {
                        walked_place.min(new_count)
                    });
                } else {
                    self.fit_holed_room();
                }
            } else if place_index == last_place {
                free_last_places(array_view);
            }
            if (*array_header).element_count == 0 {
                self.write_shared_form(false);
            }
            old_item
        }
    }

    /// Leaves a list of the caller's own that has a place with no element
    /// no more room than PHP has for it ([`find_php_room`]). `$list[] =
    /// ...` then finds room only where PHP's array stays a list: with all
    /// its room in use, PHP makes a table of a list that is half empty,
    /// and a list with every element in its place is never that. Only a
    /// list that was emptied with its room kept
    /// ([`Self::empty_list`]) has more.
    fn fit_holed_room(&mut self) {
        let array_header = self.find_view().find_header();
        let php_room = find_php_room(array_header);
        if u64::from(array_header.room_count) > php_room {
            // A smaller block: with no memory for the move, it stays.
            let _ = self.resize_list(php_room as u32);
        }
    }

    /// Whether the array is a list of the caller's own with more room
    /// than PHP has for it, so that taking an element out of it may move
    /// it ([`Self::fit_holed_room`]).
    pub fn exceeds_php_room(&self) -> bool {
        let array_header = self.find_view().find_header();
        self.find_view().is_list()
            && u64::from(array_header.room_count) > find_php_room(array_header)
    }

    /// For `unset` of a key that isn't there, and `+=` that adds nothing:
    /// PHP makes the array the variable's own before it looks, and its
    /// copy of an array with no element is a new array
    /// ([`Self::renew_shared_empty`]). Seen only where the array was a
    /// table, or a list PHP had more room for, before it was emptied; and
    /// in one with elements only where its own pointer is past its end,
    /// as the pointer of the copy is not ([`Self::leave_end`]).
    #[cold]
    #[inline(never)]
    pub fn renew_old_empty(&mut self) -> Result<(), ArrayFailure> {
        if self.find_view().is_new_empty() {
            return Ok(());
        }
        self.leave_end()?;
        self.renew_shared_empty()
    }

    /// Before an element is added to an array with no element that
    /// something else holds too: PHP's copy of such an array is a new
    /// one, which keeps the next key and nothing else (`zend_array_dup`).
    /// A table is a list again, with the room of a new one.
    fn renew_shared_empty(&mut self) -> Result<(), ArrayFailure> {
        let array_header = self.find_view().find_header();
        if array_header.element_count != 0 || self.is_unshared() {
            return Ok(());
        }
        *self = self
            .find_view()
            .renew_empty()
            .ok_or(ArrayFailure::MemoryShortage)?;
        Ok(())
    }

    /// `$first + $second`: adds the elements of `other_view` whose keys
    /// aren't there.
    pub fn add_missing(&mut self, other_view: ArrayView<'_>) -> Result<(), ArrayFailure> {
        let mut next_place = 0;
        while let Some(place_index) = other_view.find_next_place(next_place) {
            next_place = place_index + 1;
            let array_key = other_view.find_place_key(place_index);
            if let Some(item_value) = other_view.find_place_element(place_index)
                && self.find_view().find_key_place(array_key).is_none()
            {
                let key_text = other_view.find_place_text(place_index).cloned();
                if item_value.is_reference() {
                    let own_place = self.insert_item(array_key, key_text, ItemValue::NULL_VALUE)?;
                    self.write_element(own_place, item_value.copy_item());
                } else {
                    self.insert_item(array_key, key_text, item_value.clone())?;
                }
            }
        }
        Ok(())
    }

    /// `$row[] = <item>` where there is room for it in a table of the
    /// caller's own; the item back, with nothing done, otherwise. Its key
    /// is above every whole number the table has, so none is looked for.
    #[inline(always)]
    pub fn append_to_table(&mut self, item_value: ItemValue) -> Option<ItemValue> {
        // Safety: the header of the caller's array; the place after the
        // last one is in its room.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let used_count = (*array_header).used_count;
            let room_count = (*array_header).room_count;
            let key_number = match (*array_header).next_key {
                NO_NEXT_KEY => 0,
                next_key => next_key,
            };
            // Only the largest key can be there already.
            if (*array_header).use_count != 1
                || (*array_header).block_form != TABLE_FORM
                || used_count >= room_count
                || key_number == i64::MAX
            {
                return Some(item_value);
            }
            let place_index = used_count as usize;
            let array_view = self.find_view();
            let index_start = array_view.find_index();
            let key_hash = hash_array_key(find_hash_seed(), ArrayKey::WholeNumber(key_number));
            item_value.write_new(array_view.find_items().add(place_index));
            *array_view.find_keys().add(place_index) = key_number as u64;
            *array_view.find_hashes().add(place_index) = key_hash;
            forget_last_miss();
            let index_mask = find_index_count(room_count) - 1;
            add_index_place(index_start, room_count, index_mask, key_hash, used_count);
            array_view.write_place_hint(key_number, place_index);
            (*array_header).next_key = key_number + 1;
            (*array_header).key_marks &= !TEXT_KEYS_MARK;
            (*array_header).used_count = used_count + 1;
            (*array_header).element_count += 1;
        }
        None
    }

    #[cold]
    #[inline(never)]
    fn append_slowly(&mut self, item_value: ItemValue) -> Result<usize, ArrayFailure> {
        let place_index = self.find_view().count_places();
        let Some(item_value) = self.append_to_table(item_value) else {
            return Ok(place_index);
        };
        if self.find_view().find_header().room_count != 0 {
            self.renew_shared_empty()?;
        }
        let next_key = match self.find_view().find_header().next_key {
            NO_NEXT_KEY => 0,
            next_key => next_key,
        };
        let array_key = ArrayKey::WholeNumber(next_key);
        // Only the largest key can be there.
        if next_key == i64::MAX && self.find_view().find_key_place(array_key).is_some() {
            return Err(ArrayFailure::NextKeyTaken);
        }
        if self.make_next_room() {
            let place_index = self.find_view().count_places();
            if self.append_quickly(item_value).is_none() {
                return Ok(place_index);
            }
            return Err(ArrayFailure::MemoryShortage);
        }
        self.insert_item(array_key, None, item_value)
    }

    /// Adds an element whose key isn't there; its place. `key_text`: the
    /// string of a key that is one, `None` when there was no memory for it.
    #[inline(never)]
    pub fn insert_item(
        &mut self,
        array_key: ArrayKey<'_>,
        key_text: Option<KeyText>,
        item_value: ItemValue,
    ) -> Result<usize, ArrayFailure> {
        self.insert_hashed(array_key, key_text, item_value, None)
    }

    /// [`Self::insert_item`], of a key whose hash may be known.
    #[inline(always)]
    fn insert_hashed(
        &mut self,
        array_key: ArrayKey<'_>,
        key_text: Option<KeyText>,
        item_value: ItemValue,
        known_hash: Option<u32>,
    ) -> Result<usize, ArrayFailure> {
        if matches!(array_key, ArrayKey::TextKey(_)) && key_text.is_none() {
            return Err(ArrayFailure::MemoryShortage);
        }
        // Once, for both ways: a list keeps a whole number's hash unused.
        let key_hash = known_hash.unwrap_or_else(|| hash_array_key(find_hash_seed(), array_key));
        let array_header = self.find_view().find_header();
        if array_header.room_count == 0 && array_header.block_form == LIST_FORM {
            // The keys 1 to 7 make a list too, with places before them
            // that hold nothing: the long way makes it in an array that
            // had elements, whose next key may be another.
            match array_key {
                ArrayKey::WholeNumber(key_number @ 1..FIRST_PHP_KEY) => {
                    if array_header.next_key == NO_NEXT_KEY {
                        return self.insert_first_later(key_number as usize, item_value);
                    }
                }
                _ => {
                    return self
                        .insert_first((array_key, key_hash), key_text, item_value)
                        .map(|()| 0)
                        .map_err(|_| ArrayFailure::MemoryShortage);
                }
            }
        } else {
            self.renew_shared_empty()?;
        }
        let place_index = if self.find_view().is_list() {
            match self.open_list_place(array_key)? {
                Some(place_index) => {
                    // Safety: the place is in the room of an array of ours.
                    unsafe { self.write_list_place(place_index, item_value) };
                    return Ok(place_index);
                }
                None => self.find_view().count_places(),
            }
        } else {
            self.open_table_place()?;
            self.find_view().count_places()
        };
        // Safety: a table of ours with room for one more place.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let array_view = self.find_view();
            let key_number = match (array_key, key_text) {
                (ArrayKey::WholeNumber(key_number), _) => {
                    if key_number >= (*array_header).next_key {
                        (*array_header).next_key = key_number.saturating_add(1);
                    }
                    (*array_header).key_marks &= !TEXT_KEYS_MARK;
                    // The read that follows a write finds it at once.
                    array_view.write_place_hint(key_number, place_index);
                    key_number as u64
                }
                (_, Some(key_text)) => {
                    (*array_header).key_marks &= !NUMBER_KEYS_MARK;
                    key_text.into_word()
                }
                (_, None) => {
                    (*array_header).key_marks = 0;
                    0
                }
            };
            item_value.write_new(array_view.find_items().add(place_index));
            *array_view.find_keys().add(place_index) = key_number;
            *array_view.find_hashes().add(place_index) = key_hash;
            let room_count = (*array_header).room_count;
            forget_last_miss();
            add_index_place(
                array_view.find_index(),
                room_count,
                find_index_count(room_count) - 1,
                key_hash,
                place_index as u32,
            );
            (*array_header).used_count += 1;
            (*array_header).element_count += 1;
        }
        Ok(place_index)
    }

    /// [`Self::insert_item`] for a list with no room, so with no element:
    /// a block of the first room is made with the element in it, a list
    /// for the key 0 and a table for any other, as the long way makes
    /// them. The value back past a memory limit. Once in a compiled
    /// program's runtime: it is long.
    #[cfg_attr(nphp_runtime, inline(never))]
    #[cfg_attr(not(nphp_runtime), inline(always))]
    fn insert_first(
        &mut self,
        (array_key, key_hash): (ArrayKey<'_>, u32),
        key_text: Option<KeyText>,
        item_value: ItemValue,
    ) -> Result<(), ItemValue> {
        let old_key = self.find_view().find_header().next_key;
        let is_table = !matches!(array_key, ArrayKey::WholeNumber(0));
        let next_key = match array_key {
            // A list's next key is the one after its last place.
            ArrayKey::WholeNumber(0) => 1,
            ArrayKey::WholeNumber(key_number) if key_number >= old_key => {
                key_number.saturating_add(1)
            }
            _ => old_key,
        };
        // A string has its text here: callers see to it.
        let is_text = key_text.is_some();
        let key_word = match (&key_text, array_key) {
            (Some(key_text), _) => key_text.read_word(),
            (None, ArrayKey::WholeNumber(key_number)) => key_number as u64,
            (None, ArrayKey::TextKey(_)) => 0,
        };
        // Safety: what is kept are blocks kept for this; a kept table is
        // taken for its very key.
        unsafe {
            let kept_header = if is_table {
                take_kept_table(key_word, is_text)
            } else {
                swap_kept_block(KEPT_LIST_PLACE, core::ptr::null_mut()) as *mut ArrayHeader
            };
            if !kept_header.is_null() {
                // The block has its key: the one given is let go of.
                drop(key_text);
                *self = fill_kept_block(kept_header, (is_table, next_key), item_value);
                return Ok(());
            }
        }
        let Some(new_array) = ArrayValue::create_first_room(is_table) else {
            return Err(item_value);
        };
        // Safety: a block of ours with room for four places.
        unsafe {
            let new_header = new_array.header_address.as_ptr();
            let new_view = new_array.find_view();
            item_value.write_new(new_view.find_items());
            (*new_header).used_count = 1;
            (*new_header).element_count = 1;
            (*new_header).next_key = next_key;
            if is_table {
                (*new_header).key_marks = if is_text {
                    TEXT_KEYS_MARK
                } else {
                    NUMBER_KEYS_MARK
                };
                // The table has the use of the string's block now.
                core::mem::forget(key_text);
                *new_view.find_keys() = key_word;
                *new_view.find_hashes() = key_hash;
                let index_mask = find_index_count(FIRST_ROOM) - 1;
                *new_view
                    .find_index_start()
                    .add((key_hash & index_mask) as usize) = 1;
            }
        }
        *self = new_array;
        Ok(())
    }

    /// [`Self::insert_first`] for a whole number whose place in a list is
    /// after others, which hold nothing.
    #[inline(never)]
    fn insert_first_later(
        &mut self,
        place_index: usize,
        item_value: ItemValue,
    ) -> Result<usize, ArrayFailure> {
        let new_list = if place_index < FIRST_ROOM as usize {
            ArrayValue::create_list_room()
        } else {
            ArrayValue::create_with_room(false, FIRST_PHP_ROOM as usize)
        };
        *self = new_list.ok_or(ArrayFailure::MemoryShortage)?;
        // Safety: a list of ours with room for the place.
        unsafe { self.write_list_place(place_index, item_value) };
        Ok(place_index)
    }

    /// An array with no element and the first room, as
    /// [`Self::create_with_room`] makes it.
    #[inline(always)]
    fn create_first_room(is_table: bool) -> Option<ArrayValue> {
        const _: () = assert!(find_index_size(FIRST_ROOM) == 8 && FIRST_ROOM <= MOST_BYTE_ROOM);
        let block_size = if is_table {
            const { find_block_size(true, FIRST_ROOM) }
        } else {
            const { find_block_size(false, FIRST_ROOM) }
        };
        let header_address = NonNull::new(allocate_bytes(block_size) as *mut ArrayHeader)?;
        // Safety: the block is ours, and as large as asked; the index of a
        // table of this room is 8 bytes.
        unsafe {
            header_address.write(ArrayHeader {
                use_count: 1,
                block_kind: ARRAY_KIND,
                block_form: if is_table { TABLE_FORM } else { LIST_FORM },
                key_marks: 0,
                collector_marks: 0,
                element_count: 0,
                used_count: 0,
                room_count: FIRST_ROOM,
                pointer_place: 0,
                next_key: NO_NEXT_KEY,
            });
            let array_value = ArrayValue { header_address };
            if is_table {
                array_value
                    .find_view()
                    .find_index_start()
                    .cast::<u64>()
                    .write_unaligned(0);
            }
            Some(array_value)
        }
    }

    /// Room for a new key in a list; `None` when it is made a table with
    /// room for it. The array is the caller's own after it.
    ///
    /// A list stays one where PHP's array stays packed: for a whole number
    /// past its last place that is below the room PHP has for it
    /// ([`find_php_room`]), or below twice that room when more than half
    /// of it holds elements. Any other key makes a table of it: a string,
    /// a number below 0, the place of an element taken out (the order of
    /// the keys would change), and a key too far past the end.
    fn open_list_place(&mut self, array_key: ArrayKey<'_>) -> Result<Option<usize>, ArrayFailure> {
        self.renew_shared_empty()?;
        let array_header = self.find_view().find_header();
        let (used_count, room_count) = (array_header.used_count, array_header.room_count);
        let element_count = array_header.element_count;
        let php_room = find_php_room(array_header);
        let list_place = match array_key {
            ArrayKey::WholeNumber(key_number) => {
                u32::try_from(key_number).ok().filter(|&place_index| {
                    let place_number = u64::from(place_index);
                    place_index >= used_count
                        && (place_number < php_room
                            || (place_number / 2 < php_room
                                && php_room / 2 < u64::from(element_count)))
                })
            }
            ArrayKey::TextKey(_) => None,
        };
        let Some(place_index) = list_place else {
            let table_room = find_grown_room(element_count, room_count.min(2 * element_count));
            if used_count == 0 {
                let next_key = array_header.next_key;
                let new_array = ArrayValue::create_with_room(true, table_room as usize)
                    .ok_or(ArrayFailure::MemoryShortage)?;
                // Safety: the header of an array of ours.
                unsafe { (*new_array.header_address.as_ptr()).next_key = next_key };
                *self = new_array;
                return Ok(None);
            }
            self.rebuild_block(true, table_room)?;
            return Ok(None);
        };
        // In 64 bits: the place may be the last one a `u32` counts.
        let place_room = (u64::from(place_index) + 1).next_power_of_two();
        let mut wanted_room = if place_index < room_count {
            u64::from(room_count)
        } else {
            place_room.max(u64::from(FIRST_ROOM))
        };
        // A list with a place that holds nothing has no more room than
        // PHP has for it ([`Self::fit_holed_room`]).
        if place_index > used_count || element_count != used_count {
            wanted_room = wanted_room.min(php_room.max(place_room));
        }
        let wanted_room = u32::try_from(wanted_room).map_err(|_| ArrayFailure::MemoryShortage)?;
        if !self.is_unshared() {
            self.copy_block(wanted_room)?;
        } else if wanted_room != room_count {
            self.resize_list(wanted_room)?;
        }
        Ok(Some(place_index as usize))
    }

    /// Room for one more place in a table.
    fn open_table_place(&mut self) -> Result<(), ArrayFailure> {
        let array_header = self.find_view().find_header();
        let (used_count, room_count) = (array_header.used_count, array_header.room_count);
        let element_count = array_header.element_count;
        let is_written = self.find_view().is_written();
        if used_count < room_count && !is_written {
            return if self.is_unshared() {
                Ok(())
            } else {
                self.copy_block(room_count)
            };
        }
        // Enough of the places have no element (more than one for each 32
        // elements, PHP's own rule): they are closed up, and the room
        // stays. A table that only loses an element now and then grows.
        let has_free_places =
            used_count - element_count > element_count / 32 && element_count < room_count;
        if has_free_places && self.is_unshared() && !is_written {
            // Safety: a table of the caller's own.
            unsafe { self.close_table_places() };
            return Ok(());
        }
        let wanted_room = if has_free_places {
            room_count
        } else {
            find_grown_room(element_count.max(used_count), room_count)
        };
        if self.is_unshared() && element_count == used_count && !is_written {
            self.resize_table(wanted_room)
        } else {
            self.rebuild_block(true, wanted_room)
        }
    }

    /// Moves the elements of a table down over the places of those taken
    /// out, where the table is: no element is counted or hashed again,
    /// and the index is made again from the hashes the table keeps.
    ///
    /// # Safety
    /// The array is a table nothing else uses, not one written in the
    /// script.
    #[inline(never)]
    unsafe fn close_table_places(&mut self) {
        // Safety: the caller's promise; a place below the count of those
        // used has its value, its key and its hash, and each is moved to a
        // place at or below its own. A place whose element was taken out
        // has let go of its key already.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let array_view = self.find_view();
            let (item_start, key_start, hash_start) = (
                array_view.find_items(),
                array_view.find_keys(),
                array_view.find_hashes(),
            );
            move_walks(array_view, (array_view, false), |walked_place| {
                array_view.count_elements_before(walked_place)
            });
            let old_pointer = (*array_header).pointer_place as usize;
            let mut new_pointer = None;
            let mut new_place = 0;
            for place_index in 0..(*array_header).used_count as usize {
                if (*item_start.add(place_index)).is_unset() {
                    continue;
                }
                if place_index >= old_pointer && new_pointer.is_none() {
                    new_pointer = Some(new_place);
                }
                if new_place != place_index {
                    core::ptr::copy_nonoverlapping(
                        item_start.add(place_index),
                        item_start.add(new_place),
                        1,
                    );
                    *key_start.add(new_place) = *key_start.add(place_index);
                    *hash_start.add(new_place) = *hash_start.add(place_index);
                }
                new_place += 1;
            }
            debug_assert_eq!(new_place as u32, (*array_header).element_count);
            // The places left above hold what was moved down: they have
            // no value of their own.
            for place_index in new_place..(*array_header).used_count as usize {
                item_start.add(place_index).write(ItemValue::NO_VALUE);
            }
            let new_pointer =
                new_pointer.unwrap_or_else(|| find_closed_end(&*array_header, new_place));
            (*array_header).used_count = new_place as u32;
            (*array_header).pointer_place = new_pointer as u32;
            self.clear_index();
            self.fill_index(new_place);
        }
    }

    /// Writes a new element of a list at a place past the last one, with
    /// no value in the places between.
    unsafe fn write_list_place(&mut self, place_index: usize, item_value: ItemValue) {
        // Safety: the caller's promise: the place is in the room.
        unsafe {
            let array_header = self.header_address.as_ptr();
            let item_start = self.find_view().find_items();
            for hole_index in (*array_header).used_count as usize..place_index {
                item_start.add(hole_index).write(ItemValue::NO_VALUE);
            }
            item_start.add(place_index).write(item_value);
            (*array_header).used_count = place_index as u32 + 1;
            (*array_header).element_count += 1;
            // As PHP: the key after this one, also when the list had a
            // later one before its last elements were taken out.
            (*array_header).next_key = place_index as i64 + 1;
        }
    }

    /// After `+` added nothing to an array something else holds too: a
    /// block of its own when a value in it is NAN. PHP's sum is always a
    /// new array, and one with a NAN is not equal to the array it was
    /// made from, as NAN is not equal to itself; any other is equal to a
    /// copy of itself, and stays shared, with no memory taken.
    pub fn split_unequal_copy(&mut self) -> Result<(), ArrayFailure> {
        if self.is_unshared() {
            return Ok(());
        }
        let array_view = self.find_view();
        let has_unequal = (0..array_view.count_places()).any(|place_index| {
            matches!(
                array_view.find_place_value(place_index).map(|item_value| item_value.view_value()),
                Some(ValueView::FloatNumber(float_value)) if float_value.is_nan()
            )
        });
        if !has_unequal {
            return Ok(());
        }
        let used_count = array_view.find_header().used_count;
        self.copy_block(used_count)
    }

    /// Makes the array the caller's own: a copy when something else uses it.
    #[inline(always)]
    pub fn make_own(&mut self) -> Result<(), ArrayFailure> {
        if self.is_unshared() {
            return Ok(());
        }
        let used_count = self.find_view().find_header().used_count;
        self.copy_block(used_count)
    }

    /// Replaces this use with an array of the same places and form, with
    /// this room.
    #[cold]
    #[inline(never)]
    fn copy_block(&mut self, room_count: u32) -> Result<(), ArrayFailure> {
        let old_view = self.find_view();
        let old_header = old_view.find_header();
        // One written in the script, whose values and keys are never
        // counted either: its bytes, as they are.
        if old_header.use_count == UNCOUNTED_USES && room_count == old_header.room_count {
            let block_size = find_block_size(!old_view.is_list(), room_count);
            let new_header = NonNull::new(allocate_bytes(block_size) as *mut ArrayHeader)
                .ok_or(ArrayFailure::MemoryShortage)?;
            // Safety: both blocks are of this size, and the new one is ours.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.header_address.as_ptr() as *const u8,
                    new_header.as_ptr() as *mut u8,
                    block_size,
                );
                (*new_header.as_ptr()).use_count = 1;
            }
            self.header_address = new_header;
            return Ok(());
        }
        let is_table = !old_view.is_list();
        // A small one with the same room: its bytes as they are, then
        // each value and key counted once more.
        if room_count == old_header.room_count && room_count <= SMALL_COPY_ROOM {
            let block_size = find_block_size(is_table, room_count);
            let new_header = NonNull::new(allocate_bytes(block_size) as *mut ArrayHeader)
                .ok_or(ArrayFailure::MemoryShortage)?;
            // Safety: both blocks are of this size, and the new one is
            // ours; the places below the count of those used hold values,
            // and in a table their keys and hashes.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.header_address.as_ptr() as *const u8,
                    new_header.as_ptr() as *mut u8,
                    block_size,
                );
                let mut new_array = ArrayValue {
                    header_address: new_header,
                };
                (*new_header.as_ptr()).use_count = 1;
                (*new_header.as_ptr()).collector_marks = 0;
                new_array.copy_header_from(old_header);
                let mut has_reference = false;
                let new_view = new_array.find_view();
                for place_index in 0..old_header.used_count as usize {
                    let item_address = new_view.find_items().add(place_index);
                    if (*item_address).is_block() {
                        if (*item_address).is_reference() {
                            item_address.write((*item_address).copy_item());
                            has_reference |= (*item_address).is_reference();
                        } else {
                            (*item_address).count_use();
                        }
                    }
                    if is_table
                        && *new_view.find_hashes().add(place_index) & TEXT_KEY_FLAG != 0
                        && *new_view.find_keys().add(place_index) != 0
                    {
                        let key_address = new_view.find_keys().add(place_index) as *const KeyText;
                        core::mem::forget((*key_address).clone());
                    }
                }
                new_array.write_shared_form(has_reference);
                move_walks(old_view, (new_array.find_view(), true), |place_index| {
                    place_index
                });
                *self = new_array;
            }
            return Ok(());
        }
        if is_table && old_header.room_count != 0 {
            // For the hashes.
            old_view.find_index();
        }
        let mut new_array = ArrayValue::create_with_room(is_table, room_count as usize)
            .ok_or(ArrayFailure::MemoryShortage)?;
        // Safety: the new block has room for the places of the old one, and
        // is ours; each value and key copied is counted once more.
        unsafe {
            let used_count = old_view.count_places();
            let new_view = new_array.find_view();
            core::ptr::copy_nonoverlapping(
                old_view.find_items(),
                new_view.find_items(),
                used_count,
            );
            let item_start = new_view.find_items();
            let mut has_reference = false;
            for place_index in 0..used_count {
                let item_address = item_start.add(place_index);
                if (*item_address).is_block() {
                    if (*item_address).is_reference() {
                        item_address.write((*item_address).copy_item());
                        has_reference |= (*item_address).is_reference();
                    } else {
                        (*item_address).count_use();
                    }
                }
            }
            if is_table {
                core::ptr::copy_nonoverlapping(
                    old_view.find_keys(),
                    new_view.find_keys(),
                    used_count,
                );
                core::ptr::copy_nonoverlapping(
                    old_view.find_hashes(),
                    new_view.find_hashes(),
                    used_count,
                );
                for place_index in 0..used_count {
                    // Of the old one: the new one has no places yet.
                    if let Some(key_text) = old_view.find_place_text(place_index) {
                        core::mem::forget(key_text.clone());
                    }
                }
                if room_count == old_view.find_header().room_count {
                    core::ptr::copy_nonoverlapping(
                        old_view.find_index_start(),
                        new_view.find_index_start(),
                        find_index_size(room_count),
                    );
                } else {
                    new_array.fill_index(used_count);
                }
            }
            new_array.copy_header_from(old_view.find_header());
            new_array.write_shared_form(has_reference);
            move_walks(old_view, (new_array.find_view(), true), |place_index| {
                place_index
            });
        }
        *self = new_array;
        Ok(())
    }

    /// Notes in a table no other place uses whether its keys are all
    /// strings, or all whole numbers: for an array written in the script,
    /// whose copies have what is noted in it.
    #[allow(dead_code)]
    pub fn note_key_types(&mut self) {
        let array_view = self.find_view();
        if array_view.is_list() || !self.is_unshared() {
            return;
        }
        let mut key_marks = NUMBER_KEYS_MARK | TEXT_KEYS_MARK;
        for place_index in 0..array_view.count_places() {
            key_marks &= match array_view.find_place_key(place_index) {
                ArrayKey::WholeNumber(_) => NUMBER_KEYS_MARK,
                ArrayKey::TextKey(_) => TEXT_KEYS_MARK,
            };
        }
        // Safety: the header of an array of ours.
        unsafe { (*self.header_address.as_ptr()).key_marks = key_marks }
    }

    unsafe fn copy_header_from(&mut self, old_header: &ArrayHeader) {
        // Safety: the header of an array of ours.
        unsafe {
            let array_header = self.header_address.as_ptr();
            (*array_header).block_form = old_header.block_form;
            (*array_header).key_marks = old_header.key_marks;
            (*array_header).element_count = old_header.element_count;
            (*array_header).used_count = old_header.used_count;
            // PHP's copy of a shared array starts again when the pointer
            // is past its end.
            (*array_header).pointer_place =
                if old_header.use_count != 1 && old_header.pointer_place >= old_header.used_count {
                    0
                } else {
                    old_header.pointer_place
                };
            (*array_header).next_key = old_header.next_key;
        }
    }

    /// Replaces this use with a table (or a list) of the elements there
    /// are, with none of the places of those taken out.
    fn rebuild_block(&mut self, is_table: bool, room_count: u32) -> Result<(), ArrayFailure> {
        let mut new_array = ArrayValue::create_with_room(is_table, room_count as usize)
            .ok_or(ArrayFailure::MemoryShortage)?;
        let hash_seed = find_hash_seed();
        let old_view = self.find_view();
        // Safety: the new block is ours, with room for every element; each
        // value and key copied is counted once more, and the old block, let
        // go of at the end, lets go of its own.
        unsafe {
            let new_header = new_array.header_address.as_ptr();
            let new_view = new_array.find_view();
            let old_pointer = old_view.find_header().pointer_place as usize;
            let mut new_place = 0;
            let mut new_pointer = None;
            let mut has_reference = false;
            for place_index in 0..old_view.count_places() {
                let Some(item_value) = old_view.find_place_element(place_index) else {
                    continue;
                };
                has_reference |= item_value.is_reference();
                if place_index >= old_pointer && new_pointer.is_none() {
                    new_pointer = Some(new_place);
                }
                new_view
                    .find_items()
                    .add(new_place)
                    .write(item_value.copy_item());
                if is_table {
                    let array_key = old_view.find_place_key(place_index);
                    *new_view.find_hashes().add(new_place) = hash_array_key(hash_seed, array_key);
                    *new_view.find_keys().add(new_place) =
                        match (array_key, old_view.find_place_text(place_index)) {
                            (ArrayKey::WholeNumber(key_number), _) => key_number as u64,
                            (_, Some(key_text)) => key_text.clone().into_word(),
                            (_, None) => 0,
                        };
                }
                new_place += 1;
            }
            (*new_header).used_count = new_place as u32;
            (*new_header).element_count = new_place as u32;
            // Past the end, PHP's copy of a shared array starts again.
            let new_pointer = new_pointer.unwrap_or_else(|| {
                if old_view.find_header().use_count != 1 && old_pointer >= old_view.count_places() {
                    0
                } else {
                    find_closed_end(old_view.find_header(), new_place)
                }
            });
            (*new_header).pointer_place = new_pointer as u32;
            (*new_header).next_key = old_view.find_header().next_key;
            if is_table {
                // A list's keys are whole numbers; a table's are what
                // they were.
                (*new_header).key_marks = if old_view.is_list() {
                    NUMBER_KEYS_MARK
                } else {
                    old_view.find_header().key_marks
                };
                new_array.fill_index(new_place);
            }
            new_array.write_shared_form(has_reference);
            move_walks(
                old_view,
                (new_array.find_view(), !self.is_unshared()),
                |walked_place| old_view.count_elements_before(walked_place),
            );
        }
        *self = new_array;
        Ok(())
    }

    /// Changes the room of a list of the caller's own.
    fn resize_list(&mut self, room_count: u32) -> Result<(), ArrayFailure> {
        if u64::from(room_count) > MOST_ROOM {
            return Err(ArrayFailure::MemoryShortage);
        }
        let old_room = self.find_view().find_header().room_count;
        let new_address = resize_bytes(
            self.header_address.as_ptr() as *mut u8,
            find_block_size(false, old_room),
            find_block_size(false, room_count),
        );
        let old_address = self.header_address.as_ptr() as u64;
        self.header_address =
            NonNull::new(new_address as *mut ArrayHeader).ok_or(ArrayFailure::MemoryShortage)?;
        if self.is_walked() {
            move_walk_records(
                (old_address, self.find_view().find_address(), false),
                &|place_index, _is_last| place_index,
            );
        }
        // Safety: the block is ours, and as large as the new room takes.
        unsafe { (*self.header_address.as_ptr()).room_count = room_count };
        Ok(())
    }

    /// Makes the room of a table of the caller's own larger: its keys and
    /// hashes move up, and its index is made again.
    fn resize_table(&mut self, room_count: u32) -> Result<(), ArrayFailure> {
        if u64::from(room_count) > MOST_ROOM {
            return Err(ArrayFailure::MemoryShortage);
        }
        let old_room = self.find_view().find_header().room_count;
        if old_room != 0 {
            // For the hashes.
            self.find_view().find_index();
        }
        let new_address = resize_bytes(
            self.header_address.as_ptr() as *mut u8,
            find_block_size(true, old_room),
            find_block_size(true, room_count),
        );
        let old_address = self.header_address.as_ptr() as u64;
        self.header_address =
            NonNull::new(new_address as *mut ArrayHeader).ok_or(ArrayFailure::MemoryShortage)?;
        if self.is_walked() {
            move_walk_records(
                (old_address, self.find_view().find_address(), false),
                &|place_index, _is_last| place_index,
            );
        }
        // Safety: the block is ours, and as large as the new room takes;
        // the hashes, above the keys, move up first.
        unsafe {
            let used_count = self.find_view().count_places();
            let (old_keys, old_hashes) =
                (self.find_view().find_keys(), self.find_view().find_hashes());
            (*self.header_address.as_ptr()).room_count = room_count;
            core::ptr::copy(old_hashes, self.find_view().find_hashes(), used_count);
            core::ptr::copy(old_keys, self.find_view().find_keys(), used_count);
            self.clear_index();
            self.fill_index(used_count);
        }
        Ok(())
    }

    unsafe fn clear_index(&self) {
        let array_view = self.find_view();
        let index_size = find_index_size(array_view.find_header().room_count);
        // Safety: the caller's array is a table of its own.
        unsafe { clear_index_bytes(array_view.find_index_start(), index_size) };
    }

    /// Fills the index, all zeros, of those of the first `used_count`
    /// places that have an element.
    unsafe fn fill_index(&self, used_count: usize) {
        forget_last_miss();
        let array_view = self.find_view();
        let room_count = array_view.find_header().room_count;
        let index_mask = find_index_count(room_count) - 1;
        // Safety: the caller's array is a table of its own, whose places
        // with an element have their hash; the index has room for each.
        unsafe {
            let (item_start, hash_start) = (array_view.find_items(), array_view.find_hashes());
            let index_start = array_view.find_index_start();
            for place_index in 0..used_count {
                if !(*item_start.add(place_index)).is_unset() {
                    add_index_place(
                        index_start,
                        room_count,
                        index_mask,
                        *hash_start.add(place_index),
                        place_index as u32,
                    );
                }
            }
        }
    }
}

/// Tells the walks of `foreach` by reference over an array that its places
/// moved: to those of a new array (`is_copy`: the old one stays another's),
/// each to the place `find_new_place` says.
#[inline(always)]
fn move_walks(
    old_view: ArrayView<'_>,
    (new_view, is_copy): (ArrayView<'_>, bool),
    find_new_place: impl Fn(usize) -> usize,
) {
    if old_view.find_header().collector_marks & WALKED_MARK == 0 {
        return;
    }
    // Safety: the header of an array of the caller's own.
    unsafe { (*new_view.header_address.as_ptr()).collector_marks |= WALKED_MARK };
    move_walk_records(
        (old_view.find_address(), new_view.find_address(), is_copy),
        &|place_index, _is_last| find_new_place(place_index),
    );
}

/// Where an array's own pointer that is past its end stays when the places
/// that hold nothing are closed up and `new_count` places are left.
///
/// PHP moves only a pointer that is before an element: one past the end
/// keeps its number (`zend_hash_rehash` in PHP's `Zend/zend_hash.c`). A
/// list has the places PHP's array has, so when a table is made of it the
/// pointer is as far past the new end as places were closed up, and the
/// elements added next are before it until they are as many. A table's
/// places are closed up when its own room is full, which is not when PHP's
/// is, nor the same in both modes: the pointer stays as far from the end
/// as it was, so no script can tell when that was.
#[cold]
fn find_closed_end(array_header: &ArrayHeader, new_count: usize) -> usize {
    let old_pointer = array_header.pointer_place;
    if array_header.block_form & TABLE_FORM == 0 {
        old_pointer as usize
    } else {
        new_count + old_pointer.saturating_sub(array_header.used_count) as usize
    }
}

/// The room PHP's own array has for a list (its `nTableSize`): 8 places
/// at least, and twice as many each time the list outgrew it, however
/// short it was made since. nphp's blocks have the room they need, but
/// what PHP makes of a new key past a list's end depends on this number:
/// the array stays a list (PHP's packed array) for a key below it, and
/// for one below twice it when more than half of it is in use
/// (`_zend_hash_index_add_or_update_i` in PHP's `Zend/zend_hash.c`).
#[inline(always)]
fn find_php_room(array_header: &ArrayHeader) -> u64 {
    let kept_room = 1u64 << (array_header.key_marks >> KEPT_ROOM_SHIFT).min(31);
    u64::from(array_header.used_count)
        .next_power_of_two()
        .max(kept_room)
        .max(FIRST_PHP_ROOM)
}

/// The room for one element more than `element_count`: the next power of
/// two, [`FIRST_ROOM`] at least, and never less than there was.
fn find_grown_room(element_count: u32, room_count: u32) -> u32 {
    (element_count + 1)
        .next_power_of_two()
        .max(room_count)
        .max(FIRST_ROOM)
}

/// Two arrays being compared, or one being counted, and the next place to
/// look at.
#[derive(Clone, Copy)]
pub struct WalkedPair<'array> {
    pub left_view: ArrayView<'array>,
    pub right_view: ArrayView<'array>,
    pub place_index: usize,
    /// The next place of the right one, when both are walked in order.
    pub right_place: usize,
}

impl<'array> WalkedPair<'array> {
    pub fn create_pair(
        left_view: ArrayView<'array>,
        right_view: ArrayView<'array>,
    ) -> WalkedPair<'array> {
        WalkedPair {
            left_view,
            right_view,
            place_index: 0,
            right_place: 0,
        }
    }
}

/// The arrays inside arrays a walk is in: a few on the stack, and memory
/// of their own past those, so no depth of arrays takes the stack.
pub struct WalkStack<'array> {
    first_pairs: [Option<WalkedPair<'array>>; FIRST_PAIR_COUNT],
    more_pairs: *mut WalkedPair<'array>,
    more_room: usize,
    pair_count: usize,
    /// Whether one of them may have references.
    has_references: bool,
}

const FIRST_PAIR_COUNT: usize = 8;

impl<'array> WalkStack<'array> {
    pub fn create_stack(first_pair: WalkedPair<'array>) -> WalkStack<'array> {
        let mut first_pairs = [None; FIRST_PAIR_COUNT];
        first_pairs[0] = Some(first_pair);
        WalkStack {
            first_pairs,
            more_pairs: core::ptr::null_mut(),
            more_room: 0,
            pair_count: 1,
            has_references: first_pair.left_view.has_references(),
        }
    }

    /// The pair the walk is in; `None` when it is done.
    #[inline(always)]
    pub fn find_last(&mut self) -> Option<&mut WalkedPair<'array>> {
        match self.pair_count {
            0 => None,
            pair_count if pair_count <= FIRST_PAIR_COUNT => {
                self.first_pairs[pair_count - 1].as_mut()
            }
            // Safety: the pairs past the first ones are in this memory.
            pair_count => unsafe {
                Some(&mut *self.more_pairs.add(pair_count - 1 - FIRST_PAIR_COUNT))
            },
        }
    }

    /// Whether the walk is in the left array `inner_view` already: only an
    /// array with references can hold itself, straight or through others.
    pub fn is_inside(&mut self, inner_view: ArrayView<'array>) -> bool {
        let mut pair_items = self
            .first_pairs
            .iter()
            .flatten()
            .take(self.pair_count)
            .chain((0..self.pair_count.saturating_sub(FIRST_PAIR_COUNT)).map(
                // Safety: the pairs past the first ones are in this memory.
                |pair_index| unsafe { &*self.more_pairs.add(pair_index) },
            ));
        self.has_references && pair_items.any(|walked_pair| walked_pair.left_view == inner_view)
    }

    /// Goes into a pair: `false` when there is no memory for it.
    pub fn push_pair(&mut self, walked_pair: WalkedPair<'array>) -> bool {
        self.has_references |= walked_pair.left_view.has_references();
        if self.pair_count < FIRST_PAIR_COUNT {
            self.first_pairs[self.pair_count] = Some(walked_pair);
            self.pair_count += 1;
            return true;
        }
        let more_count = self.pair_count - FIRST_PAIR_COUNT;
        let pair_size = size_of::<WalkedPair>();
        if more_count == self.more_room {
            let new_room = (2 * self.more_room).max(32);
            let new_pairs = allocate_bytes(new_room * pair_size) as *mut WalkedPair<'array>;
            if new_pairs.is_null() {
                return false;
            }
            if !self.more_pairs.is_null() {
                // Safety: the new memory is larger than the old, which is
                // let go of once.
                unsafe {
                    core::ptr::copy_nonoverlapping(self.more_pairs, new_pairs, more_count);
                    release_bytes(self.more_pairs as *mut u8, self.more_room * pair_size);
                }
            }
            self.more_pairs = new_pairs;
            self.more_room = new_room;
        }
        // Safety: there is room for one more.
        unsafe { self.more_pairs.add(more_count).write(walked_pair) };
        self.pair_count += 1;
        true
    }

    pub fn leave_pair(&mut self) {
        self.pair_count -= 1;
    }
}

impl Drop for WalkStack<'_> {
    fn drop(&mut self) {
        if !self.more_pairs.is_null() {
            // Safety: the memory `push_pair` asked for, at this size.
            unsafe {
                release_bytes(
                    self.more_pairs as *mut u8,
                    self.more_room * size_of::<WalkedPair>(),
                );
            }
        }
    }
}

/// How many elements an array has, with those of the arrays inside it
/// (`count($list, COUNT_RECURSIVE)`). An array inside itself counts as one
/// element, and `note_recursion` is told.
pub fn count_all_elements(array_view: ArrayView<'_>, mut note_recursion: impl FnMut()) -> usize {
    let mut element_count = array_view.count_elements();
    let mut walk_stack = WalkStack::create_stack(WalkedPair::create_pair(array_view, array_view));
    while let Some(walked_pair) = walk_stack.find_last() {
        let left_view = walked_pair.left_view;
        let Some(place_index) = left_view.find_next_place(walked_pair.place_index) else {
            walk_stack.leave_pair();
            continue;
        };
        walked_pair.place_index = place_index + 1;
        if let Some(inner_view) = left_view
            .find_place_value(place_index)
            .and_then(ItemValue::view_array)
        {
            if walk_stack.is_inside(inner_view) {
                note_recursion();
                continue;
            }
            element_count += inner_view.count_elements();
            if !walk_stack.push_pair(WalkedPair::create_pair(inner_view, inner_view)) {
                break;
            }
        }
    }
    element_count
}

impl ArrayView<'_> {
    /// The address [`ArrayView::from_address`] makes this view from.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn find_address(self) -> u64 {
        self.header_address.as_ptr() as u64
    }
}

#[cfg(all(test, not(nphp_runtime)))]
mod tests {
    use super::{
        ArrayFailure, ArrayKey, ArrayValue, KEPT_LIST_PLACE, TABLE_PLACE_SIZE, count_all_elements,
        find_block_size, find_index_count, find_kept_place, release_kept_blocks,
    };
    use crate::array_items::{ItemValue, create_text_key};
    use crate::key_texts::{MOST_PACKED_KEY, pack_key_bytes};
    use crate::script_value::{ScriptValue, count_thread_bytes};

    /// Short keys of the same length, which differ in a letter alone, have
    /// different places among the tables kept: by the length and a bit of
    /// the first letter, half of the letters shared one.
    #[test]
    fn spreads_short_keys_over_kept_places() {
        for key_head in ["", "i", "ro", "row", "rows", "item_"] {
            for key_tail in ["", "s", "_id"] {
                let mut place_counts = [0; KEPT_LIST_PLACE];
                for changed_letter in 'a'..='z' {
                    let key_text = format!("{key_head}{changed_letter}{key_tail}");
                    place_counts[find_kept_place(pack_key_bytes(key_text.as_bytes()))] += 1;
                }
                if key_head.len() + key_tail.len() < MOST_PACKED_KEY {
                    let most_keys = place_counts.into_iter().max().expect("places");
                    assert!(most_keys <= 7, "{key_head}?{key_tail}: {place_counts:?}");
                }
            }
        }
    }

    /// A key as the model keeps it.
    #[derive(Clone, PartialEq, Debug)]
    enum ModelKey {
        WholeNumber(i64),
        TextBytes(Vec<u8>),
    }

    impl ModelKey {
        fn view_key(&self) -> ArrayKey<'_> {
            match self {
                ModelKey::WholeNumber(key_number) => ArrayKey::WholeNumber(*key_number),
                ModelKey::TextBytes(key_bytes) => ArrayKey::TextKey(key_bytes),
            }
        }

        fn keep_key(array_key: ArrayKey<'_>) -> ModelKey {
            match array_key {
                ArrayKey::WholeNumber(key_number) => ModelKey::WholeNumber(key_number),
                ArrayKey::TextKey(key_bytes) => ModelKey::TextBytes(key_bytes.to_vec()),
            }
        }
    }

    /// An array as a plain list of its keys and values, and its next key.
    #[derive(Clone, Default)]
    struct ModelArray {
        element_items: Vec<(ModelKey, Vec<u8>)>,
        next_key: Option<i64>,
    }

    impl ModelArray {
        fn set_element(&mut self, model_key: ModelKey, value_bytes: Vec<u8>) {
            if let ModelKey::WholeNumber(key_number) = model_key {
                self.next_key = self.next_key.max(Some(key_number.saturating_add(1)));
            }
            match self
                .element_items
                .iter_mut()
                .find(|(own_key, _)| *own_key == model_key)
            {
                Some((_, own_value)) => *own_value = value_bytes,
                None => self.element_items.push((model_key, value_bytes)),
            }
        }
    }

    fn create_text_item(text_bytes: &[u8]) -> ItemValue {
        ScriptValue::TextString(crate::script_value::TextValue::copy_bytes(text_bytes).unwrap())
    }

    fn set_element(array_value: &mut ArrayValue, model_key: &ModelKey, value_bytes: &[u8]) {
        let array_key = model_key.view_key();
        array_value
            .set_item(
                array_key,
                || match array_key {
                    ArrayKey::TextKey(key_bytes) => create_text_key(key_bytes),
                    ArrayKey::WholeNumber(_) => None,
                },
                create_text_item(value_bytes),
            )
            .unwrap();
    }

    fn check_same(array_value: &ArrayValue, model_array: &ModelArray) {
        let array_view = array_value.find_view();
        let mut found_items = Vec::new();
        let mut next_place = 0;
        while let Some(place_index) = array_view.find_next_place(next_place) {
            next_place = place_index + 1;
            let Some(ScriptValue::TextString(text_value)) =
                array_view.find_place_value(place_index)
            else {
                panic!("a string was written");
            };
            found_items.push((
                ModelKey::keep_key(array_view.find_place_key(place_index)),
                text_value.find_bytes().to_vec(),
            ));
        }
        assert_eq!(found_items, model_array.element_items);
        assert_eq!(array_view.count_elements(), model_array.element_items.len());
        for (model_key, value_bytes) in &model_array.element_items {
            let Some(ScriptValue::TextString(text_value)) =
                array_view.find_item(model_key.view_key())
            else {
                panic!("{model_key:?} is there");
            };
            assert_eq!(text_value.find_bytes(), value_bytes.as_slice());
        }
        assert!(array_view.find_item(ArrayKey::TextKey(b"none")).is_none());
        assert!(array_view.find_item(ArrayKey::WholeNumber(-77)).is_none());
    }

    /// Numbers that look random, the same on each run.
    struct NumberSource(u64);

    impl NumberSource {
        fn pick_below(&mut self, number_limit: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % number_limit
        }
    }

    #[test]
    fn does_what_a_plain_list_does() {
        let bytes_before = count_thread_bytes();
        for start_number in 1..=60 {
            let mut number_source =
                NumberSource(u64::wrapping_mul(start_number, 0x9E37_79B9_7F4A_7C15));
            let key_range = [6, 40, 400][start_number as usize % 3];
            let mut array_items = vec![(ArrayValue::create_empty(), ModelArray::default())];
            for step_number in 0..600 {
                let array_index = number_source.pick_below(array_items.len() as u64) as usize;
                let key_number = number_source.pick_below(key_range);
                let model_key = if number_source.pick_below(2) == 0 {
                    ModelKey::WholeNumber(key_number as i64 - 2)
                } else {
                    ModelKey::TextBytes(format!("a key {key_number}").into_bytes())
                };
                let value_bytes = format!("value {step_number}").into_bytes();
                match number_source.pick_below(10) {
                    0..=2 => {
                        let (array_value, model_array) = &mut array_items[array_index];
                        array_value
                            .append_item(create_text_item(&value_bytes))
                            .unwrap();
                        let next_key = ModelKey::WholeNumber(model_array.next_key.unwrap_or(0));
                        model_array.set_element(next_key, value_bytes);
                    }
                    3..=5 => {
                        let (array_value, model_array) = &mut array_items[array_index];
                        set_element(array_value, &model_key, &value_bytes);
                        model_array.set_element(model_key, value_bytes);
                    }
                    6..=7 => {
                        let (array_value, model_array) = &mut array_items[array_index];
                        array_value.remove_item(model_key.view_key()).unwrap();
                        model_array
                            .element_items
                            .retain(|(own_key, _)| *own_key != model_key);
                    }
                    8 if array_items.len() < 5 => {
                        let array_copy = array_items[array_index].clone();
                        array_items.push(array_copy);
                    }
                    _ if array_items.len() > 1 => {
                        array_items.swap_remove(array_index);
                    }
                    _ => {}
                }
                if step_number % 20 == 0 {
                    for (array_value, model_array) in &array_items {
                        check_same(array_value, model_array);
                    }
                }
            }
            for (array_value, model_array) in &array_items {
                check_same(array_value, model_array);
            }
        }
        // Every key, value and block is given back.
        release_kept_blocks();
        assert_eq!(count_thread_bytes(), bytes_before);
    }

    /// A table of thousands of keys, more than the places kept for the
    /// keys of all tables: elements written, read and taken out by the
    /// ways that hash a key once, in a table of its own and in copies.
    /// The last table grows past the most places a table may use and
    /// still look among those places ([`MOST_HINTED_PLACES`]).
    #[test]
    fn does_what_a_large_table_does() {
        let bytes_before = count_thread_bytes();
        let mut most_places = 0;
        for (start_number, key_range) in [(1, 3000), (2, 1500), (3, 20_000), (4, 40_000)] {
            let step_count = if key_range > 20_000 { 80_000 } else { 30_000 };
            let mut number_source =
                NumberSource(u64::wrapping_mul(start_number, 0x9E37_79B9_7F4A_7C15));
            let mut array_value = ArrayValue::create_empty();
            let mut model_array = ModelArray::default();
            let mut kept_copy = None;
            for step_number in 0..step_count {
                let key_number = number_source.pick_below(key_range);
                // Whole numbers only at first, in the first table; strings
                // only in the second; both in the others.
                let is_text = match start_number {
                    1 => step_number > 12_000 && number_source.pick_below(2) == 0,
                    2 => true,
                    _ => number_source.pick_below(2) == 0,
                };
                let model_key = if is_text {
                    ModelKey::TextBytes(format!("key {key_number}").into_bytes())
                } else {
                    ModelKey::WholeNumber(key_number as i64 * 7 - 3)
                };
                let value_bytes = format!("value {step_number}").into_bytes();
                match (number_source.pick_below(8), &model_key) {
                    (0..=3, ModelKey::WholeNumber(key_number)) => {
                        // Where the table does it in place, else the long way.
                        let stored_item = create_text_item(&value_bytes);
                        if let Err(stored_item) =
                            array_value.store_number_item(*key_number, stored_item)
                        {
                            array_value
                                .set_item(model_key.view_key(), || None, stored_item)
                                .unwrap();
                        }
                        model_array.set_element(model_key, value_bytes);
                    }
                    (0..=3, ModelKey::TextBytes(_)) => {
                        set_element(&mut array_value, &model_key, &value_bytes);
                        model_array.set_element(model_key, value_bytes);
                    }
                    (4..=5, _) => {
                        let is_removed = match &model_key {
                            ModelKey::WholeNumber(key_number) => {
                                array_value.remove_number_item(*key_number)
                            }
                            ModelKey::TextBytes(key_bytes) => {
                                array_value.remove_text_item(super::ByteKey::create_key(key_bytes))
                            }
                        };
                        if !is_removed {
                            array_value.remove_item(model_key.view_key()).unwrap();
                        }
                        model_array
                            .element_items
                            .retain(|(own_key, _)| *own_key != model_key);
                    }
                    (6, _) => {
                        // Read twice: by its hash, then where it was found.
                        let model_value = model_array
                            .element_items
                            .iter()
                            .find(|(own_key, _)| *own_key == model_key)
                            .map(|(_, own_value)| own_value.as_slice());
                        for _ in 0..2 {
                            let found_value = array_value
                                .find_view()
                                .find_item(model_key.view_key())
                                .map(|item_value| match item_value {
                                    ScriptValue::TextString(text_value) => text_value.find_bytes(),
                                    _ => panic!("a string was written"),
                                });
                            assert_eq!(found_value, model_value);
                        }
                    }
                    _ if step_number % 5000 == 4999 => {
                        // A copy keeps what the table had, whatever is
                        // written and taken out after it.
                        if let Some((copied_array, copied_model)) =
                            kept_copy.replace((array_value.clone(), model_array.clone()))
                        {
                            check_same(&copied_array, &copied_model);
                        }
                    }
                    _ => {}
                }
                if step_number % 7500 == 7499 {
                    check_same(&array_value, &model_array);
                }
                most_places = most_places.max(array_value.find_view().count_places());
            }
            check_same(&array_value, &model_array);
            if let Some((copied_array, copied_model)) = kept_copy {
                check_same(&copied_array, &copied_model);
            }
        }
        // Both kinds of remembered places were used: those of all tables
        // and those of the large ones.
        assert!(most_places > super::MOST_HINTED_PLACES as usize);
        release_kept_blocks();
        assert_eq!(count_thread_bytes(), bytes_before);
    }

    /// Tables of thousands of keys, of which a few are asked for again and
    /// again, there or not, taken out and written again, copied and let go
    /// of: what a search remembers of the last key a table did not have
    /// is never wrong. The same steps on a map of Rust's say what is
    /// right.
    #[test]
    fn remembers_missing_keys_of_large_tables() {
        use super::{ByteKey, HeldKey};
        use crate::script_value::TextValue;
        let mut table_items = vec![(ArrayValue::create_empty(), std::collections::HashMap::new())];
        let mut random_state = 0x2545_F491_4F6C_DD1Du64;
        let mut pick_below = |number_limit: u64| {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            (random_state >> 11) % number_limit
        };
        // Keys of 3 to 15 bytes, so packed ones and others; whole numbers
        // take places of the same index.
        let create_key = |key_number: u64| {
            let mut key_bytes = format!("k{key_number}").into_bytes();
            key_bytes.resize(key_bytes.len() + (key_number % 11) as usize, b'x');
            key_bytes
        };
        let mut asked_number = 0;
        for turn_index in 0..60_000u64 {
            let table_index = pick_below(table_items.len() as u64) as usize;
            let table_count = table_items.len();
            let (array_value, model_items) = &mut table_items[table_index];
            // Most often the key asked for just before.
            if pick_below(3) == 0 {
                asked_number = pick_below(6_000);
            }
            let key_bytes = create_key(asked_number);
            let key_text = TextValue::copy_bytes(&key_bytes).expect("room");
            let held_key = HeldKey::create_key(&key_text).expect("a short key");
            match pick_below(if turn_index < 6_000 { 4 } else { 12 }) {
                0..=3 => {
                    let item_value = ScriptValue::IntegerNumber(turn_index as i64);
                    let array_key = ArrayKey::TextKey(&key_bytes);
                    let create_text = || create_text_key(&key_bytes);
                    array_value
                        .set_item(array_key, create_text, item_value)
                        .expect("room");
                    model_items.insert(key_bytes.clone(), turn_index as i64);
                }
                4 => {
                    array_value.make_own().expect("room");
                    assert!(array_value.remove_text_item(held_key));
                    model_items.remove(&key_bytes);
                }
                5 => {
                    let array_key = ArrayKey::WholeNumber(asked_number as i64);
                    let item_value = ScriptValue::IntegerNumber(turn_index as i64);
                    array_value
                        .set_item(array_key, || None, item_value)
                        .expect("room");
                    let number_name = asked_number.to_string().into_bytes();
                    model_items.insert(number_name, turn_index as i64);
                }
                6 if turn_index % 50 == 0 && table_count < 4 => {
                    let copied_table = (array_value.clone(), model_items.clone());
                    table_items.push(copied_table);
                    continue;
                }
                7 if turn_index % 90 == 0 && table_count > 1 => {
                    table_items.swap_remove(table_index);
                    continue;
                }
                _ => {}
            }
            let array_view = array_value.find_view();
            let right_value = model_items.get(&key_bytes).copied();
            for found_item in [
                array_view.find_held_text(held_key),
                array_view.find_text_quickly(&key_bytes),
                array_view.find_item(ArrayKey::TextKey(&key_bytes)),
            ] {
                assert_eq!(found_item.and_then(ScriptValue::read_whole), right_value);
            }
            let byte_key = ByteKey::create_key(&key_bytes);
            if let Some(found_item) = array_value.search_own_text(byte_key) {
                assert_eq!(found_item.is_ok(), right_value.is_some());
            }
            assert_eq!(array_value.find_view().count_elements(), model_items.len());
        }
        assert!(
            table_items
                .iter()
                .any(|(_, model_items)| model_items.len() > 2_000)
        );
        for (array_value, model_items) in &table_items {
            for (key_bytes, right_value) in model_items {
                let array_key = crate::value_rules::find_text_key(key_bytes);
                let found_item = array_value.find_view().find_item(array_key);
                assert_eq!(
                    found_item.and_then(ScriptValue::read_whole),
                    Some(*right_value)
                );
            }
        }
    }

    /// A string looked for as the interpreter holds it is hashed, and kept
    /// a place for, as by its bytes, and found in the same tables.
    #[test]
    fn finds_held_strings_like_their_bytes() {
        use super::{ByteKey, HeldKey, SearchedKey, ValueView, find_hash_seed};
        use crate::script_value::TextValue;
        let hash_seed = find_hash_seed();
        let mut array_value = ArrayValue::create_empty();
        let mut held_count = 0;
        for text_length in 0..20 {
            for last_byte in [b'a', b'0', 0, 0xFF] {
                let mut key_bytes = vec![b'k'; text_length];
                if let Some(changed_byte) = key_bytes.last_mut() {
                    *changed_byte = last_byte;
                }
                let key_text = TextValue::create_joined(&key_bytes, b"").expect("room");
                let Some(held_key) = HeldKey::create_key(&key_text) else {
                    let starts_low = key_bytes
                        .first()
                        .is_none_or(|first_byte| *first_byte <= b'9');
                    assert!(text_length > 16 || starts_low);
                    continue;
                };
                held_count += 1;
                let shown_key = &key_bytes[..];
                let byte_key = ByteKey::create_key(shown_key);
                assert_eq!(held_key.hash_key(hash_seed), byte_key.hash_key(hash_seed));
                assert_eq!(held_key.read_word(), byte_key.read_word());
                assert!(array_value.find_view().find_held_text(held_key).is_none());
                array_value
                    .set_item(
                        ArrayKey::TextKey(shown_key),
                        || create_text_key(shown_key),
                        create_text_item(shown_key),
                    )
                    .expect("room");
                let found_item = array_value.find_view().find_held_text(held_key);
                let ValueView::TextBytes(found_bytes) = found_item.expect("found").view_value()
                else {
                    panic!("a string was written");
                };
                assert_eq!(found_bytes, shown_key);
            }
        }
        assert!(held_count > 40);
        assert_eq!(array_value.find_view().count_elements(), held_count);
    }

    /// Epic 18's rule for large arrays: nothing nphp keeps of the places
    /// of keys has as many places as a large table has keys (10,000).
    #[test]
    fn keeps_fewer_places_than_a_large_table_has_keys() {
        assert!(crate::array_items::find_number_hints().len() < 10_000);
        assert!(crate::array_items::find_recent_places().len() < 10_000);
        // A table of 100,000 keys looks among neither kind of the places
        // of all tables; one of 10,000 does not for the strings a script
        // works out.
        const { assert!(super::MOST_HINTED_PLACES < 100_000 && super::MOST_TEXT_HINTED_PLACES < 10_000) };
    }

    #[test]
    fn copies_keep_their_own_keys() {
        let bytes_before = count_thread_bytes();
        let mut first_array = ArrayValue::create_empty();
        let long_key = ModelKey::TextBytes(vec![b'k'; 100]);
        set_element(&mut first_array, &long_key, b"one");
        let mut second_array = first_array.clone();
        set_element(&mut second_array, &long_key, b"two");
        drop(first_array);
        assert_eq!(
            second_array.find_view().find_place_key(0),
            long_key.view_key()
        );
        drop(second_array);
        release_kept_blocks();
        assert_eq!(count_thread_bytes(), bytes_before);
    }

    #[test]
    fn keeps_a_list_as_small_as_its_values() {
        let mut number_list = ArrayValue::create_empty();
        for whole_number in 0..1_000 {
            number_list
                .append_item(ScriptValue::IntegerNumber(whole_number))
                .unwrap();
        }
        let list_view = number_list.find_view();
        assert!(list_view.is_list());
        assert_eq!(list_view.find_header().room_count, 1_024);
        assert_eq!(find_block_size(false, 1_024), 32 + 16 * 1_024);
        // A table's places take 28 bytes, and its index a byte each up to
        // 128 of them.
        assert_eq!(
            find_block_size(true, 8),
            32 + TABLE_PLACE_SIZE * 8 + find_index_count(8) as usize
        );
    }

    #[test]
    fn refuses_a_key_past_the_last_one() {
        let mut full_array = ArrayValue::create_empty();
        set_element(
            &mut full_array,
            &ModelKey::WholeNumber(i64::MAX),
            b"the last",
        );
        assert_eq!(
            full_array.append_item(ScriptValue::NullValue),
            Err(ArrayFailure::NextKeyTaken)
        );
        // Below 0, the next key is one more, as since PHP 8.3.
        let mut low_array = ArrayValue::create_empty();
        set_element(&mut low_array, &ModelKey::WholeNumber(-5), b"low");
        low_array.append_item(ScriptValue::NullValue).unwrap();
        assert_eq!(
            low_array.find_view().find_place_key(1),
            ArrayKey::WholeNumber(-4)
        );
    }

    #[test]
    fn frees_and_counts_a_million_arrays_deep() {
        let bytes_before = count_thread_bytes();
        let mut outer_array = ArrayValue::create_empty();
        for _ in 0..1_000_000 {
            let mut next_array = ArrayValue::create_with_room(false, 1).unwrap();
            next_array
                .append_item(ScriptValue::ArrayItems(outer_array))
                .unwrap();
            outer_array = next_array;
        }
        assert_eq!(
            count_all_elements(outer_array.find_view(), || ()),
            1_000_000
        );
        drop(outer_array);
        release_kept_blocks();
        assert_eq!(count_thread_bytes(), bytes_before);
    }
}
