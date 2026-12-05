//! PHP's `hash` extension: `hash()`, `hash_hmac()`, incremental hashing
//! with `HashContext`, `hash_pbkdf2()`, `hash_hkdf()` and
//! `hash_equals()`.
//!
//! The cryptographic algorithms come from the RustCrypto crates; the
//! checksums (CRC, Adler, FNV, Jenkins, MurmurHash3) are written here, and
//! xxHash comes from `xxhash-rust`. Snefru, HAVAL and the 4-pass Tiger
//! variants aren't available yet.

mod hash_table;
mod legacy_digest;

use std::cell::RefCell;
use std::rc::Rc;

use digest::DynDigest;
use legacy_digest::{HavalState, LegacyDigest, SnefruState, TigerState};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, ObjectPayload, PhpArray, PhpString, PhpValue, make_string_value,
};

/// The `hash` extension.
pub static HASH_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "hash",
    extension_version: "8.5.13",
    stub_source: include_str!("hash.stub.php"),
    function_items: HASH_FUNCTION_ITEMS,
    method_items: &[],
    class_items: HASH_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const HASH_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("hash", run_hash),
    ("hash_file", run_hash_file),
    ("hash_hmac", run_hash_hmac),
    ("hash_hmac_file", run_hash_hmac_file),
    ("hash_init", run_hash_init),
    ("hash_update", run_hash_update),
    ("hash_update_file", run_hash_update_file),
    ("hash_final", run_hash_final),
    ("hash_copy", run_hash_copy),
    ("hash_algos", run_hash_algos),
    ("hash_hmac_algos", run_hash_hmac_algos),
    ("hash_equals", run_hash_equals),
    ("hash_pbkdf2", run_hash_pbkdf2),
    ("hash_hkdf", run_hash_hkdf),
];

const HASH_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "HashContext",
    create_payload: Some(create_context_payload),
}];

/// `HASH_HMAC`
const HASH_HMAC_FLAG: i64 = 1;

/// A hashing algorithm PHP names.
#[derive(Clone, Copy)]
enum AlgoKind {
    Crypto(fn() -> CryptoDigest, usize, usize),
    Crc32Bzip,
    Crc32Zlib,
    Crc32Castagnoli,
    Adler32,
    Fnv132,
    Fnv1a32,
    Fnv164,
    Fnv1a64,
    Joaat,
    Murmur3a,
    Murmur3c,
    Murmur3f,
    Xxh32,
    Xxh64,
    Xxh3,
    Xxh128,
}

/// A cryptographic hash being computed: a RustCrypto digest, or one of
/// the hashes ported from php-src.
enum CryptoDigest {
    Standard(Box<dyn DynDigest>),
    Legacy(LegacyDigest),
}

impl Clone for CryptoDigest {
    fn clone(&self) -> Self {
        match self {
            CryptoDigest::Standard(digest_state) => {
                CryptoDigest::Standard(digest_state.box_clone())
            }
            CryptoDigest::Legacy(legacy_digest) => CryptoDigest::Legacy(legacy_digest.clone()),
        }
    }
}

impl CryptoDigest {
    fn update_digest(&mut self, input_bytes: &[u8]) {
        match self {
            CryptoDigest::Standard(digest_state) => digest_state.update(input_bytes),
            CryptoDigest::Legacy(legacy_digest) => legacy_digest.update_digest(input_bytes),
        }
    }

    fn finish_digest(self, output_length: usize) -> Vec<u8> {
        match self {
            CryptoDigest::Standard(digest_state) => {
                let mut digest_bytes = digest_state.finalize().to_vec();
                digest_bytes.truncate(output_length);
                digest_bytes
            }
            CryptoDigest::Legacy(legacy_digest) => legacy_digest.finish_digest(output_length),
        }
    }
}

fn make_digest<DigestType: DynDigest + Default + 'static>() -> CryptoDigest {
    CryptoDigest::Standard(Box::new(DigestType::default()))
}

fn make_tiger3_digest() -> CryptoDigest {
    CryptoDigest::Legacy(LegacyDigest::Tiger(TigerState::create_state(3)))
}

fn make_tiger4_digest() -> CryptoDigest {
    CryptoDigest::Legacy(LegacyDigest::Tiger(TigerState::create_state(4)))
}

fn make_snefru_digest() -> CryptoDigest {
    CryptoDigest::Legacy(LegacyDigest::Snefru(SnefruState::default()))
}

fn make_haval_digest<const PASS_COUNT: u32, const OUTPUT_BITS: u32>() -> CryptoDigest {
    CryptoDigest::Legacy(LegacyDigest::Haval(HavalState::create_state(
        PASS_COUNT,
        OUTPUT_BITS,
    )))
}

/// The algorithms in `hash_algos()`'s order: name, kind. A crypto kind
/// holds the digest maker, its block size (for HMAC) and the output
/// length (shorter than the digest's for Tiger's truncated forms).
const ALGO_ITEMS: &[(&str, AlgoKind)] = &[
    ("md2", AlgoKind::Crypto(make_digest::<md2::Md2>, 16, 16)),
    ("md4", AlgoKind::Crypto(make_digest::<md4::Md4>, 64, 16)),
    ("md5", AlgoKind::Crypto(make_digest::<md5::Md5>, 64, 16)),
    ("sha1", AlgoKind::Crypto(make_digest::<sha1::Sha1>, 64, 20)),
    (
        "sha224",
        AlgoKind::Crypto(make_digest::<sha2::Sha224>, 64, 28),
    ),
    (
        "sha256",
        AlgoKind::Crypto(make_digest::<sha2::Sha256>, 64, 32),
    ),
    (
        "sha384",
        AlgoKind::Crypto(make_digest::<sha2::Sha384>, 128, 48),
    ),
    (
        "sha512/224",
        AlgoKind::Crypto(make_digest::<sha2::Sha512_224>, 128, 28),
    ),
    (
        "sha512/256",
        AlgoKind::Crypto(make_digest::<sha2::Sha512_256>, 128, 32),
    ),
    (
        "sha512",
        AlgoKind::Crypto(make_digest::<sha2::Sha512>, 128, 64),
    ),
    (
        "sha3-224",
        AlgoKind::Crypto(make_digest::<sha3::Sha3_224>, 144, 28),
    ),
    (
        "sha3-256",
        AlgoKind::Crypto(make_digest::<sha3::Sha3_256>, 136, 32),
    ),
    (
        "sha3-384",
        AlgoKind::Crypto(make_digest::<sha3::Sha3_384>, 104, 48),
    ),
    (
        "sha3-512",
        AlgoKind::Crypto(make_digest::<sha3::Sha3_512>, 72, 64),
    ),
    (
        "ripemd128",
        AlgoKind::Crypto(make_digest::<ripemd::Ripemd128>, 64, 16),
    ),
    (
        "ripemd160",
        AlgoKind::Crypto(make_digest::<ripemd::Ripemd160>, 64, 20),
    ),
    (
        "ripemd256",
        AlgoKind::Crypto(make_digest::<ripemd::Ripemd256>, 64, 32),
    ),
    (
        "ripemd320",
        AlgoKind::Crypto(make_digest::<ripemd::Ripemd320>, 64, 40),
    ),
    (
        "whirlpool",
        AlgoKind::Crypto(make_digest::<whirlpool::Whirlpool>, 64, 64),
    ),
    ("tiger128,3", AlgoKind::Crypto(make_tiger3_digest, 64, 16)),
    ("tiger160,3", AlgoKind::Crypto(make_tiger3_digest, 64, 20)),
    ("tiger192,3", AlgoKind::Crypto(make_tiger3_digest, 64, 24)),
    ("tiger128,4", AlgoKind::Crypto(make_tiger4_digest, 64, 16)),
    ("tiger160,4", AlgoKind::Crypto(make_tiger4_digest, 64, 20)),
    ("tiger192,4", AlgoKind::Crypto(make_tiger4_digest, 64, 24)),
    ("snefru", AlgoKind::Crypto(make_snefru_digest, 32, 32)),
    ("snefru256", AlgoKind::Crypto(make_snefru_digest, 32, 32)),
    (
        "gost",
        AlgoKind::Crypto(make_digest::<gost94::Gost94Test>, 32, 32),
    ),
    (
        "gost-crypto",
        AlgoKind::Crypto(make_digest::<gost94::Gost94CryptoPro>, 32, 32),
    ),
    ("adler32", AlgoKind::Adler32),
    ("crc32", AlgoKind::Crc32Bzip),
    ("crc32b", AlgoKind::Crc32Zlib),
    ("crc32c", AlgoKind::Crc32Castagnoli),
    ("fnv132", AlgoKind::Fnv132),
    ("fnv1a32", AlgoKind::Fnv1a32),
    ("fnv164", AlgoKind::Fnv164),
    ("fnv1a64", AlgoKind::Fnv1a64),
    ("joaat", AlgoKind::Joaat),
    ("murmur3a", AlgoKind::Murmur3a),
    ("murmur3c", AlgoKind::Murmur3c),
    ("murmur3f", AlgoKind::Murmur3f),
    ("xxh32", AlgoKind::Xxh32),
    ("xxh64", AlgoKind::Xxh64),
    ("xxh3", AlgoKind::Xxh3),
    ("xxh128", AlgoKind::Xxh128),
    (
        "haval128,3",
        AlgoKind::Crypto(make_haval_digest::<3, 128>, 128, 16),
    ),
    (
        "haval160,3",
        AlgoKind::Crypto(make_haval_digest::<3, 160>, 128, 20),
    ),
    (
        "haval192,3",
        AlgoKind::Crypto(make_haval_digest::<3, 192>, 128, 24),
    ),
    (
        "haval224,3",
        AlgoKind::Crypto(make_haval_digest::<3, 224>, 128, 28),
    ),
    (
        "haval256,3",
        AlgoKind::Crypto(make_haval_digest::<3, 256>, 128, 32),
    ),
    (
        "haval128,4",
        AlgoKind::Crypto(make_haval_digest::<4, 128>, 128, 16),
    ),
    (
        "haval160,4",
        AlgoKind::Crypto(make_haval_digest::<4, 160>, 128, 20),
    ),
    (
        "haval192,4",
        AlgoKind::Crypto(make_haval_digest::<4, 192>, 128, 24),
    ),
    (
        "haval224,4",
        AlgoKind::Crypto(make_haval_digest::<4, 224>, 128, 28),
    ),
    (
        "haval256,4",
        AlgoKind::Crypto(make_haval_digest::<4, 256>, 128, 32),
    ),
    (
        "haval128,5",
        AlgoKind::Crypto(make_haval_digest::<5, 128>, 128, 16),
    ),
    (
        "haval160,5",
        AlgoKind::Crypto(make_haval_digest::<5, 160>, 128, 20),
    ),
    (
        "haval192,5",
        AlgoKind::Crypto(make_haval_digest::<5, 192>, 128, 24),
    ),
    (
        "haval224,5",
        AlgoKind::Crypto(make_haval_digest::<5, 224>, 128, 28),
    ),
    (
        "haval256,5",
        AlgoKind::Crypto(make_haval_digest::<5, 256>, 128, 32),
    ),
];

fn find_algo(algo_name: &[u8]) -> Option<AlgoKind> {
    let lower_name = algo_name.to_ascii_lowercase();
    ALGO_ITEMS
        .iter()
        .find(|(item_name, _)| item_name.as_bytes() == lower_name.as_slice())
        .map(|(_, algo_kind)| *algo_kind)
}

/// The state of a hash being computed.
enum HashState {
    Digest(CryptoDigest, usize),
    Checksum(AlgoKind, u64, u64),
    /// MurmurHash3 and xxHash: the input is kept until the end.
    Buffered(AlgoKind, Vec<u8>, HashOption),
}

impl Clone for HashState {
    fn clone(&self) -> Self {
        match self {
            HashState::Digest(digest_state, output_length) => {
                HashState::Digest(digest_state.clone(), *output_length)
            }
            HashState::Checksum(algo_kind, first_value, second_value) => {
                HashState::Checksum(*algo_kind, *first_value, *second_value)
            }
            HashState::Buffered(algo_kind, buffered_bytes, hash_option) => {
                HashState::Buffered(*algo_kind, buffered_bytes.clone(), hash_option.clone())
            }
        }
    }
}

fn crc32_table(polynomial_value: u32, is_reflected: bool) -> [u32; 256] {
    let mut table_items = [0u32; 256];
    for (table_index, table_entry) in table_items.iter_mut().enumerate() {
        let mut crc_value = if is_reflected {
            table_index as u32
        } else {
            (table_index as u32) << 24
        };
        for _ in 0..8 {
            crc_value = if is_reflected {
                if crc_value & 1 != 0 {
                    (crc_value >> 1) ^ polynomial_value
                } else {
                    crc_value >> 1
                }
            } else if crc_value & 0x8000_0000 != 0 {
                (crc_value << 1) ^ polynomial_value
            } else {
                crc_value << 1
            };
        }
        *table_entry = crc_value;
    }
    table_items
}

impl HashState {
    fn create_state(algo_kind: AlgoKind, hash_option: HashOption) -> Self {
        match algo_kind {
            AlgoKind::Crypto(make_state, _, output_length) => {
                HashState::Digest(make_state(), output_length)
            }
            AlgoKind::Crc32Bzip | AlgoKind::Crc32Zlib | AlgoKind::Crc32Castagnoli => {
                HashState::Checksum(algo_kind, u64::from(u32::MAX), 0)
            }
            AlgoKind::Adler32 => HashState::Checksum(algo_kind, 1, 0),
            AlgoKind::Fnv132 | AlgoKind::Fnv1a32 => HashState::Checksum(algo_kind, 0x811c_9dc5, 0),
            AlgoKind::Fnv164 | AlgoKind::Fnv1a64 => {
                HashState::Checksum(algo_kind, 0xcbf2_9ce4_8422_2325, 0)
            }
            AlgoKind::Joaat => HashState::Checksum(algo_kind, 0, 0),
            _ => HashState::Buffered(algo_kind, Vec::new(), hash_option),
        }
    }

    fn update_state(&mut self, input_bytes: &[u8]) {
        match self {
            HashState::Digest(digest_state, _) => digest_state.update_digest(input_bytes),
            HashState::Buffered(_, buffered_bytes, _) => {
                buffered_bytes.extend_from_slice(input_bytes)
            }
            HashState::Checksum(algo_kind, first_value, second_value) => match algo_kind {
                AlgoKind::Crc32Bzip => {
                    let table_items = crc32_table(0x04C1_1DB7, false);
                    let mut crc_value = *first_value as u32;
                    for input_byte in input_bytes {
                        crc_value = (crc_value << 8)
                            ^ table_items[((crc_value >> 24) ^ u32::from(*input_byte)) as usize];
                    }
                    *first_value = u64::from(crc_value);
                }
                AlgoKind::Crc32Zlib | AlgoKind::Crc32Castagnoli => {
                    let polynomial_value = if matches!(algo_kind, AlgoKind::Crc32Zlib) {
                        0xEDB8_8320
                    } else {
                        0x82F6_3B78
                    };
                    let table_items = crc32_table(polynomial_value, true);
                    let mut crc_value = *first_value as u32;
                    for input_byte in input_bytes {
                        crc_value = (crc_value >> 8)
                            ^ table_items[((crc_value ^ u32::from(*input_byte)) & 0xff) as usize];
                    }
                    *first_value = u64::from(crc_value);
                }
                AlgoKind::Adler32 => {
                    for input_byte in input_bytes {
                        *first_value = (*first_value + u64::from(*input_byte)) % 65521;
                        *second_value = (*second_value + *first_value) % 65521;
                    }
                }
                AlgoKind::Fnv132 | AlgoKind::Fnv1a32 => {
                    let mut hash_value = *first_value as u32;
                    for input_byte in input_bytes {
                        if matches!(algo_kind, AlgoKind::Fnv132) {
                            hash_value =
                                hash_value.wrapping_mul(0x0100_0193) ^ u32::from(*input_byte);
                        } else {
                            hash_value =
                                (hash_value ^ u32::from(*input_byte)).wrapping_mul(0x0100_0193);
                        }
                    }
                    *first_value = u64::from(hash_value);
                }
                AlgoKind::Fnv164 | AlgoKind::Fnv1a64 => {
                    for input_byte in input_bytes {
                        if matches!(algo_kind, AlgoKind::Fnv164) {
                            *first_value = first_value.wrapping_mul(0x0000_0100_0000_01b3)
                                ^ u64::from(*input_byte);
                        } else {
                            *first_value = (*first_value ^ u64::from(*input_byte))
                                .wrapping_mul(0x0000_0100_0000_01b3);
                        }
                    }
                }
                AlgoKind::Joaat => {
                    let mut hash_value = *first_value as u32;
                    for input_byte in input_bytes {
                        hash_value = hash_value.wrapping_add(u32::from(*input_byte));
                        hash_value = hash_value.wrapping_add(hash_value << 10);
                        hash_value ^= hash_value >> 6;
                    }
                    *first_value = u64::from(hash_value);
                }
                _ => {}
            },
        }
    }

    fn finish_state(self) -> Vec<u8> {
        match self {
            HashState::Digest(digest_state, output_length) => {
                digest_state.finish_digest(output_length)
            }
            HashState::Checksum(algo_kind, first_value, second_value) => match algo_kind {
                // PHP writes the BZIP2 CRC's bytes in reverse.
                AlgoKind::Crc32Bzip => (!(first_value as u32)).to_le_bytes().to_vec(),
                AlgoKind::Crc32Zlib | AlgoKind::Crc32Castagnoli => {
                    (!(first_value as u32)).to_be_bytes().to_vec()
                }
                AlgoKind::Adler32 => (((second_value as u32) << 16) | first_value as u32)
                    .to_be_bytes()
                    .to_vec(),
                AlgoKind::Fnv132 | AlgoKind::Fnv1a32 => (first_value as u32).to_be_bytes().to_vec(),
                AlgoKind::Joaat => {
                    let mut hash_value = first_value as u32;
                    hash_value = hash_value.wrapping_add(hash_value << 3);
                    hash_value ^= hash_value >> 11;
                    hash_value = hash_value.wrapping_add(hash_value << 15);
                    hash_value.to_be_bytes().to_vec()
                }
                _ => first_value.to_be_bytes().to_vec(),
            },
            HashState::Buffered(algo_kind, buffered_bytes, hash_option) => {
                let seed_value = hash_option.seed_value;
                match (algo_kind, &hash_option.secret_bytes) {
                    (AlgoKind::Xxh3, Some(secret_bytes)) => {
                        return xxhash_rust::xxh3::xxh3_64_with_secret(
                            &buffered_bytes,
                            secret_bytes,
                        )
                        .to_be_bytes()
                        .to_vec();
                    }
                    (AlgoKind::Xxh128, Some(secret_bytes)) => {
                        return xxhash_rust::xxh3::xxh3_128_with_secret(
                            &buffered_bytes,
                            secret_bytes,
                        )
                        .to_be_bytes()
                        .to_vec();
                    }
                    _ => {}
                }
                match algo_kind {
                    AlgoKind::Murmur3a => compute_murmur3_32(&buffered_bytes, seed_value as u32)
                        .to_be_bytes()
                        .to_vec(),
                    AlgoKind::Murmur3c => {
                        compute_murmur3_x86_128(&buffered_bytes, seed_value as u32)
                    }
                    AlgoKind::Murmur3f => compute_murmur3_x64_128(&buffered_bytes, seed_value),
                    AlgoKind::Xxh32 => {
                        xxhash_rust::xxh32::xxh32(&buffered_bytes, seed_value as u32)
                            .to_be_bytes()
                            .to_vec()
                    }
                    AlgoKind::Xxh64 => xxhash_rust::xxh64::xxh64(&buffered_bytes, seed_value)
                        .to_be_bytes()
                        .to_vec(),
                    AlgoKind::Xxh3 => {
                        xxhash_rust::xxh3::xxh3_64_with_seed(&buffered_bytes, seed_value)
                            .to_be_bytes()
                            .to_vec()
                    }
                    AlgoKind::Xxh128 => {
                        xxhash_rust::xxh3::xxh3_128_with_seed(&buffered_bytes, seed_value)
                            .to_be_bytes()
                            .to_vec()
                    }
                    _ => Vec::new(),
                }
            }
        }
    }
}

fn compute_murmur3_32(input_bytes: &[u8], seed_value: u32) -> u32 {
    const FIRST_CONSTANT: u32 = 0xcc9e_2d51;
    const SECOND_CONSTANT: u32 = 0x1b87_3593;
    let mut hash_value = seed_value;
    let block_count = input_bytes.len() / 4;
    for block_index in 0..block_count {
        let mut block_value = u32::from_le_bytes(
            input_bytes[block_index * 4..block_index * 4 + 4]
                .try_into()
                .unwrap_or_default(),
        );
        block_value = block_value
            .wrapping_mul(FIRST_CONSTANT)
            .rotate_left(15)
            .wrapping_mul(SECOND_CONSTANT);
        hash_value ^= block_value;
        hash_value = hash_value
            .rotate_left(13)
            .wrapping_mul(5)
            .wrapping_add(0xe654_6b64);
    }
    let tail_bytes = &input_bytes[block_count * 4..];
    let mut tail_value = 0u32;
    for (tail_index, tail_byte) in tail_bytes.iter().enumerate().rev() {
        tail_value ^= u32::from(*tail_byte) << (tail_index * 8);
    }
    if !tail_bytes.is_empty() {
        tail_value = tail_value
            .wrapping_mul(FIRST_CONSTANT)
            .rotate_left(15)
            .wrapping_mul(SECOND_CONSTANT);
        hash_value ^= tail_value;
    }
    hash_value ^= input_bytes.len() as u32;
    finalize_mix32(hash_value)
}

fn finalize_mix32(mut hash_value: u32) -> u32 {
    hash_value ^= hash_value >> 16;
    hash_value = hash_value.wrapping_mul(0x85eb_ca6b);
    hash_value ^= hash_value >> 13;
    hash_value = hash_value.wrapping_mul(0xc2b2_ae35);
    hash_value ^ (hash_value >> 16)
}

fn finalize_mix64(mut hash_value: u64) -> u64 {
    hash_value ^= hash_value >> 33;
    hash_value = hash_value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash_value ^= hash_value >> 33;
    hash_value = hash_value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    hash_value ^ (hash_value >> 33)
}

fn compute_murmur3_x86_128(input_bytes: &[u8], seed_value: u32) -> Vec<u8> {
    const CONSTANT_ITEMS: [u32; 4] = [0x239b_961b, 0xab0e_9789, 0x38b3_4ae5, 0xa1e3_8b93];
    let mut hash_items = [seed_value; 4];
    let block_count = input_bytes.len() / 16;
    let read_word = |byte_offset: usize| {
        u32::from_le_bytes(
            input_bytes[byte_offset..byte_offset + 4]
                .try_into()
                .unwrap_or_default(),
        )
    };
    for block_index in 0..block_count {
        let base_offset = block_index * 16;
        let mut word_items = [
            read_word(base_offset),
            read_word(base_offset + 4),
            read_word(base_offset + 8),
            read_word(base_offset + 12),
        ];
        word_items[0] = word_items[0]
            .wrapping_mul(CONSTANT_ITEMS[0])
            .rotate_left(15)
            .wrapping_mul(CONSTANT_ITEMS[1]);
        hash_items[0] ^= word_items[0];
        hash_items[0] = hash_items[0]
            .rotate_left(19)
            .wrapping_add(hash_items[1])
            .wrapping_mul(5)
            .wrapping_add(0x561c_cd1b);
        word_items[1] = word_items[1]
            .wrapping_mul(CONSTANT_ITEMS[1])
            .rotate_left(16)
            .wrapping_mul(CONSTANT_ITEMS[2]);
        hash_items[1] ^= word_items[1];
        hash_items[1] = hash_items[1]
            .rotate_left(17)
            .wrapping_add(hash_items[2])
            .wrapping_mul(5)
            .wrapping_add(0x0bca_a747);
        word_items[2] = word_items[2]
            .wrapping_mul(CONSTANT_ITEMS[2])
            .rotate_left(17)
            .wrapping_mul(CONSTANT_ITEMS[3]);
        hash_items[2] ^= word_items[2];
        hash_items[2] = hash_items[2]
            .rotate_left(15)
            .wrapping_add(hash_items[3])
            .wrapping_mul(5)
            .wrapping_add(0x96cd_1c35);
        word_items[3] = word_items[3]
            .wrapping_mul(CONSTANT_ITEMS[3])
            .rotate_left(18)
            .wrapping_mul(CONSTANT_ITEMS[0]);
        hash_items[3] ^= word_items[3];
        hash_items[3] = hash_items[3]
            .rotate_left(13)
            .wrapping_add(hash_items[0])
            .wrapping_mul(5)
            .wrapping_add(0x32ac_3b17);
    }
    let tail_bytes = &input_bytes[block_count * 16..];
    let mut tail_words = [0u32; 4];
    for (tail_index, tail_byte) in tail_bytes.iter().enumerate() {
        tail_words[tail_index / 4] ^= u32::from(*tail_byte) << ((tail_index % 4) * 8);
    }
    let rotate_items = [15, 16, 17, 18];
    for word_index in (0..4).rev() {
        if tail_bytes.len() > word_index * 4 {
            let mixed_word = tail_words[word_index]
                .wrapping_mul(CONSTANT_ITEMS[word_index])
                .rotate_left(rotate_items[word_index])
                .wrapping_mul(CONSTANT_ITEMS[(word_index + 1) % 4]);
            hash_items[word_index] ^= mixed_word;
        }
    }
    for hash_item in &mut hash_items {
        *hash_item ^= input_bytes.len() as u32;
    }
    hash_items[0] = hash_items[0]
        .wrapping_add(hash_items[1])
        .wrapping_add(hash_items[2])
        .wrapping_add(hash_items[3]);
    hash_items[1] = hash_items[1].wrapping_add(hash_items[0]);
    hash_items[2] = hash_items[2].wrapping_add(hash_items[0]);
    hash_items[3] = hash_items[3].wrapping_add(hash_items[0]);
    for hash_item in &mut hash_items {
        *hash_item = finalize_mix32(*hash_item);
    }
    hash_items[0] = hash_items[0]
        .wrapping_add(hash_items[1])
        .wrapping_add(hash_items[2])
        .wrapping_add(hash_items[3]);
    hash_items[1] = hash_items[1].wrapping_add(hash_items[0]);
    hash_items[2] = hash_items[2].wrapping_add(hash_items[0]);
    hash_items[3] = hash_items[3].wrapping_add(hash_items[0]);
    hash_items
        .iter()
        .flat_map(|hash_item| hash_item.to_be_bytes())
        .collect()
}

fn compute_murmur3_x64_128(input_bytes: &[u8], seed_value: u64) -> Vec<u8> {
    const FIRST_CONSTANT: u64 = 0x87c3_7b91_1142_53d5;
    const SECOND_CONSTANT: u64 = 0x4cf5_ad43_2745_937f;
    let mut first_hash = seed_value;
    let mut second_hash = seed_value;
    let block_count = input_bytes.len() / 16;
    let read_word = |byte_offset: usize| {
        u64::from_le_bytes(
            input_bytes[byte_offset..byte_offset + 8]
                .try_into()
                .unwrap_or_default(),
        )
    };
    for block_index in 0..block_count {
        let mut first_word = read_word(block_index * 16);
        let mut second_word = read_word(block_index * 16 + 8);
        first_word = first_word
            .wrapping_mul(FIRST_CONSTANT)
            .rotate_left(31)
            .wrapping_mul(SECOND_CONSTANT);
        first_hash ^= first_word;
        first_hash = first_hash
            .rotate_left(27)
            .wrapping_add(second_hash)
            .wrapping_mul(5)
            .wrapping_add(0x52dc_e729);
        second_word = second_word
            .wrapping_mul(SECOND_CONSTANT)
            .rotate_left(33)
            .wrapping_mul(FIRST_CONSTANT);
        second_hash ^= second_word;
        second_hash = second_hash
            .rotate_left(31)
            .wrapping_add(first_hash)
            .wrapping_mul(5)
            .wrapping_add(0x3849_5ab5);
    }
    let tail_bytes = &input_bytes[block_count * 16..];
    let mut tail_words = [0u64; 2];
    for (tail_index, tail_byte) in tail_bytes.iter().enumerate() {
        tail_words[tail_index / 8] ^= u64::from(*tail_byte) << ((tail_index % 8) * 8);
    }
    if tail_bytes.len() > 8 {
        second_hash ^= tail_words[1]
            .wrapping_mul(SECOND_CONSTANT)
            .rotate_left(33)
            .wrapping_mul(FIRST_CONSTANT);
    }
    if !tail_bytes.is_empty() {
        first_hash ^= tail_words[0]
            .wrapping_mul(FIRST_CONSTANT)
            .rotate_left(31)
            .wrapping_mul(SECOND_CONSTANT);
    }
    first_hash ^= input_bytes.len() as u64;
    second_hash ^= input_bytes.len() as u64;
    first_hash = first_hash.wrapping_add(second_hash);
    second_hash = second_hash.wrapping_add(first_hash);
    first_hash = finalize_mix64(first_hash);
    second_hash = finalize_mix64(second_hash);
    first_hash = first_hash.wrapping_add(second_hash);
    second_hash = second_hash.wrapping_add(first_hash);
    let mut output_bytes = first_hash.to_be_bytes().to_vec();
    output_bytes.extend_from_slice(&second_hash.to_be_bytes());
    output_bytes
}

fn format_digest(digest_bytes: &[u8], is_binary: bool) -> PhpValue {
    if is_binary {
        return make_string_value(digest_bytes);
    }
    let hex_text: String = digest_bytes
        .iter()
        .map(|digest_byte| format!("{digest_byte:02x}"))
        .collect();
    PhpValue::from(hex_text.as_str())
}

/// The algorithm argument, with PHP's error for an unknown one.
fn read_algo(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    needs_crypto: bool,
) -> Result<AlgoKind, NativeError> {
    let algo_name = native_context.read_string_argument(parameter_index);
    let algo_kind = find_algo(algo_name.get_byte_slice());
    match algo_kind {
        Some(algo_kind @ AlgoKind::Crypto(..)) => Ok(algo_kind),
        Some(algo_kind) if !needs_crypto => Ok(algo_kind),
        Some(_) => Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "algo",
            "must be a valid cryptographic hashing algorithm",
        )),
        None if needs_crypto => Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "algo",
            "must be a valid cryptographic hashing algorithm",
        )),
        None => Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "algo",
            "must be a valid hashing algorithm",
        )),
    }
}

/// The `seed` and `secret` options of the MurmurHash3 and xxHash hashes.
#[derive(Clone, Default)]
struct HashOption {
    seed_value: u64,
    secret_bytes: Option<Vec<u8>>,
}

const SEED_TYPE_DEPRECATION: &str = "Passing a seed of a type other than int is deprecated because it is the same as setting the seed to 0";
const XXH3_SECRET_MIN_SIZE: usize = 136;
const XXH3_SECRET_MAX_SIZE: usize = 256;

/// The options argument as php-src's `PHP_MURMUR*Init()` and
/// `PHP_XXH*_Init()` read it; other algorithms ignore it.
fn read_hash_option(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    algo_kind: AlgoKind,
) -> Result<HashOption, NativeError> {
    let PhpValue::Array(option_array) = native_context.read_argument(parameter_index) else {
        return Ok(HashOption::default());
    };
    let read_entry = |entry_name: &str| {
        option_array
            .get_value(&ArrayKey::String(PhpString::from(entry_name)))
            .map(PhpValue::resolve_reference)
    };
    let seed_entry = read_entry("seed");
    match algo_kind {
        AlgoKind::Murmur3a
        | AlgoKind::Murmur3c
        | AlgoKind::Murmur3f
        | AlgoKind::Xxh32
        | AlgoKind::Xxh64 => match seed_entry {
            Some(PhpValue::Int(seed_value)) => Ok(HashOption {
                seed_value: seed_value as u64,
                secret_bytes: None,
            }),
            Some(_) => {
                native_context.report_deprecation(SEED_TYPE_DEPRECATION);
                Ok(HashOption::default())
            }
            None => Ok(HashOption::default()),
        },
        AlgoKind::Xxh3 | AlgoKind::Xxh128 => {
            let algo_name = if matches!(algo_kind, AlgoKind::Xxh3) {
                "xxh3"
            } else {
                "xxh128"
            };
            let secret_entry = read_entry("secret");
            if seed_entry.is_some() && secret_entry.is_some() {
                return Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "{algo_name}: Only one of seed or secret is to be passed for initialization"
                    ),
                ));
            }
            if let Some(seed_value) = &seed_entry
                && !matches!(seed_value, PhpValue::Int(_))
            {
                native_context.report_deprecation(
                    "Passing a seed of a type other than int is deprecated because it is ignored",
                );
            }
            if let Some(PhpValue::Int(seed_value)) = seed_entry {
                return Ok(HashOption {
                    seed_value: seed_value as u64,
                    secret_bytes: None,
                });
            }
            let Some(secret_value) = secret_entry else {
                return Ok(HashOption::default());
            };
            if !matches!(secret_value, PhpValue::String(_)) {
                native_context.report_deprecation(
                    "Passing a secret of a type other than string is deprecated because it implicitly converts to a string, potentially hiding bugs",
                );
            }
            let secret_text = native_context.convert_to_string(&secret_value)?;
            let mut secret_bytes = secret_text.get_byte_slice().to_vec();
            if secret_bytes.len() < XXH3_SECRET_MIN_SIZE {
                return Err(NativeError::create_throw(
                    "Error",
                    format!(
                        "{algo_name}: Secret length must be >= {XXH3_SECRET_MIN_SIZE} bytes, {} bytes passed",
                        secret_bytes.len()
                    ),
                ));
            }
            if secret_bytes.len() > XXH3_SECRET_MAX_SIZE {
                secret_bytes.truncate(XXH3_SECRET_MAX_SIZE);
                native_context.report_warning(&format!(
                    "{algo_name}: Secret content exceeding {XXH3_SECRET_MAX_SIZE} bytes discarded"
                ));
            }
            Ok(HashOption {
                seed_value: 0,
                secret_bytes: Some(secret_bytes),
            })
        }
        _ => Ok(HashOption::default()),
    }
}

fn compute_digest(algo_kind: AlgoKind, input_bytes: &[u8], hash_option: HashOption) -> Vec<u8> {
    let mut hash_state = HashState::create_state(algo_kind, hash_option);
    hash_state.update_state(input_bytes);
    hash_state.finish_state()
}

/// RFC 2104 HMAC over an algorithm's digest.
fn compute_hmac(algo_kind: AlgoKind, key_bytes: &[u8], message_bytes: &[u8]) -> Vec<u8> {
    let AlgoKind::Crypto(_, block_size, _) = algo_kind else {
        return Vec::new();
    };
    let mut key_block = if key_bytes.len() > block_size {
        compute_digest(algo_kind, key_bytes, HashOption::default())
    } else {
        key_bytes.to_vec()
    };
    key_block.resize(block_size, 0);
    let inner_key: Vec<u8> = key_block.iter().map(|key_byte| key_byte ^ 0x36).collect();
    let outer_key: Vec<u8> = key_block.iter().map(|key_byte| key_byte ^ 0x5c).collect();
    let mut inner_state = HashState::create_state(algo_kind, HashOption::default());
    inner_state.update_state(&inner_key);
    inner_state.update_state(message_bytes);
    let inner_digest = inner_state.finish_state();
    let mut outer_state = HashState::create_state(algo_kind, HashOption::default());
    outer_state.update_state(&outer_key);
    outer_state.update_state(&inner_digest);
    outer_state.finish_state()
}

fn read_file_bytes(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Option<Vec<u8>> {
    let path_text = native_context.read_string_argument(parameter_index);
    use std::os::unix::ffi::OsStrExt;
    match native_context
        .get_file_access()
        .read_file_bytes(std::path::Path::new(std::ffi::OsStr::from_bytes(
            path_text.get_byte_slice(),
        ))) {
        Ok(file_bytes) => {
            nphp_ext_api::php_stream::consume_stream_id();
            Some(file_bytes)
        }
        Err(_) => {
            let function_name = native_context.get_function_name();
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                format!(
                    "{function_name}({}): Failed to open stream: No such file or directory",
                    path_text.convert_to_lossy_text()
                ),
            );
            None
        }
    }
}

/// `hash(string $algo, string $data, bool $binary = false, array $options = []): string`
fn run_hash(native_context: &mut dyn NativeContext) -> NativeResult {
    let algo_kind = read_algo(native_context, 0, false)?;
    let input_text = native_context.read_string_argument(1);
    let is_binary = native_context.read_bool_argument(2);
    let hash_option = read_hash_option(native_context, 3, algo_kind)?;
    Ok(format_digest(
        &compute_digest(algo_kind, input_text.get_byte_slice(), hash_option),
        is_binary,
    ))
}

fn run_hash_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let algo_kind = read_algo(native_context, 0, false)?;
    let is_binary = native_context.read_bool_argument(2);
    let hash_option = read_hash_option(native_context, 3, algo_kind)?;
    Ok(match read_file_bytes(native_context, 1) {
        Some(file_bytes) => format_digest(
            &compute_digest(algo_kind, &file_bytes, hash_option),
            is_binary,
        ),
        None => PhpValue::Bool(false),
    })
}

/// `hash_hmac(string $algo, string $data, string $key, bool $binary = false): string`
fn run_hash_hmac(native_context: &mut dyn NativeContext) -> NativeResult {
    let algo_kind = read_algo(native_context, 0, true)?;
    let message_text = native_context.read_string_argument(1);
    let key_text = native_context.read_string_argument(2);
    let is_binary = native_context.read_bool_argument(3);
    Ok(format_digest(
        &compute_hmac(
            algo_kind,
            key_text.get_byte_slice(),
            message_text.get_byte_slice(),
        ),
        is_binary,
    ))
}

fn run_hash_hmac_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let algo_kind = read_algo(native_context, 0, true)?;
    let key_text = native_context.read_string_argument(2);
    let is_binary = native_context.read_bool_argument(3);
    Ok(match read_file_bytes(native_context, 1) {
        Some(file_bytes) => format_digest(
            &compute_hmac(algo_kind, key_text.get_byte_slice(), &file_bytes),
            is_binary,
        ),
        None => PhpValue::Bool(false),
    })
}

/// A `HashContext`'s data: the state (none once finalized), and the HMAC
/// key when there is one.
/// A running `HashContext`: the algorithm, the state and the HMAC key;
/// `None` once finalized.
type HashContextState = Option<(AlgoKind, HashState, Option<Vec<u8>>)>;

struct ContextPayload {
    context_state: RefCell<HashContextState>,
}

impl ObjectPayload for ContextPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(ContextPayload {
            context_state: RefCell::new(self.context_state.borrow().clone()),
        }))
    }

    fn describe_clone_error(&self) -> Option<String> {
        self.context_state
            .borrow()
            .is_none()
            .then(|| "Cannot clone a finalized HashContext".to_string())
    }
}

fn create_context_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(ContextPayload {
        context_state: RefCell::new(None),
    })
}

/// The payload of the `HashContext` argument, with PHP's error for a
/// finalized one.
fn read_context(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Rc<dyn ObjectPayload>, NativeError> {
    let context_payload = match native_context.read_argument(parameter_index) {
        PhpValue::Object(context_object) => context_object.get_native_payload(),
        _ => None,
    };
    match context_payload {
        Some(context_payload)
            if context_payload
                .as_any()
                .downcast_ref::<ContextPayload>()
                .is_some_and(|payload_data| payload_data.context_state.borrow().is_some()) =>
        {
            Ok(context_payload)
        }
        _ => Err(native_context.create_argument_error(
            "TypeError",
            parameter_index + 1,
            "context",
            "must be a valid, non-finalized HashContext",
        )),
    }
}

/// `hash_init(string $algo, int $flags = 0, string $key = "", array $options = []): HashContext`
fn run_hash_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let init_flags = native_context.read_int_argument(1);
    let is_hmac = init_flags & HASH_HMAC_FLAG != 0;
    let algo_kind = read_algo(native_context, 0, false)?;
    if is_hmac && !matches!(algo_kind, AlgoKind::Crypto(..)) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "algo",
            "must be a cryptographic hashing algorithm if HMAC is requested",
        ));
    }
    let key_text = native_context.read_string_argument(2);
    if is_hmac && key_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "key",
            "must not be empty when HMAC is requested",
        ));
    }
    let hash_option = read_hash_option(native_context, 3, algo_kind)?;
    let mut hash_state = HashState::create_state(algo_kind, hash_option);
    let hmac_key = if is_hmac {
        let AlgoKind::Crypto(_, block_size, _) = algo_kind else {
            unreachable!("checked above");
        };
        let mut key_block = if key_text.get_length() > block_size {
            compute_digest(algo_kind, key_text.get_byte_slice(), HashOption::default())
        } else {
            key_text.get_byte_slice().to_vec()
        };
        key_block.resize(block_size, 0);
        let inner_key: Vec<u8> = key_block.iter().map(|key_byte| key_byte ^ 0x36).collect();
        hash_state.update_state(&inner_key);
        Some(key_block)
    } else {
        None
    };
    let context_object = native_context.create_bare_object("HashContext")?;
    if let Some(context_payload) = context_object.get_native_payload()
        && let Some(payload_data) = context_payload.as_any().downcast_ref::<ContextPayload>()
    {
        *payload_data.context_state.borrow_mut() = Some((algo_kind, hash_state, hmac_key));
    }
    Ok(PhpValue::Object(context_object))
}

fn update_context(context_payload: &Rc<dyn ObjectPayload>, input_bytes: &[u8]) {
    if let Some(payload_data) = context_payload.as_any().downcast_ref::<ContextPayload>()
        && let Some((_, hash_state, _)) = payload_data.context_state.borrow_mut().as_mut()
    {
        hash_state.update_state(input_bytes);
    }
}

fn run_hash_update(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_payload = read_context(native_context, 0)?;
    let input_text = native_context.read_string_argument(1);
    update_context(&context_payload, input_text.get_byte_slice());
    Ok(PhpValue::Bool(true))
}

fn run_hash_update_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_payload = read_context(native_context, 0)?;
    match read_file_bytes(native_context, 1) {
        Some(file_bytes) => {
            update_context(&context_payload, &file_bytes);
            Ok(PhpValue::Bool(true))
        }
        None => Ok(PhpValue::Bool(false)),
    }
}

/// `hash_final(HashContext $context, bool $binary = false): string`
fn run_hash_final(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_payload = read_context(native_context, 0)?;
    let is_binary = native_context.read_bool_argument(1);
    let Some(payload_data) = context_payload.as_any().downcast_ref::<ContextPayload>() else {
        return Ok(PhpValue::Bool(false));
    };
    let Some((algo_kind, hash_state, hmac_key)) = payload_data.context_state.borrow_mut().take()
    else {
        return Ok(PhpValue::Bool(false));
    };
    let mut digest_bytes = hash_state.finish_state();
    if let Some(key_block) = hmac_key {
        let outer_key: Vec<u8> = key_block.iter().map(|key_byte| key_byte ^ 0x5c).collect();
        let mut outer_state = HashState::create_state(algo_kind, HashOption::default());
        outer_state.update_state(&outer_key);
        outer_state.update_state(&digest_bytes);
        digest_bytes = outer_state.finish_state();
    }
    Ok(format_digest(&digest_bytes, is_binary))
}

fn run_hash_copy(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_payload = read_context(native_context, 0)?;
    let Some(cloned_payload) = context_payload.clone_payload() else {
        return Ok(PhpValue::Bool(false));
    };
    let context_object = native_context.create_bare_object("HashContext")?;
    context_object.set_native_payload(cloned_payload);
    Ok(PhpValue::Object(context_object))
}

fn run_hash_algos(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(
        ALGO_ITEMS
            .iter()
            .map(|(algo_name, _)| PhpValue::from(*algo_name))
            .collect(),
    )))
}

fn run_hash_hmac_algos(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(
        ALGO_ITEMS
            .iter()
            .filter(|(_, algo_kind)| matches!(algo_kind, AlgoKind::Crypto(..)))
            .map(|(algo_name, _)| PhpValue::from(*algo_name))
            .collect(),
    )))
}

/// `hash_equals(string $known_string, string $user_string): bool`, in
/// constant time.
fn run_hash_equals(native_context: &mut dyn NativeContext) -> NativeResult {
    let known_text = native_context.read_string_argument(0);
    let user_text = native_context.read_string_argument(1);
    if known_text.get_length() != user_text.get_length() {
        return Ok(PhpValue::Bool(false));
    }
    let difference_bits = known_text
        .get_byte_slice()
        .iter()
        .zip(user_text.get_byte_slice())
        .fold(0u8, |difference_bits, (known_byte, user_byte)| {
            difference_bits | (known_byte ^ user_byte)
        });
    Ok(PhpValue::Bool(difference_bits == 0))
}

/// `hash_pbkdf2(string $algo, string $password, string $salt, int $iterations, int $length = 0, bool $binary = false, array $options = []): string`
fn run_hash_pbkdf2(native_context: &mut dyn NativeContext) -> NativeResult {
    let algo_kind = read_algo(native_context, 0, true)?;
    let password_text = native_context.read_string_argument(1);
    let salt_text = native_context.read_string_argument(2);
    let iteration_count = native_context.read_int_argument(3);
    let wanted_length = native_context.read_int_argument(4);
    let is_binary = native_context.read_bool_argument(5);
    if iteration_count <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "iterations",
            "must be greater than 0",
        ));
    }
    if wanted_length < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            5,
            "length",
            "must be greater than or equal to 0",
        ));
    }
    let AlgoKind::Crypto(_, _, digest_length) = algo_kind else {
        unreachable!("checked by read_algo");
    };
    let byte_length = match (wanted_length, is_binary) {
        (0, _) => digest_length,
        (wanted_length, true) => wanted_length as usize,
        (wanted_length, false) => (wanted_length as usize).div_ceil(2),
    };
    let mut derived_bytes = Vec::with_capacity(byte_length + digest_length);
    let mut block_number = 1u32;
    while derived_bytes.len() < byte_length {
        let mut salted_bytes = salt_text.get_byte_slice().to_vec();
        salted_bytes.extend_from_slice(&block_number.to_be_bytes());
        let mut previous_block =
            compute_hmac(algo_kind, password_text.get_byte_slice(), &salted_bytes);
        let mut block_bytes = previous_block.clone();
        for _ in 1..iteration_count {
            previous_block =
                compute_hmac(algo_kind, password_text.get_byte_slice(), &previous_block);
            for (block_byte, previous_byte) in block_bytes.iter_mut().zip(&previous_block) {
                *block_byte ^= previous_byte;
            }
        }
        derived_bytes.extend_from_slice(&block_bytes);
        block_number += 1;
    }
    derived_bytes.truncate(byte_length);
    if is_binary {
        return Ok(make_string_value(&derived_bytes));
    }
    let mut hex_text: String = derived_bytes
        .iter()
        .map(|derived_byte| format!("{derived_byte:02x}"))
        .collect();
    if wanted_length > 0 {
        hex_text.truncate(wanted_length as usize);
    }
    Ok(PhpValue::from(hex_text.as_str()))
}

/// `hash_hkdf(string $algo, string $key, int $length = 0, string $info = "", string $salt = ""): string`
fn run_hash_hkdf(native_context: &mut dyn NativeContext) -> NativeResult {
    let algo_kind = read_algo(native_context, 0, true)?;
    let key_text = native_context.read_string_argument(1);
    let wanted_length = native_context.read_int_argument(2);
    let info_text = native_context.read_string_argument(3);
    let salt_text = native_context.read_string_argument(4);
    let AlgoKind::Crypto(_, _, digest_length) = algo_kind else {
        unreachable!("checked by read_algo");
    };
    if key_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "key",
            "must not be empty",
        ));
    }
    if wanted_length < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "length",
            "must be greater than or equal to 0",
        ));
    }
    if wanted_length as usize > digest_length * 255 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "length",
            &format!("must be less than or equal to {}", digest_length * 255),
        ));
    }
    let output_length = if wanted_length == 0 {
        digest_length
    } else {
        wanted_length as usize
    };
    let salt_bytes = if salt_text.is_empty() {
        vec![0u8; digest_length]
    } else {
        salt_text.get_byte_slice().to_vec()
    };
    let pseudo_key = compute_hmac(algo_kind, &salt_bytes, key_text.get_byte_slice());
    let mut output_bytes = Vec::with_capacity(output_length + digest_length);
    let mut previous_block: Vec<u8> = Vec::new();
    let mut block_counter = 1u8;
    while output_bytes.len() < output_length {
        let mut block_input = previous_block.clone();
        block_input.extend_from_slice(info_text.get_byte_slice());
        block_input.push(block_counter);
        previous_block = compute_hmac(algo_kind, &pseudo_key, &block_input);
        output_bytes.extend_from_slice(&previous_block);
        block_counter = block_counter.wrapping_add(1);
    }
    output_bytes.truncate(output_length);
    Ok(make_string_value(&output_bytes))
}
