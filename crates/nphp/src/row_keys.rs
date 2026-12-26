//! The element many arrays have at one key, as rows have it (epic 21,
//! story 1): at the place of a block it had in the row before, looked at
//! with no search, as most rows were made by the same line.

use super::*;

/// A key looked for in one row after the other.
#[derive(Clone, Copy)]
pub struct RowKey<'key> {
    array_key: ArrayKey<'key>,
    row_place: RowPlace,
}

/// Where the last row searched has the key. A loop over the rows that are
/// like it has it by value, with nothing written, so that the processor's
/// registers hold it.
#[derive(Clone, Copy)]
pub struct RowPlace {
    /// The key as its table keeps it. Of a string of more than 7 bytes it
    /// is the address of its block, which a row that is still there holds.
    key_word: u64,
    /// Its hash, which tells a string from a number, as the word alone does
    /// not.
    key_hash: u32,
    /// How many places the row uses and has room for, as they are in its
    /// header; what no row has until a search finds the key.
    size_word: u64,
    /// Where the key, its hash and its value are in the block, in bytes.
    key_offset: u32,
    hash_offset: u32,
    item_offset: u32,
}

/// [`RowPlace::size_word`] of a row that uses more places than it has.
const NO_ROW_SIZE: u64 = u32::MAX as u64;
const _: () = assert!(ROOM_COUNT_OFFSET == USED_COUNT_OFFSET + 4);

#[inline(always)]
fn read_size_word(row_view: ArrayView<'_>) -> u64 {
    // Safety: two fields of the block's header.
    unsafe {
        let block_start = row_view.header_address.as_ptr() as *const u8;
        (block_start.add(USED_COUNT_OFFSET) as *const u64).read_unaligned()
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

/// The places of the keys in the first row, when every row is a table with
/// as many places and no element taken out that has these keys there too,
/// nothing in it is a reference, and what each has at the first key is of
/// one type. The keys of a row are all strings, or all whole numbers, so
/// that a row takes a few compares, none of which the processor guesses
/// wrong.
#[inline(always)]
pub fn find_row_places<const KEY_COUNT: usize>(
    place_items: &[ItemValue],
    row_keys: [ArrayKey<'_>; KEY_COUNT],
) -> Option<[usize; KEY_COUNT]> {
    let first_row = place_items.first()?.view_array()?;
    let array_header = first_row.find_header();
    if !has_plain_table(array_header)
        || array_header.element_count != array_header.used_count
        || !matches!(array_header.key_marks, NUMBER_KEYS_MARK | TEXT_KEYS_MARK)
    {
        return None;
    }
    let room_count = array_header.room_count;
    let keys_offset = ARRAY_HEADER_SIZE + ARRAY_ITEM_SIZE * room_count as usize;
    let mut key_places = [0; KEY_COUNT];
    // The word of each key, and where it is in a row, in bytes.
    let mut key_words = [(0, 0); KEY_COUNT];
    for (key_index, row_key) in row_keys.into_iter().enumerate() {
        let key_place = find_row_place(first_row, row_key)?;
        key_places[key_index] = key_place;
        // Safety: a place in use.
        let key_word = unsafe { *first_row.find_keys().add(key_place) };
        key_words[key_index] = (key_word, keys_offset + 8 * key_place);
    }
    let first_place = *key_places.first()?;
    let first_type = first_row.find_place_value(first_place)?.read_type();
    // Safety: fields of the header, those side by side at once, of each
    // row; then, in a table with as much room as the first one, the places
    // of its keys and their values, which are used in both.
    unsafe {
        let first_words = read_shape_words(first_row);
        for row_item in place_items {
            let row_view = row_item.view_own_array()?;
            let (form_word, room_word) = read_shape_words(row_view);
            // One jump for all of them: a row takes few.
            if (form_word ^ first_words.0) & KEPT_SHAPE_BITS | (room_word ^ first_words.1) != 0 {
                return None;
            }
            let block_start = row_view.header_address.as_ptr() as *const u8;
            for (key_word, key_offset) in key_words {
                if *(block_start.add(key_offset) as *const u64) != key_word {
                    return None;
                }
            }
            if (*row_view.find_items().add(first_place)).read_type() != first_type {
                return None;
            }
        }
    }
    Some(key_places)
}

/// What rows that one line made have alike in the first word of
/// [`read_shape_words`]: all but the collector's byte, and how a table was
/// hashed, which changes with the first write to it.
const KEPT_SHAPE_BITS: u64 = !(0xFF00_0000 | (WRITTEN_BIT as u64) << 8);

/// The header from the block's kind to its room: its form, what is known
/// of its keys, and how many elements there are; then how many places are
/// used, and how many there are.
#[inline(always)]
fn read_shape_words(row_view: ArrayView<'_>) -> (u64, u64) {
    const SHAPE_OFFSET: usize = BLOCK_FORM_OFFSET - 1;
    const _: () = assert!(
        SHAPE_OFFSET == 4
            && KEY_MARKS_OFFSET == 6
            && ELEMENT_COUNT_OFFSET == 8
            && USED_COUNT_OFFSET == 12
            && ROOM_COUNT_OFFSET == 16
    );
    // Safety: 16 bytes of the block's header.
    unsafe {
        let shape_start = (row_view.header_address.as_ptr() as *const u8).add(SHAPE_OFFSET);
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

/// The place of a key in a table with no element taken out: a short string
/// is looked for among the first ones by its word.
#[inline(always)]
fn find_row_place(row_view: ArrayView<'_>, row_key: ArrayKey<'_>) -> Option<usize> {
    if let ArrayKey::TextKey(key_bytes) = row_key {
        let searched_key = (pack_key_bytes(key_bytes), TEXT_KEY_FLAG);
        let looked_count = row_view.count_places().min(MOST_LOOKED_KEYS);
        // Safety: the places below the count of those used.
        let found_place = (0..looked_count)
            .find(|&key_place| unsafe { read_table_key(row_view, key_place) } == searched_key);
        if found_place.is_some() {
            return found_place;
        }
    }
    row_view.find_key_place(row_key)
}

impl<'key> RowKey<'key> {
    #[inline(always)]
    pub fn create_key(array_key: ArrayKey<'key>) -> RowKey<'key> {
        RowKey {
            array_key,
            row_place: RowPlace {
                key_word: 0,
                key_hash: 0,
                size_word: NO_ROW_SIZE,
                key_offset: 0,
                hash_offset: 0,
                item_offset: 0,
            },
        }
    }

    #[inline(always)]
    pub fn read_place(&self) -> RowPlace {
        self.row_place
    }

    /// The value a row has at the key, looked for in it, and kept as the
    /// place of the next ones; the last place stays when this one can't be
    /// used for another row.
    #[inline(never)]
    pub fn find_value<'row>(&mut self, row_view: ArrayView<'row>) -> Option<&'row ItemValue> {
        let place_index = row_view.find_key_place(self.array_key)?;
        let array_header = row_view.find_header();
        // No place of a larger row is kept, so that 4 bytes hold each
        // offset.
        if has_plain_table(array_header) && array_header.room_count <= u32::from(u16::MAX) {
            let room_count = array_header.room_count as usize;
            let find_offset = |place_offset: usize| (ARRAY_HEADER_SIZE + place_offset) as u32;
            // Safety: a place of the table that has a key.
            let (key_word, key_hash) = unsafe {
                (
                    *row_view.find_keys().add(place_index),
                    *row_view.find_hashes().add(place_index),
                )
            };
            self.row_place = RowPlace {
                key_word,
                key_hash,
                size_word: read_size_word(row_view),
                key_offset: find_offset(ARRAY_ITEM_SIZE * room_count + 8 * place_index),
                hash_offset: find_offset((ARRAY_ITEM_SIZE + 8) * room_count + 4 * place_index),
                item_offset: find_offset(ARRAY_ITEM_SIZE * place_index),
            };
        }
        row_view.find_place_value(place_index)
    }
}

impl RowPlace {
    /// The value a row has at the key, when it is an array with as many
    /// places as the last one, and the key at the same one.
    #[inline(always)]
    pub fn find_same(self, row_item: &ItemValue) -> Option<&ItemValue> {
        let row_view = self.view_same(row_item)?;
        self.read_same(row_view)
    }

    /// [`Self::find_same`] for two keys of one row.
    #[inline(always)]
    pub fn find_same_pair(
        self,
        other_place: RowPlace,
        row_item: &ItemValue,
    ) -> Option<(&ItemValue, &ItemValue)> {
        let row_view = self.view_same(row_item)?;
        if other_place.size_word != self.size_word {
            return None;
        }
        Some((self.read_same(row_view)?, other_place.read_same(row_view)?))
    }

    #[inline(always)]
    fn view_same(self, row_item: &ItemValue) -> Option<ArrayView<'_>> {
        let row_view = row_item.view_array()?;
        (read_size_word(row_view) == self.size_word && has_plain_table(row_view.find_header()))
            .then_some(row_view)
    }

    /// The value at the place, in a table with as many places, when its key
    /// is the same one.
    #[inline(always)]
    fn read_same(self, row_view: ArrayView<'_>) -> Option<&ItemValue> {
        // Safety: a table of the same room has its places where the last
        // one had them, and one that uses as many has a key, a hash and a
        // value at this one.
        unsafe {
            let block_start = row_view.header_address.as_ptr() as *const u8;
            let item_value = &*(block_start.add(self.item_offset as usize) as *const ItemValue);
            (*(block_start.add(self.key_offset as usize) as *const u64) == self.key_word
                && *(block_start.add(self.hash_offset as usize) as *const u32) == self.key_hash
                && !item_value.is_unset())
            .then_some(item_value)
        }
    }
}
