//! Arrays a function of PHP makes in one go (epic 21, story 1), as
//! `array_column` and `array_count_values` do: nothing else uses one until
//! it is done, so where its places, its keys, its hashes and its index are
//! is worked out once, and its header is written last.

use super::*;
use core::hint::select_unpredictable;
use core::mem::MaybeUninit;

/// The positions a [`ValueCounter`] has, as a power of two.
const COUNTER_BITS: u32 = 8;
const COUNTER_SIZE: usize = 1 << COUNTER_BITS;
/// How many values a [`ValueCounter`] takes at most: one byte holds a
/// count.
pub const MOST_COUNTED_ITEMS: usize = 255;

/// The most room a table has whose index has one bit of 64 for each of its
/// positions: which are free is then known with no loop, whose end no
/// processor can guess.
const MOST_MAPPED_ROOM: usize = 42;
const _: () = assert!(
    find_index_count(MOST_MAPPED_ROOM as u32) == 64
        && MOST_MAPPED_ROOM as u32 <= MOST_BYTE_ROOM
        && FIRST_ROOM as usize <= MOST_MAPPED_ROOM
);
/// The lowest bit, with all the copies of it 64 bits have room for, by the
/// logarithm of the index's size.
const COPIED_BITS: [u64; 7] = [
    u64::MAX,
    u64::MAX / 0x3,
    u64::MAX / 0xF,
    u64::MAX / 0xFF,
    u64::MAX / 0xFFFF,
    u64::MAX / 0xFFFF_FFFF,
    1,
];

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
        let (mut key_count, mut differing_bits) = (0, 0);
        for (item_index, item_value) in place_items[..item_count].iter().enumerate() {
            // Safety: below the count, as no more keys than values came
            // before this one; and the words of all were read.
            unsafe {
                let key_word = if IS_TEXT {
                    self.item_words.get_unchecked(item_index).assume_init()
                } else {
                    let Some(item_number) = item_value.view_integer() else {
                        // Something may be counted.
                        self.key_count = usize::MAX;
                        return None;
                    };
                    item_number as u64
                };
                let key_position = Self::find_position::<IS_TEXT>(key_word);
                let position_count = self.key_counts[key_position];
                self.item_words.get_unchecked_mut(key_count).write(key_word);
                key_count += usize::from(position_count == 0);
                self.key_counts[key_position] = position_count + 1;
                if IS_TEXT {
                    let position_word = core::hint::select_unpredictable(
                        position_count == 0,
                        MaybeUninit::new(key_word),
                        self.position_words[key_position],
                    );
                    self.position_words[key_position] = position_word;
                    // Safety: the first one there wrote it.
                    differing_bits |= position_word.assume_init() ^ key_word;
                } else {
                    // Each number below the size has its own position.
                    differing_bits |= key_word / COUNTER_SIZE as u64;
                }
            }
        }
        self.key_count = key_count;
        if IS_TEXT || differing_bits == 0 {
            return (differing_bits == 0).then_some(key_count);
        }
        self.has_own_positions(&place_items[..item_count])
            .then_some(key_count)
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
    pub fn create_table<const IS_TEXT: bool>(&self, key_count: usize) -> Option<TableFiller> {
        let mut table_filler = TableFiller::create_filler(key_count)?;
        if key_count > MOST_MAPPED_ROOM {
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
            return Some(table_filler);
        }
        let index_mask = table_filler.index_mask;
        let copied_bit = COPIED_BITS[(index_mask + 1).trailing_zeros() as usize];
        let hash_seed = table_filler.hash_seed;
        let mut used_positions = 0_u64;
        let mut most_number = i64::MIN;
        for key_index in 0..key_count {
            // Safety: below the count, for which the table has room; its
            // index has at most 64 positions of one byte, and a free one.
            unsafe {
                let (key_word, word_count) = self.read_count::<IS_TEXT>(key_index);
                let key_hash = hash_table_word::<IS_TEXT>(hash_seed, key_word);
                let first_position = key_hash & index_mask;
                let free_positions = (!used_positions).rotate_right(first_position);
                let index_position =
                    (first_position + free_positions.trailing_zeros()) & index_mask;
                used_positions |= copied_bit << index_position;
                table_filler
                    .item_start
                    .add(key_index)
                    .write(ItemValue::create_integer(word_count));
                *table_filler.key_start.add(key_index) = key_word;
                *table_filler.hash_start.add(key_index) = key_hash;
                *table_filler.index_start.add(index_position as usize) = key_index as u8 + 1;
                most_number = most_number.max(key_word as i64);
            }
        }
        table_filler.used_count = key_count as u32;
        table_filler.keep_kind::<IS_TEXT>(most_number);
        Some(table_filler)
    }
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

impl TableKey {
    #[inline(always)]
    fn hash_number(hash_seed: (u64, u64), key_number: i64) -> TableKey {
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
        self.find_word_place::<IS_TEXT>(key_word).is_ok()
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
        let room_count = array_header.room_count;
        let index_mask = find_index_count(room_count) - 1;
        let mut index_position = table_key.key_hash & index_mask;
        loop {
            // Safety: the mask keeps the position in the index, whose
            // places are 0 or one more than a place in use.
            unsafe {
                let place_number =
                    read_index_place(self.find_index(), room_count, index_position) as usize;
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
    /// `key => value` in a small table that is being written, with room for
    /// it: the key hashed once and the index walked once, with nothing
    /// asked about the rest of the array. The value back, with nothing
    /// done, for any other array, and for a key that is neither a whole
    /// number nor a short string that starts with a letter.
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
                return Err(item_value);
            }
            let hash_seed = find_hash_seed();
            let table_key = if let Some(key_number) = key_item.view_integer() {
                TableKey::hash_number(hash_seed, key_number)
            } else if let Some(key_word) = key_item.read_letter_word() {
                TableKey::hash_word(hash_seed, key_word)
            } else {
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
                    if (*item_start.add(place_index)).is_unset() {
                        return Err(item_value);
                    }
                    (*item_start.add(place_index)).write_over(item_value);
                    return Ok(());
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

/// The table being filled. Dropped before [`TableFiller::finish_table`], it
/// lets go of what it holds.
pub struct TableFiller {
    array_value: ArrayValue,
    item_start: *mut ItemValue,
    key_start: *mut u64,
    hash_start: *mut u32,
    index_start: *mut u8,
    index_mask: u32,
    room_count: u32,
    used_count: u32,
    /// The last [`ArrayHeader::next_key`] and [`ArrayHeader::key_marks`].
    next_key: i64,
    key_marks: u8,
    hash_seed: (u64, u64),
}

impl TableFiller {
    /// A table with room for `first_count` keys, which grows for more;
    /// `None` past a memory limit.
    #[inline(always)]
    pub fn create_filler(first_count: usize) -> Option<TableFiller> {
        let first_room = first_count.max(FIRST_ROOM as usize);
        let array_value = ArrayValue::create_given(true, first_room)?;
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
        Some(table_filler)
    }

    #[inline(always)]
    fn find_parts(&mut self) {
        let array_view = self.array_value.find_view();
        self.item_start = array_view.find_items();
        self.key_start = array_view.find_keys();
        self.hash_start = array_view.find_hashes();
        self.index_start = array_view.find_index();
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

    /// Gives each key a use of its value, as writing one after the other
    /// does; `None` past a memory limit. All are whole numbers, or packed
    /// strings when `IS_TEXT`.
    ///
    /// # Safety
    /// There is a value for each key, at an address that stays.
    #[inline(never)]
    pub unsafe fn set_items<const IS_TEXT: bool>(
        &mut self,
        keyed_items: &[(u64, *const ItemValue)],
    ) -> Option<()> {
        // Nothing is written, so the table's marks stay as they are.
        if keyed_items.is_empty() {
            return Some(());
        }
        if self.room_count > MOST_BYTE_ROOM
            || self.used_count as usize + keyed_items.len() > self.room_count as usize
        {
            for &(key_word, item_address) in keyed_items {
                // Safety: the caller's promise.
                let item_value = unsafe { (*item_address).clone() };
                let table_key = self.hash_key::<IS_TEXT>(key_word);
                match self.find_item(table_key) {
                    Ok(held_item) => held_item.write_over(item_value),
                    Err(index_position) => self
                        .add_item(table_key, index_position, item_value)
                        .then_some(())?,
                }
            }
            return Some(());
        }
        let (item_start, key_start, hash_start) =
            (self.item_start, self.key_start, self.hash_start);
        let (index_start, index_mask) = (self.index_start, self.index_mask);
        let hash_seed = self.hash_seed;
        let mut used_count = self.used_count as usize;
        let mut most_number = i64::MIN;
        for &(key_word, item_address) in keyed_items {
            let key_hash = hash_table_word::<IS_TEXT>(hash_seed, key_word);
            let mut index_position = key_hash & index_mask;
            // Safety: the caller's promise; there is room for each key, the
            // index has one byte for each position, and is never full.
            unsafe {
                let item_value = (*item_address).clone();
                loop {
                    let index_place = index_start.add(index_position as usize);
                    let place_number = usize::from(*index_place);
                    if place_number == 0 {
                        item_start.add(used_count).write(item_value);
                        *key_start.add(used_count) = key_word;
                        *hash_start.add(used_count) = key_hash;
                        used_count += 1;
                        *index_place = used_count as u8;
                        break;
                    }
                    if *key_start.add(place_number - 1) == key_word
                        && *hash_start.add(place_number - 1) == key_hash
                    {
                        (*item_start.add(place_number - 1)).write_over(item_value);
                        break;
                    }
                    index_position = (index_position + 1) & index_mask;
                }
            }
            most_number = most_number.max(key_word as i64);
        }
        self.used_count = used_count as u32;
        self.keep_kind::<IS_TEXT>(most_number);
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
