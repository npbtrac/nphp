//! A fast hash for the engine's own lookup tables (array keys, function,
//! class and property names).
//!
//! Rust's default hasher (SipHash-1-3) resists hash flooding, at a cost of
//! several rounds per word: in a PHP request, which looks up array keys
//! and names all the time, that is a measurable part of the run time.
//! php-src hashes with DJBX33A, which has no defence either; PHP limits
//! what a request can feed it (`max_input_vars`) instead. This hasher is
//! the "Fx" hash rustc uses: one rotate, xor and multiply per word.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// A `HashMap` with the fast hasher.
pub type FastHashMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

/// A `HashSet` with the fast hasher.
pub type FastHashSet<K> = HashSet<K, BuildHasherDefault<FastHasher>>;

/// The hasher's state: one word.
#[derive(Default, Clone, Copy)]
pub struct FastHasher {
    hash_state: u64,
}

impl FastHasher {
    #[inline]
    fn add_word(&mut self, word_value: u64) {
        self.hash_state = (self.hash_state.rotate_left(5) ^ word_value).wrapping_mul(HASH_SEED);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, byte_slice: &[u8]) {
        let (word_chunks, remainder_bytes) = byte_slice.as_chunks::<8>();
        for word_bytes in word_chunks {
            self.add_word(u64::from_le_bytes(*word_bytes));
        }
        if !remainder_bytes.is_empty() {
            let mut word_bytes = [0u8; 8];
            word_bytes[..remainder_bytes.len()].copy_from_slice(remainder_bytes);
            // The length keeps "a" and "a\0" apart.
            self.add_word(u64::from_le_bytes(word_bytes) ^ ((remainder_bytes.len() as u64) << 59));
        }
    }

    #[inline]
    fn write_u8(&mut self, byte_value: u8) {
        self.add_word(u64::from(byte_value));
    }

    #[inline]
    fn write_u32(&mut self, word_value: u32) {
        self.add_word(u64::from(word_value));
    }

    #[inline]
    fn write_u64(&mut self, word_value: u64) {
        self.add_word(word_value);
    }

    #[inline]
    fn write_usize(&mut self, word_value: usize) {
        self.add_word(word_value as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        // The multiply leaves the best bits at the top; the table indexes
        // with the low bits.
        self.hash_state.rotate_left(26)
    }
}

const HASH_SEED: u64 = 0xf135_7aea_2e62_a9c5;

#[cfg(test)]
mod tests {
    use super::*;

    fn hash_bytes(byte_slice: &[u8]) -> u64 {
        let mut fast_hasher = FastHasher::default();
        fast_hasher.write(byte_slice);
        fast_hasher.finish()
    }

    #[test]
    fn test_different_keys_hash_apart() {
        assert_ne!(hash_bytes(b"a"), hash_bytes(b"a\0"));
        assert_ne!(hash_bytes(b"post_title"), hash_bytes(b"post_titlf"));
        let mut key_map: FastHashMap<Vec<u8>, usize> = FastHashMap::default();
        for key_number in 0..10_000 {
            key_map.insert(format!("key{key_number}").into_bytes(), key_number);
        }
        assert_eq!(key_map.get(b"key1234".as_slice()), Some(&1234));
        assert_eq!(key_map.len(), 10_000);
    }
}
