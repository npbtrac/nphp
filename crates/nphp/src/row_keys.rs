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

/// Where the last row searched has the key. It stays in memory, as
/// [`keep_row_place`] gets its address: there are more numbers than the
/// processor's registers hold, and a loop only compares with them.
#[derive(Clone, Copy)]
struct RowPlace {
    /// The key as its table keeps it; 0, which no key is, until a search
    /// finds one. Of a string of more than 7 bytes it is the address of its
    /// block, which a row that is still there holds.
    key_word: u64,
    /// Its hash, whose highest bit tells a string from a number.
    key_hash: u32,
    room_count: u32,
    place_index: u32,
    /// Where the key, its hash and its value are in the block, in bytes.
    key_offset: u32,
    hash_offset: u32,
    item_offset: u32,
}

impl<'key> RowKey<'key> {
    #[inline(always)]
    pub fn create_key(array_key: ArrayKey<'key>) -> RowKey<'key> {
        RowKey {
            array_key,
            row_place: RowPlace {
                key_word: 0,
                key_hash: 0,
                room_count: 0,
                place_index: 0,
                key_offset: 0,
                hash_offset: 0,
                item_offset: 0,
            },
        }
    }

    /// The value a row has at the key.
    #[inline(always)]
    pub fn find_value<'row>(&mut self, row_view: ArrayView<'row>) -> Option<&'row ItemValue> {
        let row_place = &self.row_place;
        let array_header = row_view.find_header();
        // Safety: a table of the same room has its places where the last
        // one had them, and one that is used has its key, its hash and its
        // value.
        unsafe {
            let block_start = row_view.header_address.as_ptr() as *const u8;
            if array_header.room_count == row_place.room_count
                && array_header.block_form != LIST_FORM
                && row_place.place_index < array_header.used_count
                && *(block_start.add(row_place.key_offset as usize) as *const u64)
                    == row_place.key_word
                && (*(block_start.add(row_place.hash_offset as usize) as *const u32)
                    ^ row_place.key_hash)
                    & TEXT_KEY_FLAG
                    == 0
            {
                let item_value =
                    &*(block_start.add(row_place.item_offset as usize) as *const ItemValue);
                if !item_value.is_unset() {
                    return Some(item_value);
                }
            }
        }
        let place_index = row_view.find_key_place(self.array_key)?;
        keep_row_place(row_view, place_index, &mut self.row_place);
        row_view.find_place_value(place_index)
    }
}

/// Keeps where a row has its key; the last place stays when this one can't
/// be used for another row.
#[inline(never)]
fn keep_row_place(row_view: ArrayView<'_>, place_index: usize, row_place: &mut RowPlace) {
    let array_header = row_view.find_header();
    // No place of a larger row is kept, so that 4 bytes hold each offset.
    if array_header.block_form == LIST_FORM || array_header.room_count > u32::from(u16::MAX) {
        return;
    }
    let room_count = array_header.room_count as usize;
    // Safety: a place of the table that has a key.
    let (key_word, key_hash) = unsafe {
        (
            *row_view.find_keys().add(place_index),
            *row_view.find_hashes().add(place_index),
        )
    };
    // The whole number 0, whose word is that of no key, is searched for in
    // each row.
    if key_word == 0 {
        return;
    }
    let find_offset = |place_offset: usize| (ARRAY_HEADER_SIZE + place_offset) as u32;
    *row_place = RowPlace {
        key_word,
        key_hash,
        room_count: array_header.room_count,
        place_index: place_index as u32,
        key_offset: find_offset(ARRAY_ITEM_SIZE * room_count + 8 * place_index),
        hash_offset: find_offset((ARRAY_ITEM_SIZE + 8) * room_count + 4 * place_index),
        item_offset: find_offset(ARRAY_ITEM_SIZE * place_index),
    };
}
