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
