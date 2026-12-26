//! Arrays a function of PHP makes in one go (epic 21, story 1), as
//! `array_column` and `array_count_values` do: nothing else uses one until
//! it is done, so where its places, its keys, its hashes and its index are
//! is worked out once, and its header is written last.

use super::*;
use core::mem::MaybeUninit;

/// The positions a [`ValueCounter`] has, as a power of two.
const COUNTER_BITS: u32 = 8;
const COUNTER_SIZE: usize = 1 << COUNTER_BITS;
/// How many values a [`ValueCounter`] takes at most: one byte holds a
/// count, and which value it is.
pub const MOST_COUNTED_ITEMS: usize = 255;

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
            ArrayValue::create_with_room(false, most_count)?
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
/// processor to guess, as it can't know which of them it has seen: it
/// takes the words in one loop, counts them in another, and sees in a
/// third that no two that differ share a position. About 4.6 KiB on the
/// stack while a function runs.
pub struct ValueCounter {
    item_words: [MaybeUninit<u64>; MOST_COUNTED_ITEMS],
    item_count: usize,
}

impl ValueCounter {
    #[inline(always)]
    pub fn create_counter() -> ValueCounter {
        ValueCounter {
            item_words: [MaybeUninit::uninit(); MOST_COUNTED_ITEMS],
            item_count: 0,
        }
    }

    /// Takes the next values, no more than there is room for, in place of
    /// those it has; `false` when one has no word.
    #[inline(always)]
    pub fn take_items(
        &mut self,
        place_items: &[ItemValue],
        read_word: impl Fn(&ItemValue) -> Option<u64>,
    ) -> bool {
        self.item_count = 0;
        for (item_word, item_value) in self.item_words.iter_mut().zip(place_items) {
            let Some(key_word) = read_word(item_value) else {
                return false;
            };
            item_word.write(key_word);
        }
        self.item_count = place_items.len().min(MOST_COUNTED_ITEMS);
        true
    }

    #[inline(always)]
    pub fn read_words(&self) -> &[u64] {
        // Safety: that many are written.
        unsafe {
            core::slice::from_raw_parts(self.item_words.as_ptr().cast::<u64>(), self.item_count)
        }
    }

    /// Gives `add_count` each value that differs, in the order they come,
    /// and how many there are of it, until it gives `None`. `Some(false)`,
    /// with nothing given, when two share a position. `IS_TEXT` says
    /// whether the words are those of packed strings or whole numbers.
    #[inline(always)]
    pub fn count_words<const IS_TEXT: bool>(
        &self,
        mut add_count: impl FnMut(u64, i64, usize) -> Option<()>,
    ) -> Option<bool> {
        let find_position = |key_word: u64| {
            if IS_TEXT {
                (key_word.wrapping_mul(KEPT_PLACE_FACTOR) >> (64 - COUNTER_BITS)) as usize
            } else {
                key_word as usize % COUNTER_SIZE
            }
        };
        let item_words = self.read_words();
        let mut key_counts = [0_u8; COUNTER_SIZE];
        // Which value was the first at a position; one more is written over.
        let mut first_items = [MaybeUninit::<u8>::uninit(); COUNTER_SIZE];
        let mut key_count = 0;
        for (item_index, &key_word) in item_words.iter().enumerate() {
            let position_count = &mut key_counts[find_position(key_word)];
            // No more keys than items came before this one.
            first_items[key_count % COUNTER_SIZE].write(item_index as u8);
            key_count += usize::from(*position_count == 0);
            *position_count += 1;
        }
        let mut position_words = [MaybeUninit::<u64>::uninit(); COUNTER_SIZE];
        // Safety: the first `key_count` are written, each with the index of
        // a value.
        let read_key = |key_index: usize| unsafe {
            *item_words.get_unchecked(usize::from(
                first_items.get_unchecked(key_index).assume_init(),
            ))
        };
        for key_index in 0..key_count {
            let key_word = read_key(key_index);
            position_words[find_position(key_word)].write(key_word);
        }
        let differing_bits = item_words.iter().fold(0, |differing_bits, &key_word| {
            // Safety: the first value at each position wrote its word.
            let position_word = unsafe { position_words[find_position(key_word)].assume_init() };
            differing_bits | (position_word ^ key_word)
        });
        if differing_bits != 0 {
            return Some(false);
        }
        for key_index in 0..key_count {
            let key_word = read_key(key_index);
            let word_count = i64::from(key_counts[find_position(key_word)]);
            add_count(key_word, word_count, key_count)?;
        }
        Some(true)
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

impl ArrayView<'_> {
    /// Whether the array has the key of this word, that of a packed string
    /// ([`crate::key_texts`]).
    #[allow(dead_code)]
    #[inline(always)]
    pub fn has_word_key(self, key_word: u64) -> bool {
        let array_header = self.find_header();
        if array_header.block_form == LIST_FORM
            || array_header.key_marks & NUMBER_KEYS_MARK != 0
            || array_header.room_count == 0
        {
            return false;
        }
        let key_hash = TableKey::hash_word(find_hash_seed(), key_word).key_hash;
        let room_count = array_header.room_count;
        let index_mask = find_index_count(room_count) - 1;
        let mut index_position = key_hash & index_mask;
        loop {
            // Safety: the mask keeps the position in the index, whose
            // places are 0 or one more than a place in use.
            unsafe {
                let place_number =
                    read_index_place(self.find_index(), room_count, index_position) as usize;
                if place_number == 0 {
                    return false;
                }
                if *self.find_keys().add(place_number - 1) == key_word
                    && *self.find_hashes().add(place_number - 1) == key_hash
                {
                    return !(*self.find_items().add(place_number - 1)).is_unset();
                }
            }
            index_position = (index_position + 1) & index_mask;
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
        let array_value = ArrayValue::create_with_room(true, first_room)?;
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

    /// Adds a key the table does not have; `false`, with nothing done, with
    /// no room for it. `used_positions` has a bit for each position of a
    /// small index that has a place, all the copies of it that 64 bits have
    /// room for: 0 at first. So the free position is found with no loop,
    /// whose end no processor can guess.
    #[inline(always)]
    pub fn add_new_item(
        &mut self,
        table_key: TableKey,
        item_value: ItemValue,
        used_positions: &mut u64,
    ) -> bool {
        /// The lowest bit's copies, by the logarithm of the index's size.
        const COPIED_BITS: [u64; 7] = [
            u64::MAX,
            u64::MAX / 0x3,
            u64::MAX / 0xF,
            u64::MAX / 0xFF,
            u64::MAX / 0xFFFF,
            u64::MAX / 0xFFFF_FFFF,
            1,
        ];
        if self.used_count >= self.room_count {
            return false;
        }
        let index_mask = self.index_mask;
        let mut index_position = table_key.key_hash & index_mask;
        if let Some(copied_bit) = COPIED_BITS.get(index_mask.count_ones() as usize) {
            let free_positions = (!*used_positions).rotate_right(index_position);
            index_position = (index_position + free_positions.trailing_zeros()) & index_mask;
            *used_positions |= copied_bit << index_position;
        } else {
            // Safety: the mask keeps the position in the index, which has
            // a free one.
            unsafe {
                while read_index_place(self.index_start, self.room_count, index_position) != 0 {
                    index_position = (index_position + 1) & index_mask;
                }
            }
        }
        self.add_item(table_key, index_position, item_value)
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
