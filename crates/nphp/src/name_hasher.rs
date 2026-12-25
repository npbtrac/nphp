//! How nphp's maps by name find a name: a hash that takes a few
//! multiplications, where the standard library's takes many times more
//! for a short name. Each run of nphp starts it from numbers of its own,
//! so that a script can't be written whose names all meet in one place
//! of a map, as with the standard library's.

use core::hash::Hasher;

#[cfg(not(nphp_runtime))]
pub use process_seed::{NameHashBuilder, find_process_seed};

/// The numbers nphp's process starts its hashes from. (A compiled program
/// keeps its own in its memory: `runtime/array_items.rs`.)
#[cfg(not(nphp_runtime))]
mod process_seed {
    use std::hash::{BuildHasher, RandomState};
    use std::sync::OnceLock;

    use super::NameHasher;

    /// Random numbers, the same for every map of the process.
    static SEED_NUMBERS: OnceLock<(u64, u64)> = OnceLock::new();

    #[inline(always)]
    pub fn find_process_seed() -> (u64, u64) {
        *SEED_NUMBERS.get_or_init(|| {
            let random_state = RandomState::new();
            (
                random_state.hash_one(1u64),
                // Odd: a multiplication by it loses nothing.
                random_state.hash_one(2u64) | 1,
            )
        })
    }

    /// Starts the hash of a key.
    #[derive(Debug, Clone, Copy)]
    pub struct NameHashBuilder {
        seed_numbers: (u64, u64),
    }

    impl Default for NameHashBuilder {
        fn default() -> NameHashBuilder {
            NameHashBuilder {
                seed_numbers: find_process_seed(),
            }
        }
    }

    impl BuildHasher for NameHashBuilder {
        type Hasher = NameHasher;

        #[inline]
        fn build_hasher(&self) -> NameHasher {
            NameHasher::create_hasher(self.seed_numbers)
        }
    }
}

/// The hash of a key, as it is read.
#[derive(Debug, Clone, Copy)]
pub struct NameHasher {
    hash_state: u64,
    fold_number: u64,
}

impl NameHasher {
    #[inline(always)]
    pub fn create_hasher(seed_numbers: (u64, u64)) -> NameHasher {
        NameHasher {
            hash_state: seed_numbers.0,
            fold_number: seed_numbers.1,
        }
    }

    /// The hash of a string alone.
    #[inline(always)]
    pub fn hash_bytes(seed_numbers: (u64, u64), key_bytes: &[u8]) -> u64 {
        let mut name_hasher = NameHasher::create_hasher(seed_numbers);
        name_hasher.write(key_bytes);
        name_hasher.finish()
    }

    /// [`Self::hash_bytes`] of a string of at most 16 bytes given as one
    /// number, its first byte the lowest and 0 past its last: the same
    /// hash, with no byte of the string read from memory again.
    #[allow(dead_code)]
    #[inline(always)]
    pub fn hash_packed(seed_numbers: (u64, u64), packed_bytes: u128, byte_count: usize) -> u64 {
        let mut name_hasher = NameHasher::create_hasher(seed_numbers);
        let read_from = |byte_offset: usize| (packed_bytes >> ((8 * byte_offset) & 127)) as u64;
        if byte_count >= 8 {
            name_hasher.fold_numbers(
                packed_bytes as u64,
                read_from(byte_count - 8) ^ byte_count as u64,
            );
        } else {
            let short_number = if byte_count >= 4 {
                u64::from(packed_bytes as u32) | read_from(byte_count - 4) << 32
            } else if byte_count > 0 {
                (packed_bytes as u64 & 0xFF) << 16
                    | (read_from(byte_count / 2) & 0xFF) << 8
                    | read_from(byte_count - 1)
            } else {
                0
            };
            name_hasher.fold_numbers(short_number, byte_count as u64);
        }
        name_hasher.finish()
    }

    /// Mixes 16 bytes into the hash: both halves of a product of 128
    /// bits, each number changed first by one nobody outside knows.
    #[inline]
    fn fold_numbers(&mut self, first_number: u64, second_number: u64) {
        let number_product = u128::from(self.hash_state ^ first_number)
            * u128::from(self.fold_number ^ second_number);
        self.hash_state = (number_product as u64)
            ^ ((number_product >> 64) as u64)
            ^ self.hash_state.rotate_left(23);
    }
}

impl Hasher for NameHasher {
    #[inline]
    fn write(&mut self, key_bytes: &[u8]) {
        let byte_count = key_bytes.len();
        let read_number = |byte_offset: usize| {
            u64::from_le_bytes(
                key_bytes[byte_offset..byte_offset + 8]
                    .try_into()
                    .expect("8 bytes"),
            )
        };
        // The length goes in too: the last bytes may be read twice.
        if byte_count >= 8 {
            let mut byte_offset = 0;
            while byte_offset + 16 < byte_count {
                self.fold_numbers(read_number(byte_offset), read_number(byte_offset + 8));
                byte_offset += 16;
            }
            self.fold_numbers(
                read_number(byte_offset.min(byte_count - 8)),
                read_number(byte_count - 8) ^ byte_count as u64,
            );
        } else {
            // Read with no copy, so with no call: two pieces of 4 bytes
            // that overlap, or three bytes. With the length, they are all
            // of the key, so two keys never give the same numbers.
            let short_number = if byte_count >= 4 {
                let read_quarter = |byte_offset: usize| {
                    u64::from(u32::from_le_bytes(
                        key_bytes[byte_offset..byte_offset + 4]
                            .try_into()
                            .expect("4 bytes"),
                    ))
                };
                read_quarter(0) | read_quarter(byte_count - 4) << 32
            } else if byte_count > 0 {
                u64::from(key_bytes[0]) << 16
                    | u64::from(key_bytes[byte_count / 2]) << 8
                    | u64::from(key_bytes[byte_count - 1])
            } else {
                0
            };
            self.fold_numbers(short_number, byte_count as u64);
        }
    }

    #[inline]
    fn write_u8(&mut self, key_number: u8) {
        self.write_u64(u64::from(key_number));
    }

    #[inline]
    fn write_u32(&mut self, key_number: u32) {
        self.write_u64(u64::from(key_number));
    }

    #[inline]
    fn write_u64(&mut self, key_number: u64) {
        self.fold_numbers(key_number, 0);
    }

    #[inline]
    fn write_usize(&mut self, key_number: usize) {
        self.write_u64(key_number as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash_state
    }
}

#[cfg(test)]
mod name_hasher_tests {
    use super::NameHashBuilder;
    use std::collections::HashSet;
    use std::hash::BuildHasher;

    /// Names that differ little have hashes that differ, in the bits a
    /// map uses (the lowest and the highest) too.
    #[test]
    fn spreads_like_names() {
        let hash_builder = NameHashBuilder::default();
        let mut full_hashes = HashSet::new();
        let mut low_counts = [0usize; 256];
        let mut high_counts = [0usize; 128];
        for name_index in 0..100_000u32 {
            let name_hash = hash_builder.hash_one(format!("name_{name_index}"));
            full_hashes.insert(name_hash);
            low_counts[(name_hash & 255) as usize] += 1;
            high_counts[(name_hash >> 57) as usize] += 1;
        }
        assert_eq!(full_hashes.len(), 100_000);
        assert!(low_counts.iter().all(|&count| (250..550).contains(&count)));
        assert!(
            high_counts
                .iter()
                .all(|&count| (550..1050).contains(&count))
        );
        // Every length, and the same bytes with another length.
        let zero_hashes: HashSet<u64> = (0..100)
            .map(|byte_count| hash_builder.hash_one(vec![0u8; byte_count].as_slice()))
            .collect();
        assert_eq!(zero_hashes.len(), 100);
    }

    /// Keys shorter than 8 bytes, read without a copy, still each have a
    /// hash of their own: every key of up to 7 bytes of three letters, and
    /// every key of two bytes.
    #[test]
    fn keeps_short_keys_apart() {
        let hash_builder = NameHashBuilder::default();
        let mut key_items: Vec<Vec<u8>> = vec![Vec::new()];
        let mut last_items = key_items.clone();
        for _ in 0..7 {
            last_items = last_items
                .iter()
                .flat_map(|key_bytes| {
                    b"abc".map(|key_byte| {
                        let mut longer_key = key_bytes.clone();
                        longer_key.push(key_byte);
                        longer_key
                    })
                })
                .collect();
            key_items.extend(last_items.iter().cloned());
        }
        for first_byte in 0..=255u8 {
            for second_byte in 0..=255u8 {
                key_items.push(vec![first_byte, second_byte]);
            }
        }
        key_items.sort();
        key_items.dedup();
        let short_hashes: HashSet<u64> = key_items
            .iter()
            .map(|key_bytes| hash_builder.hash_one(key_bytes.as_slice()))
            .collect();
        assert_eq!(short_hashes.len(), key_items.len());
    }
}
