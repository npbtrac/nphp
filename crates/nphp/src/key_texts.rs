//! The strings that are keys of arrays (epic 18, #128; improvement 18.3,
//! #242), written once for both modes as `array_blocks.rs` is. A key of
//! at most [`MOST_PACKED_KEY`] bytes is kept in the 8 bytes a table has
//! for each key: it has no block of its own, and a search that comes to
//! its place reads nothing else to know it. A longer one is the address
//! of its string's block, which the array uses once.
//!
//! A short key is always kept packed, so two keys are the same string
//! exactly when their words are the same, or both are addresses of
//! strings with the same bytes.

use crate::array_items::KeyBlock;
use crate::value_rules::is_same_bytes;

/// How many bytes a key has at most that is kept in the table itself.
pub const MOST_PACKED_KEY: usize = 7;

/// A key's string as a table keeps it: 8 bytes. The lowest one is twice
/// the length and one more for a packed key, whose bytes follow, then
/// zeros; a block's address is even.
#[repr(transparent)]
pub struct KeyText(u64);

/// The word of a packed key: its bytes as one number, the first the
/// lowest and 0 past the last, and how many there are.
#[inline(always)]
pub const fn join_key_word(key_number: u64, key_length: usize) -> u64 {
    key_number << 8 | (2 * key_length as u64 + 1)
}

/// The word of a string's bytes as a packed key; 0 for more bytes than
/// one has. Two pieces of 4 bytes that overlap, or three bytes, are all
/// of them, so nothing is read past them.
#[inline(always)]
pub const fn pack_key_bytes(key_bytes: &[u8]) -> u64 {
    let key_length = key_bytes.len();
    let key_number = if key_length > MOST_PACKED_KEY {
        return 0;
    } else if key_length >= 4 {
        let end_offset = key_length - 4;
        let first_number =
            u32::from_le_bytes([key_bytes[0], key_bytes[1], key_bytes[2], key_bytes[3]]);
        let last_number = u32::from_le_bytes([
            key_bytes[end_offset],
            key_bytes[end_offset + 1],
            key_bytes[end_offset + 2],
            key_bytes[end_offset + 3],
        ]);
        first_number as u64 | (last_number as u64) << (8 * end_offset)
    } else if key_length != 0 {
        let (middle_offset, end_offset) = (key_length / 2, key_length - 1);
        key_bytes[0] as u64
            | (key_bytes[middle_offset] as u64) << (8 * middle_offset)
            | (key_bytes[end_offset] as u64) << (8 * end_offset)
    } else {
        0
    };
    join_key_word(key_number, key_length)
}

/// Whether a word a table keeps for a string key is the key itself.
#[inline(always)]
pub const fn is_packed_word(key_word: u64) -> bool {
    key_word & 1 != 0
}

impl KeyText {
    /// The key of a string's bytes, with a block of its own when it is
    /// not packed; `None` past a memory limit.
    pub fn create_text(key_bytes: &[u8]) -> Option<KeyText> {
        match pack_key_bytes(key_bytes) {
            0 => KeyBlock::copy_bytes(key_bytes).map(KeyText::keep_block),
            key_word => Some(KeyText(key_word)),
        }
    }

    /// The packed key of a word a table has.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn hold_packed(key_word: u64) -> KeyText {
        debug_assert!(is_packed_word(key_word));
        // The lowest bit is what says that the word is no address.
        KeyText(key_word | 1)
    }

    /// The key a string is: packed, or one more use of its block.
    #[inline(always)]
    pub fn share_text(key_block: &KeyBlock) -> KeyText {
        match key_block.pack_word() {
            0 => KeyText::keep_block(key_block.clone()),
            key_word => KeyText(key_word),
        }
    }

    /// The word a table has for a string as its key, when it keeps this
    /// very string: no use of its block is counted.
    #[inline(always)]
    pub fn find_word(key_block: &KeyBlock) -> u64 {
        match key_block.pack_word() {
            0 => read_block_word(key_block),
            key_word => key_word,
        }
    }

    /// This use of a block that is not one of a packed key's string.
    #[inline(always)]
    fn keep_block(key_block: KeyBlock) -> KeyText {
        let block_word = read_block_word(&key_block);
        debug_assert!(!is_packed_word(block_word) && block_word != 0);
        core::mem::forget(key_block);
        KeyText(block_word)
    }

    /// The word as a table keeps it, with the use of a block it stands
    /// for.
    #[inline(always)]
    pub fn into_word(self) -> u64 {
        let key_word = self.0;
        core::mem::forget(self);
        key_word
    }

    /// The word, to compare with others.
    #[inline(always)]
    pub fn read_word(&self) -> u64 {
        self.0
    }

    /// The key's string, when it has a block.
    #[inline(always)]
    pub fn find_block(&self) -> Option<&KeyBlock> {
        // Safety: a word that is no packed key is a block's address, all
        // a string of the mode is, and lives as long as this use of it.
        (!is_packed_word(self.0)).then(|| unsafe { &*(&raw const self.0 as *const KeyBlock) })
    }

    /// The key as a string of the mode: one more use of its block, or a
    /// new one for a packed key; `None` past a memory limit.
    #[inline(always)]
    pub fn read_text(&self) -> Option<KeyBlock> {
        match self.find_block() {
            Some(key_block) => Some(key_block.clone()),
            None => KeyBlock::create_packed(self.0 >> 8, self.count_packed()),
        }
    }

    /// How many bytes a packed key has.
    #[inline(always)]
    fn count_packed(&self) -> usize {
        self.0 as u8 as usize / 2
    }

    #[inline(always)]
    pub fn find_bytes(&self) -> &[u8] {
        match self.find_block() {
            Some(key_block) => key_block.find_bytes(),
            // Safety: the bytes of a packed key follow the lowest byte
            // of its word, 7 at most.
            None => unsafe {
                core::slice::from_raw_parts(
                    (&raw const self.0 as *const u8).add(1),
                    self.count_packed(),
                )
            },
        }
    }

    /// Whether it is the string of these bytes, `key_word` what
    /// [`pack_key_bytes`] gives for them.
    #[inline(always)]
    pub fn is_same_key(&self, key_word: u64, key_bytes: &[u8]) -> bool {
        if key_word != 0 {
            return self.0 == key_word;
        }
        match self.find_block() {
            Some(key_block) => {
                let held_bytes = key_block.find_bytes();
                core::ptr::eq(held_bytes, key_bytes) || is_same_bytes(held_bytes, key_bytes)
            }
            None => false,
        }
    }
}

/// A string of the mode as the address of its block.
#[inline(always)]
fn read_block_word(key_block: &KeyBlock) -> u64 {
    const _: () = assert!(size_of::<KeyBlock>() == 8 && align_of::<KeyBlock>() == 8);
    // Safety: a string of either mode is one address, 8 bytes.
    unsafe { core::mem::transmute_copy::<KeyBlock, u64>(key_block) }
}

impl Clone for KeyText {
    #[inline(always)]
    fn clone(&self) -> KeyText {
        match self.find_block() {
            Some(key_block) => KeyText::keep_block(key_block.clone()),
            None => KeyText(self.0),
        }
    }
}

impl Drop for KeyText {
    #[inline(always)]
    fn drop(&mut self) {
        if !is_packed_word(self.0) {
            // Safety: this use of the block ends, once.
            unsafe { core::ptr::drop_in_place(&raw mut self.0 as *mut KeyBlock) };
        }
    }
}

#[cfg(test)]
mod key_text_tests {
    use super::{KeyText, MOST_PACKED_KEY, is_packed_word, pack_key_bytes};
    use crate::script_value::{TextValue, count_thread_bytes};

    /// Keys of every length, with bytes that are 0 or have their highest
    /// bit: each gives its bytes back, and is the same key as itself only.
    #[test]
    fn keeps_every_key_like_its_bytes() {
        let mut key_items: Vec<Vec<u8>> = vec![Vec::new()];
        for key_length in 1..12 {
            for changed_index in 0..key_length {
                for changed_byte in [0, b'1', 0xFF] {
                    let mut key_bytes = vec![b'k'; key_length];
                    key_bytes[changed_index] = changed_byte;
                    key_items.push(key_bytes);
                }
            }
        }
        let start_bytes = count_thread_bytes();
        let key_texts: Vec<KeyText> = key_items
            .iter()
            .map(|key_bytes| KeyText::create_text(key_bytes).expect("room"))
            .collect();
        for (key_index, key_text) in key_texts.iter().enumerate() {
            let key_bytes = &key_items[key_index][..];
            assert_eq!(key_text.find_bytes(), key_bytes);
            assert_eq!(
                is_packed_word(key_text.read_word()),
                key_bytes.len() <= MOST_PACKED_KEY
            );
            let text_value = key_text.read_text().expect("room");
            assert_eq!(text_value.find_bytes(), key_bytes);
            let shared_key = KeyText::share_text(&text_value);
            assert_eq!(shared_key.find_bytes(), key_bytes);
            assert_eq!(shared_key.read_word(), KeyText::find_word(&text_value));
            assert_eq!(shared_key.clone().find_bytes(), key_bytes);
            for (other_index, other_bytes) in key_items.iter().enumerate() {
                assert_eq!(
                    key_text.is_same_key(pack_key_bytes(other_bytes), other_bytes),
                    key_index == other_index
                );
            }
        }
        // Only the longer ones have a string of their own.
        let block_bytes: usize = key_items
            .iter()
            .map(Vec::len)
            .filter(|key_length| *key_length > MOST_PACKED_KEY)
            .sum();
        assert_eq!(count_thread_bytes() - start_bytes, block_bytes as u64);
        drop(key_texts);
        assert_eq!(count_thread_bytes(), start_bytes);
    }

    /// A string written over keeps bytes of the longer one before it: they
    /// are no part of its key.
    #[test]
    fn packs_only_the_bytes_of_a_string() {
        let mut text_value = TextValue::create_joined(b"longer key", b"").expect("room");
        assert!(text_value.replace_short(&[b"a"], 1));
        assert_eq!(KeyText::find_word(&text_value), pack_key_bytes(b"a"));
    }
}
