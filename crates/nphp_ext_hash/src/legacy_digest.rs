//! The hashes no RustCrypto crate has in PHP's form, ported from php-src:
//! Tiger with 3 or 4 passes (`hash_tiger.c`), Snefru (`hash_snefru.c`) and
//! HAVAL with 3, 4 or 5 passes (`hash_haval.c`).

use crate::hash_table::{SNEFRU_SBOX_ITEMS, TIGER_SBOX_ITEMS};

/// One of these hashes being computed.
#[derive(Clone)]
pub enum LegacyDigest {
    Tiger(TigerState),
    Snefru(SnefruState),
    Haval(HavalState),
}

impl LegacyDigest {
    pub fn update_digest(&mut self, input_bytes: &[u8]) {
        match self {
            LegacyDigest::Tiger(tiger_state) => tiger_state.update_state(input_bytes),
            LegacyDigest::Snefru(snefru_state) => snefru_state.update_state(input_bytes),
            LegacyDigest::Haval(haval_state) => haval_state.update_state(input_bytes),
        }
    }

    pub fn finish_digest(self, output_length: usize) -> Vec<u8> {
        match self {
            LegacyDigest::Tiger(tiger_state) => tiger_state.finish_state(output_length),
            LegacyDigest::Snefru(snefru_state) => snefru_state.finish_state(),
            LegacyDigest::Haval(haval_state) => haval_state.finish_state(),
        }
    }
}

/// Tiger: three passes, plus `extra_passes` (1 for the `,4` forms).
#[derive(Clone)]
pub struct TigerState {
    hash_items: [u64; 3],
    block_bytes: [u8; 64],
    block_length: usize,
    passed_bits: u64,
    extra_passes: u32,
}

fn read_tiger_sbox(table_number: usize, byte_value: u64) -> u64 {
    TIGER_SBOX_ITEMS[table_number * 256 + (byte_value & 0xff) as usize]
}

impl TigerState {
    pub fn create_state(pass_count: u32) -> Self {
        TigerState {
            hash_items: [
                0x0123_4567_89AB_CDEF,
                0xFEDC_BA98_7654_3210,
                0xF096_A5B4_C3B2_E187,
            ],
            block_bytes: [0; 64],
            block_length: 0,
            passed_bits: 0,
            extra_passes: pass_count - 3,
        }
    }

    fn run_round(
        first_word: &mut u64,
        second_word: &mut u64,
        third_word: &mut u64,
        input_word: u64,
        multiplier: u64,
    ) {
        *third_word ^= input_word;
        let mixed_word = *third_word;
        *first_word = first_word.wrapping_sub(
            read_tiger_sbox(0, mixed_word)
                ^ read_tiger_sbox(1, mixed_word >> 16)
                ^ read_tiger_sbox(2, mixed_word >> 32)
                ^ read_tiger_sbox(3, mixed_word >> 48),
        );
        *second_word = second_word.wrapping_add(
            read_tiger_sbox(3, mixed_word >> 8)
                ^ read_tiger_sbox(2, mixed_word >> 24)
                ^ read_tiger_sbox(1, mixed_word >> 40)
                ^ read_tiger_sbox(0, mixed_word >> 56),
        );
        *second_word = second_word.wrapping_mul(multiplier);
    }

    fn run_pass(
        word_items: &mut [u64; 3],
        order_items: [usize; 3],
        input_items: &[u64; 8],
        multiplier: u64,
    ) {
        for (round_index, input_word) in input_items.iter().enumerate() {
            let rotation = round_index % 3;
            let first_index = order_items[rotation];
            let second_index = order_items[(rotation + 1) % 3];
            let third_index = order_items[(rotation + 2) % 3];
            let (mut first_word, mut second_word, mut third_word) = (
                word_items[first_index],
                word_items[second_index],
                word_items[third_index],
            );
            Self::run_round(
                &mut first_word,
                &mut second_word,
                &mut third_word,
                *input_word,
                multiplier,
            );
            word_items[first_index] = first_word;
            word_items[second_index] = second_word;
            word_items[third_index] = third_word;
        }
    }

    fn schedule_key(input_items: &mut [u64; 8]) {
        input_items[0] = input_items[0].wrapping_sub(input_items[7] ^ 0xA5A5_A5A5_A5A5_A5A5);
        input_items[1] ^= input_items[0];
        input_items[2] = input_items[2].wrapping_add(input_items[1]);
        input_items[3] = input_items[3].wrapping_sub(input_items[2] ^ ((!input_items[1]) << 19));
        input_items[4] ^= input_items[3];
        input_items[5] = input_items[5].wrapping_add(input_items[4]);
        input_items[6] = input_items[6].wrapping_sub(input_items[5] ^ ((!input_items[4]) >> 23));
        input_items[7] ^= input_items[6];
        input_items[0] = input_items[0].wrapping_add(input_items[7]);
        input_items[1] = input_items[1].wrapping_sub(input_items[0] ^ ((!input_items[7]) << 19));
        input_items[2] ^= input_items[1];
        input_items[3] = input_items[3].wrapping_add(input_items[2]);
        input_items[4] = input_items[4].wrapping_sub(input_items[3] ^ ((!input_items[2]) >> 23));
        input_items[5] ^= input_items[4];
        input_items[6] = input_items[6].wrapping_add(input_items[5]);
        input_items[7] = input_items[7].wrapping_sub(input_items[6] ^ 0x0123_4567_89AB_CDEF);
    }

    fn compress_block(&mut self, block_bytes: &[u8; 64]) {
        let mut input_items = [0u64; 8];
        for (word_index, input_word) in input_items.iter_mut().enumerate() {
            let mut word_bytes = [0u8; 8];
            word_bytes.copy_from_slice(&block_bytes[word_index * 8..word_index * 8 + 8]);
            *input_word = u64::from_le_bytes(word_bytes);
        }
        // Words a, b, c at indexes 0, 1, 2.
        let mut word_items = self.hash_items;
        Self::run_pass(&mut word_items, [0, 1, 2], &input_items, 5);
        Self::schedule_key(&mut input_items);
        Self::run_pass(&mut word_items, [2, 0, 1], &input_items, 7);
        Self::schedule_key(&mut input_items);
        Self::run_pass(&mut word_items, [1, 2, 0], &input_items, 9);
        for _ in 0..self.extra_passes {
            Self::schedule_key(&mut input_items);
            Self::run_pass(&mut word_items, [0, 1, 2], &input_items, 9);
            word_items = [word_items[2], word_items[0], word_items[1]];
        }
        self.hash_items[0] ^= word_items[0];
        self.hash_items[1] = word_items[1].wrapping_sub(self.hash_items[1]);
        self.hash_items[2] = word_items[2].wrapping_add(self.hash_items[2]);
    }

    fn update_state(&mut self, input_bytes: &[u8]) {
        for input_byte in input_bytes {
            self.block_bytes[self.block_length] = *input_byte;
            self.block_length += 1;
            if self.block_length == 64 {
                let block_bytes = self.block_bytes;
                self.compress_block(&block_bytes);
                self.passed_bits = self.passed_bits.wrapping_add(512);
                self.block_length = 0;
            }
        }
    }

    fn finish_state(mut self, output_length: usize) -> Vec<u8> {
        self.passed_bits = self
            .passed_bits
            .wrapping_add((self.block_length as u64) << 3);
        self.block_bytes[self.block_length] = 0x01;
        self.block_length += 1;
        self.block_bytes[self.block_length..].fill(0);
        if !self.block_length.is_multiple_of(8) {
            self.block_length += 8 - self.block_length % 8;
        }
        if self.block_length > 56 {
            self.block_bytes[self.block_length..].fill(0);
            let block_bytes = self.block_bytes;
            self.compress_block(&block_bytes);
            self.block_bytes = [0; 64];
        } else {
            self.block_bytes[self.block_length..56].fill(0);
        }
        self.block_bytes[56..].copy_from_slice(&self.passed_bits.to_le_bytes());
        let block_bytes = self.block_bytes;
        self.compress_block(&block_bytes);
        (0..output_length)
            .map(|byte_index| (self.hash_items[byte_index / 8] >> (8 * (byte_index % 8))) as u8)
            .collect()
    }
}

/// Snefru (256-bit output, 32-byte blocks).
#[derive(Clone, Default)]
pub struct SnefruState {
    word_items: [u32; 16],
    block_bytes: [u8; 32],
    block_length: usize,
    counted_bits: u64,
}

fn run_snefru(word_items: &mut [u32; 16]) {
    const SHIFT_ITEMS: [u32; 4] = [16, 8, 16, 24];
    let mut block_items = *word_items;
    for table_pair in 0..8 {
        let even_table = &SNEFRU_SBOX_ITEMS[(2 * table_pair) * 256..(2 * table_pair + 1) * 256];
        let odd_table = &SNEFRU_SBOX_ITEMS[(2 * table_pair + 1) * 256..(2 * table_pair + 2) * 256];
        for shift_amount in SHIFT_ITEMS {
            for round_index in 0..16 {
                let left_index = (round_index + 15) % 16;
                let next_index = (round_index + 1) % 16;
                let sbox_table = if (round_index / 2) % 2 == 0 {
                    even_table
                } else {
                    odd_table
                };
                let sbox_entry = sbox_table[(block_items[round_index] & 0xff) as usize];
                block_items[left_index] ^= sbox_entry;
                block_items[next_index] ^= sbox_entry;
            }
            for block_word in block_items.iter_mut() {
                *block_word = block_word.rotate_right(shift_amount);
            }
        }
    }
    for word_index in 0..8 {
        word_items[word_index] ^= block_items[15 - word_index];
    }
}

impl SnefruState {
    fn transform_block(&mut self, block_bytes: &[u8]) {
        for word_index in 0..8 {
            let mut word_bytes = [0u8; 4];
            word_bytes.copy_from_slice(&block_bytes[word_index * 4..word_index * 4 + 4]);
            self.word_items[8 + word_index] = u32::from_be_bytes(word_bytes);
        }
        run_snefru(&mut self.word_items);
        self.word_items[8..].fill(0);
    }

    fn update_state(&mut self, input_bytes: &[u8]) {
        self.counted_bits = self
            .counted_bits
            .wrapping_add((input_bytes.len() as u64).wrapping_mul(8));
        for input_byte in input_bytes {
            self.block_bytes[self.block_length] = *input_byte;
            self.block_length += 1;
            if self.block_length == 32 {
                let block_bytes = self.block_bytes;
                self.transform_block(&block_bytes);
                self.block_length = 0;
            }
        }
    }

    fn finish_state(mut self) -> Vec<u8> {
        if self.block_length > 0 {
            self.block_bytes[self.block_length..].fill(0);
            let block_bytes = self.block_bytes;
            self.transform_block(&block_bytes);
        }
        self.word_items[14] = (self.counted_bits >> 32) as u32;
        self.word_items[15] = self.counted_bits as u32;
        run_snefru(&mut self.word_items);
        self.word_items[..8]
            .iter()
            .flat_map(|hash_word| hash_word.to_be_bytes())
            .collect()
    }
}

const HAVAL_INITIAL_ITEMS: [u32; 8] = [
    0x243F6A88, 0x85A308D3, 0x13198A2E, 0x03707344, 0xA4093822, 0x299F31D0, 0x082EFA98, 0xEC4E6C89,
];
const HAVAL_K2_ITEMS: [u32; 32] = [
    0x452821E6, 0x38D01377, 0xBE5466CF, 0x34E90C6C, 0xC0AC29B7, 0xC97C50DD, 0x3F84D5B5, 0xB5470917,
    0x9216D5D9, 0x8979FB1B, 0xD1310BA6, 0x98DFB5AC, 0x2FFD72DB, 0xD01ADFB7, 0xB8E1AFED, 0x6A267E96,
    0xBA7C9045, 0xF12C7F99, 0x24A19947, 0xB3916CF7, 0x0801F2E2, 0x858EFC16, 0x636920D8, 0x71574E69,
    0xA458FEA3, 0xF4933D7E, 0x0D95748F, 0x728EB658, 0x718BCD58, 0x82154AEE, 0x7B54A41D, 0xC25A59B5,
];
const HAVAL_K3_ITEMS: [u32; 32] = [
    0x9C30D539, 0x2AF26013, 0xC5D1B023, 0x286085F0, 0xCA417918, 0xB8DB38EF, 0x8E79DCB0, 0x603A180E,
    0x6C9E0E8B, 0xB01E8A3E, 0xD71577C1, 0xBD314B27, 0x78AF2FDA, 0x55605C60, 0xE65525F3, 0xAA55AB94,
    0x57489862, 0x63E81440, 0x55CA396A, 0x2AAB10B6, 0xB4CC5C34, 0x1141E8CE, 0xA15486AF, 0x7C72E993,
    0xB3EE1411, 0x636FBC2A, 0x2BA9C55D, 0x741831F6, 0xCE5C3E16, 0x9B87931E, 0xAFD6BA33, 0x6C24CF5C,
];
const HAVAL_K4_ITEMS: [u32; 32] = [
    0x7A325381, 0x28958677, 0x3B8F4898, 0x6B4BB9AF, 0xC4BFE81B, 0x66282193, 0x61D809CC, 0xFB21A991,
    0x487CAC60, 0x5DEC8032, 0xEF845D5D, 0xE98575B1, 0xDC262302, 0xEB651B88, 0x23893E81, 0xD396ACC5,
    0x0F6D6FF3, 0x83F44239, 0x2E0B4482, 0xA4842004, 0x69C8F04A, 0x9E1F9B5E, 0x21C66842, 0xF6E96C9A,
    0x670C9C61, 0xABD388F0, 0x6A51A0D2, 0xD8542F68, 0x960FA728, 0xAB5133A3, 0x6EEF0B6C, 0x137A3BE4,
];
const HAVAL_K5_ITEMS: [u32; 32] = [
    0xBA3BF050, 0x7EFB2A98, 0xA1F1651D, 0x39AF0176, 0x66CA593E, 0x82430E88, 0x8CEE8619, 0x456F9FB4,
    0x7D84A5C3, 0x3B8B5EBE, 0xE06F75D8, 0x85C12073, 0x401A449F, 0x56C16AA6, 0x4ED3AA62, 0x363F7706,
    0x1BFEDF72, 0x429B023D, 0x37D0D724, 0xD00A1248, 0xDB0FEAD3, 0x49F1C09B, 0x075372C9, 0x80991B7B,
    0x25D479D8, 0xF6E8DEF7, 0xE3FE501A, 0xB6794C3B, 0x976CE0BD, 0x04C006BA, 0xC1A94FB6, 0x409F60C4,
];
const HAVAL_I2_ITEMS: [usize; 32] = [
    5, 14, 26, 18, 11, 28, 7, 16, 0, 23, 20, 22, 1, 10, 4, 8, 30, 3, 21, 9, 17, 24, 29, 6, 19, 12,
    15, 13, 2, 25, 31, 27,
];
const HAVAL_I3_ITEMS: [usize; 32] = [
    19, 9, 4, 20, 28, 17, 8, 22, 29, 14, 25, 12, 24, 30, 16, 26, 31, 15, 7, 3, 1, 0, 18, 27, 13, 6,
    21, 10, 23, 11, 5, 2,
];
const HAVAL_I4_ITEMS: [usize; 32] = [
    24, 4, 0, 14, 2, 7, 28, 23, 26, 6, 30, 20, 18, 25, 19, 3, 22, 11, 31, 21, 8, 27, 12, 9, 1, 29,
    5, 15, 17, 10, 16, 13,
];
const HAVAL_I5_ITEMS: [usize; 32] = [
    27, 3, 21, 26, 17, 11, 20, 29, 19, 0, 12, 7, 13, 8, 31, 10, 5, 9, 14, 30, 18, 6, 28, 24, 2, 23,
    16, 22, 4, 1, 25, 15,
];

/// php-src's `M0`..`M7`: `M_k[i] = (k + 8 - i % 8) % 8`.
fn read_haval_index(table_number: usize, round_index: usize) -> usize {
    (table_number + 8 - round_index % 8) % 8
}

fn compute_haval_f1(x6: u32, x5: u32, x4: u32, x3: u32, x2: u32, x1: u32, x0: u32) -> u32 {
    (x1 & x4) ^ (x2 & x5) ^ (x3 & x6) ^ (x0 & x1) ^ x0
}

fn compute_haval_f2(x6: u32, x5: u32, x4: u32, x3: u32, x2: u32, x1: u32, x0: u32) -> u32 {
    (x1 & x2 & x3)
        ^ (x2 & x4 & x5)
        ^ (x1 & x2)
        ^ (x1 & x4)
        ^ (x2 & x6)
        ^ (x3 & x5)
        ^ (x4 & x5)
        ^ (x0 & x2)
        ^ x0
}

fn compute_haval_f3(x6: u32, x5: u32, x4: u32, x3: u32, x2: u32, x1: u32, x0: u32) -> u32 {
    (x1 & x2 & x3) ^ (x1 & x4) ^ (x2 & x5) ^ (x3 & x6) ^ (x0 & x3) ^ x0
}

fn compute_haval_f4(x6: u32, x5: u32, x4: u32, x3: u32, x2: u32, x1: u32, x0: u32) -> u32 {
    (x1 & x2 & x3)
        ^ (x2 & x4 & x5)
        ^ (x3 & x4 & x6)
        ^ (x1 & x4)
        ^ (x2 & x6)
        ^ (x3 & x4)
        ^ (x3 & x5)
        ^ (x3 & x6)
        ^ (x4 & x5)
        ^ (x4 & x6)
        ^ (x0 & x4)
        ^ x0
}

fn compute_haval_f5(x6: u32, x5: u32, x4: u32, x3: u32, x2: u32, x1: u32, x0: u32) -> u32 {
    (x1 & x4) ^ (x2 & x5) ^ (x3 & x6) ^ (x0 & x1 & x2 & x3) ^ (x0 & x5) ^ x0
}

type HavalFunction = fn(u32, u32, u32, u32, u32, u32, u32) -> u32;

/// One HAVAL pass: the boolean function, which `M` tables feed its seven
/// arguments, and the word order and constants.
struct HavalPass {
    round_function: HavalFunction,
    argument_tables: [usize; 7],
    word_order: Option<&'static [usize; 32]>,
    constant_items: Option<&'static [u32; 32]>,
}

/// The passes of php-src's `PHP_3HAVALTransform`, `PHP_4HAVALTransform`
/// and `PHP_5HAVALTransform`.
fn list_haval_passes(pass_count: u32) -> Vec<HavalPass> {
    let make_pass = |round_function: HavalFunction,
                     argument_tables: [usize; 7],
                     pass_number: usize| HavalPass {
        round_function,
        argument_tables,
        word_order: match pass_number {
            2 => Some(&HAVAL_I2_ITEMS),
            3 => Some(&HAVAL_I3_ITEMS),
            4 => Some(&HAVAL_I4_ITEMS),
            5 => Some(&HAVAL_I5_ITEMS),
            _ => None,
        },
        constant_items: match pass_number {
            2 => Some(&HAVAL_K2_ITEMS),
            3 => Some(&HAVAL_K3_ITEMS),
            4 => Some(&HAVAL_K4_ITEMS),
            5 => Some(&HAVAL_K5_ITEMS),
            _ => None,
        },
    };
    match pass_count {
        3 => vec![
            make_pass(compute_haval_f1, [1, 0, 3, 5, 6, 2, 4], 1),
            make_pass(compute_haval_f2, [4, 2, 1, 0, 5, 3, 6], 2),
            make_pass(compute_haval_f3, [6, 1, 2, 3, 4, 5, 0], 3),
        ],
        4 => vec![
            make_pass(compute_haval_f1, [2, 6, 1, 4, 5, 3, 0], 1),
            make_pass(compute_haval_f2, [3, 5, 2, 0, 1, 6, 4], 2),
            make_pass(compute_haval_f3, [1, 4, 3, 6, 0, 2, 5], 3),
            make_pass(compute_haval_f4, [6, 4, 0, 5, 2, 1, 3], 4),
        ],
        _ => vec![
            make_pass(compute_haval_f1, [3, 4, 1, 0, 5, 2, 6], 1),
            make_pass(compute_haval_f2, [6, 2, 1, 0, 3, 4, 5], 2),
            make_pass(compute_haval_f3, [2, 6, 0, 4, 3, 1, 5], 3),
            make_pass(compute_haval_f4, [1, 5, 3, 2, 0, 4, 6], 4),
            make_pass(compute_haval_f5, [2, 5, 0, 6, 4, 3, 1], 5),
        ],
    }
}

/// HAVAL with 3, 4 or 5 passes and 128 to 256 bits of output.
#[derive(Clone)]
pub struct HavalState {
    state_items: [u32; 8],
    block_bytes: [u8; 128],
    counted_bits: u64,
    pass_count: u32,
    output_bits: u32,
}

impl HavalState {
    pub fn create_state(pass_count: u32, output_bits: u32) -> Self {
        HavalState {
            state_items: HAVAL_INITIAL_ITEMS,
            block_bytes: [0; 128],
            counted_bits: 0,
            pass_count,
            output_bits,
        }
    }

    fn transform_block(&mut self, block_bytes: &[u8]) {
        let mut input_items = [0u32; 32];
        for (word_index, input_word) in input_items.iter_mut().enumerate() {
            let mut word_bytes = [0u8; 4];
            word_bytes.copy_from_slice(&block_bytes[word_index * 4..word_index * 4 + 4]);
            *input_word = u32::from_le_bytes(word_bytes);
        }
        let mut work_items = self.state_items;
        for haval_pass in list_haval_passes(self.pass_count) {
            for round_index in 0..32 {
                let read_word =
                    |table_number: usize| work_items[read_haval_index(table_number, round_index)];
                let [a6, a5, a4, a3, a2, a1, a0] = haval_pass.argument_tables;
                let function_value = (haval_pass.round_function)(
                    read_word(a6),
                    read_word(a5),
                    read_word(a4),
                    read_word(a3),
                    read_word(a2),
                    read_word(a1),
                    read_word(a0),
                );
                let input_word = match haval_pass.word_order {
                    Some(word_order) => input_items[word_order[round_index]],
                    None => input_items[round_index],
                };
                let constant_word = haval_pass
                    .constant_items
                    .map_or(0, |constant_items| constant_items[round_index]);
                work_items[7 - round_index % 8] = function_value
                    .rotate_right(7)
                    .wrapping_add(read_word(7).rotate_right(11))
                    .wrapping_add(input_word)
                    .wrapping_add(constant_word);
            }
        }
        for (state_word, work_word) in self.state_items.iter_mut().zip(work_items) {
            *state_word = state_word.wrapping_add(work_word);
        }
    }

    fn update_state(&mut self, input_bytes: &[u8]) {
        for input_byte in input_bytes {
            let block_index = ((self.counted_bits >> 3) & 0x7f) as usize;
            self.block_bytes[block_index] = *input_byte;
            self.counted_bits = self.counted_bits.wrapping_add(8);
            if block_index == 127 {
                let block_bytes = self.block_bytes;
                self.transform_block(&block_bytes);
            }
        }
    }

    fn finish_state(mut self) -> Vec<u8> {
        let mut trailer_bytes = [0u8; 10];
        trailer_bytes[0] =
            (0x01 | ((self.pass_count & 0x07) << 3) | ((self.output_bits & 0x03) << 6)) as u8;
        trailer_bytes[1] = (self.output_bits >> 2) as u8;
        trailer_bytes[2..].copy_from_slice(&self.counted_bits.to_le_bytes());
        let block_index = ((self.counted_bits >> 3) & 0x7f) as usize;
        let padding_length = if block_index < 118 {
            118 - block_index
        } else {
            246 - block_index
        };
        let mut padding_bytes = vec![0u8; padding_length];
        padding_bytes[0] = 1;
        self.update_state(&padding_bytes);
        self.update_state(&trailer_bytes);
        let state_items = &mut self.state_items;
        let output_words = match self.output_bits {
            128 => {
                let [s4, s5, s6, s7] = [
                    state_items[4],
                    state_items[5],
                    state_items[6],
                    state_items[7],
                ];
                state_items[3] = state_items[3].wrapping_add(
                    (s7 & 0xFF000000) | (s6 & 0x00FF0000) | (s5 & 0x0000FF00) | (s4 & 0x000000FF),
                );
                state_items[2] = state_items[2].wrapping_add(
                    (((s7 & 0x00FF0000) | (s6 & 0x0000FF00) | (s5 & 0x000000FF)) << 8)
                        | ((s4 & 0xFF000000) >> 24),
                );
                state_items[1] = state_items[1].wrapping_add(
                    (((s7 & 0x0000FF00) | (s6 & 0x000000FF)) << 16)
                        | (((s5 & 0xFF000000) | (s4 & 0x00FF0000)) >> 16),
                );
                state_items[0] = state_items[0].wrapping_add(
                    ((s7 & 0x000000FF) << 24)
                        | (((s6 & 0xFF000000) | (s5 & 0x00FF0000) | (s4 & 0x0000FF00)) >> 8),
                );
                4
            }
            160 => {
                let [s5, s6, s7] = [state_items[5], state_items[6], state_items[7]];
                state_items[4] = state_items[4].wrapping_add(
                    ((s7 & 0xFE000000) | (s6 & 0x01F80000) | (s5 & 0x0007F000)) >> 12,
                );
                state_items[3] = state_items[3]
                    .wrapping_add(((s7 & 0x01F80000) | (s6 & 0x0007F000) | (s5 & 0x00000FC0)) >> 6);
                state_items[2] = state_items[2]
                    .wrapping_add((s7 & 0x0007F000) | (s6 & 0x00000FC0) | (s5 & 0x0000003F));
                state_items[1] = state_items[1].wrapping_add(
                    ((s7 & 0x00000FC0) | (s6 & 0x0000003F) | (s5 & 0xFE000000)).rotate_right(25),
                );
                state_items[0] = state_items[0].wrapping_add(
                    ((s7 & 0x0000003F) | (s6 & 0xFE000000) | (s5 & 0x01F80000)).rotate_right(19),
                );
                5
            }
            192 => {
                let [s6, s7] = [state_items[6], state_items[7]];
                state_items[5] =
                    state_items[5].wrapping_add(((s7 & 0xFC000000) | (s6 & 0x03E00000)) >> 21);
                state_items[4] =
                    state_items[4].wrapping_add(((s7 & 0x03E00000) | (s6 & 0x001F0000)) >> 16);
                state_items[3] =
                    state_items[3].wrapping_add(((s7 & 0x001F0000) | (s6 & 0x0000FC00)) >> 10);
                state_items[2] =
                    state_items[2].wrapping_add(((s7 & 0x0000FC00) | (s6 & 0x000003E0)) >> 5);
                state_items[1] = state_items[1].wrapping_add((s7 & 0x000003E0) | (s6 & 0x0000001F));
                state_items[0] = state_items[0]
                    .wrapping_add(((s7 & 0x0000001F) | (s6 & 0xFC000000)).rotate_right(26));
                6
            }
            224 => {
                let s7 = state_items[7];
                state_items[6] = state_items[6].wrapping_add(s7 & 0x0000000F);
                state_items[5] = state_items[5].wrapping_add((s7 >> 4) & 0x0000001F);
                state_items[4] = state_items[4].wrapping_add((s7 >> 9) & 0x0000000F);
                state_items[3] = state_items[3].wrapping_add((s7 >> 13) & 0x0000001F);
                state_items[2] = state_items[2].wrapping_add((s7 >> 18) & 0x0000000F);
                state_items[1] = state_items[1].wrapping_add((s7 >> 22) & 0x0000001F);
                state_items[0] = state_items[0].wrapping_add((s7 >> 27) & 0x0000001F);
                7
            }
            _ => 8,
        };
        state_items[..output_words]
            .iter()
            .flat_map(|state_word| state_word.to_le_bytes())
            .collect()
    }
}
