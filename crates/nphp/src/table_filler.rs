//! A table a function of PHP makes in one go (epic 21, story 1), as
//! `array_count_values` and `array_column` do: nothing else uses it until
//! it is done, so where its keys, hashes and index are is worked out once,
//! and its header is written last.

use super::*;

/// The most room a table starts with: one with more keys grows, as a
/// function can't know how many of its values are the same.
const MOST_FIRST_ROOM: usize = 64;

/// A key as a table keeps it.
#[derive(Clone, Copy)]
pub struct TableKey {
    /// The whole number, or the word of a packed string
    /// ([`crate::key_texts`]).
    key_word: u64,
    key_hash: u32,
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
    used_count: u32,
    /// The last [`ArrayHeader::next_key`] and [`ArrayHeader::key_marks`].
    next_key: i64,
    key_marks: u8,
    hash_seed: (u64, u64),
}

impl TableFiller {
    /// A table with room for some of `most_count` keys; `None` past a
    /// memory limit.
    #[inline(always)]
    pub fn create_filler(most_count: usize) -> Option<TableFiller> {
        let first_room = most_count.clamp(FIRST_ROOM as usize, MOST_FIRST_ROOM);
        let array_value = ArrayValue::create_with_room(true, first_room)?;
        let mut table_filler = TableFiller {
            array_value,
            item_start: core::ptr::null_mut(),
            key_start: core::ptr::null_mut(),
            hash_start: core::ptr::null_mut(),
            index_start: core::ptr::null_mut(),
            index_mask: 0,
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
        self.index_mask = find_index_count(array_view.find_header().room_count) - 1;
    }

    #[inline(always)]
    pub fn hash_number(&self, key_number: i64) -> TableKey {
        TableKey {
            key_word: key_number as u64,
            key_hash: hash_array_key(self.hash_seed, ArrayKey::WholeNumber(key_number)),
        }
    }

    /// The key of a packed string, by its word.
    #[inline(always)]
    pub fn hash_word(&self, key_word: u64) -> TableKey {
        let key_length = key_word as u8 as usize / 2;
        let text_hash =
            NameHasher::hash_packed(self.hash_seed, u128::from(key_word >> 8), key_length);
        TableKey {
            key_word,
            key_hash: (text_hash >> 32) as u32 | TEXT_KEY_FLAG,
        }
    }

    /// The value of a key that is there, or the position of the index its
    /// place goes to.
    #[inline(always)]
    pub fn find_item(&mut self, table_key: TableKey) -> Result<&mut ItemValue, u32> {
        let has_wide_index = self.array_value.find_view().find_header().room_count > MOST_BYTE_ROOM;
        let mut index_position = table_key.key_hash & self.index_mask;
        loop {
            // Safety: the mask keeps the position in the index, whose
            // places are 0 or one more than a place in use. The bit of the
            // hash that says so tells a string from a number.
            unsafe {
                let place_number = if has_wide_index {
                    read_index_place(
                        self.index_start,
                        self.array_value.find_view().find_header().room_count,
                        index_position,
                    )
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
                    return Ok(&mut *self.item_start.add(place_index));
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
        let mut room_count = self.array_value.find_view().find_header().room_count;
        if self.used_count == room_count {
            let Some(new_position) = self.grow_table(table_key) else {
                return false;
            };
            index_position = new_position;
            room_count = self.array_value.find_view().find_header().room_count;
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
                room_count,
                index_position,
                (table_key.key_hash, self.used_count + 1),
            );
            self.used_count += 1;
            // What is let go of when the table is dropped.
            (*self.array_value.header_address.as_ptr()).used_count = self.used_count;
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
        let room_count = self.array_value.find_view().find_header().room_count;
        self.array_value
            .resize_table(find_grown_room(room_count, room_count))
            .ok()?;
        self.find_parts();
        self.find_item(table_key).err()
    }

    /// The table, with no more than twice the room its keys take.
    #[inline(always)]
    pub fn finish_table(self) -> Option<ArrayValue> {
        let mut array_value = self.array_value;
        if self.used_count == 0 {
            return Some(ArrayValue::create_empty());
        }
        // Safety: the header of a table of ours.
        let room_count = unsafe {
            let array_header = array_value.header_address.as_ptr();
            (*array_header).element_count = self.used_count;
            (*array_header).next_key = self.next_key;
            (*array_header).key_marks = self.key_marks;
            (*array_header).room_count
        };
        let fitting_room = find_grown_room(self.used_count - 1, 0);
        if room_count / 2 >= fitting_room {
            array_value.rebuild_block(true, fitting_room).ok()?;
        }
        Some(array_value)
    }
}
