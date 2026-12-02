//! The random engines (php-src's `engine_*.c`): Mt19937, PCG64
//! (`PcgOneseq128XslRr64`), Xoshiro256**, and the operating system's
//! CSPRNG.

/// The state length of Mt19937.
const MT_STATE_LENGTH: usize = 624;
const MT_PERIOD_OFFSET: usize = 397;

/// `MT_RAND_MT19937` (the standard algorithm) or `MT_RAND_PHP` (PHP's old,
/// biased one).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MtMode {
    Standard,
    Legacy,
}

/// The Mt19937 state, as php-src keeps it.
#[derive(Clone)]
pub struct MtState {
    pub state_items: [u32; MT_STATE_LENGTH],
    pub read_count: usize,
    pub mt_mode: MtMode,
}

impl MtState {
    pub fn create_seeded(seed_value: u32, mt_mode: MtMode) -> Self {
        let mut mt_state = MtState {
            state_items: [0; MT_STATE_LENGTH],
            read_count: 0,
            mt_mode,
        };
        mt_state.seed_state(seed_value);
        mt_state
    }

    /// php-src's `php_random_mt19937_seed32()`.
    pub fn seed_state(&mut self, seed_value: u32) {
        self.state_items[0] = seed_value;
        for state_index in 1..MT_STATE_LENGTH {
            let previous_value = self.state_items[state_index - 1];
            self.state_items[state_index] = 1_812_433_253u32
                .wrapping_mul(previous_value ^ (previous_value >> 30))
                .wrapping_add(state_index as u32);
        }
        self.reload_state();
    }

    fn reload_state(&mut self) {
        let twist_value = |mix_value: u32, high_value: u32, low_value: u32, mt_mode: MtMode| {
            let mixed_bits = (high_value & 0x8000_0000) | (low_value & 0x7FFF_FFFF);
            let selector_bit = if mt_mode == MtMode::Standard {
                low_value & 1
            } else {
                high_value & 1
            };
            mix_value ^ (mixed_bits >> 1) ^ (0u32.wrapping_sub(selector_bit) & 0x9908_b0df)
        };
        let mt_mode = self.mt_mode;
        let state_items = &mut self.state_items;
        for state_index in 0..MT_STATE_LENGTH - MT_PERIOD_OFFSET {
            state_items[state_index] = twist_value(
                state_items[state_index + MT_PERIOD_OFFSET],
                state_items[state_index],
                state_items[state_index + 1],
                mt_mode,
            );
        }
        for state_index in MT_STATE_LENGTH - MT_PERIOD_OFFSET..MT_STATE_LENGTH - 1 {
            state_items[state_index] = twist_value(
                state_items[state_index + MT_PERIOD_OFFSET - MT_STATE_LENGTH],
                state_items[state_index],
                state_items[state_index + 1],
                mt_mode,
            );
        }
        state_items[MT_STATE_LENGTH - 1] = twist_value(
            state_items[MT_PERIOD_OFFSET - 1],
            state_items[MT_STATE_LENGTH - 1],
            state_items[0],
            mt_mode,
        );
        self.read_count = 0;
    }

    pub fn generate_value(&mut self) -> u32 {
        if self.read_count >= MT_STATE_LENGTH {
            self.reload_state();
        }
        let mut tempered_value = self.state_items[self.read_count];
        self.read_count += 1;
        tempered_value ^= tempered_value >> 11;
        tempered_value ^= (tempered_value << 7) & 0x9d2c_5680;
        tempered_value ^= (tempered_value << 15) & 0xefc6_0000;
        tempered_value ^ (tempered_value >> 18)
    }
}

const PCG_MULTIPLIER: u128 = (2_549_297_995_355_413_924u128 << 64) | 4_865_540_595_714_422_341;
const PCG_INCREMENT: u128 = (6_364_136_223_846_793_005u128 << 64) | 1_442_695_040_888_963_407;

/// `PcgOneseq128XslRr64`'s state.
#[derive(Clone)]
pub struct PcgState {
    pub state_value: u128,
}

impl PcgState {
    pub fn create_seeded(seed_value: u128) -> Self {
        let mut pcg_state = PcgState { state_value: 0 };
        pcg_state.step_state();
        pcg_state.state_value = pcg_state.state_value.wrapping_add(seed_value);
        pcg_state.step_state();
        pcg_state
    }

    fn step_state(&mut self) {
        self.state_value = self
            .state_value
            .wrapping_mul(PCG_MULTIPLIER)
            .wrapping_add(PCG_INCREMENT);
    }

    pub fn generate_value(&mut self) -> u64 {
        self.step_state();
        let mixed_value = ((self.state_value >> 64) as u64) ^ (self.state_value as u64);
        let rotate_count = (self.state_value >> 122) as u32;
        mixed_value.rotate_right(rotate_count)
    }

    /// `jump(int $advance)`: moves the state ahead in logarithmic time.
    pub fn advance_state(&mut self, mut advance_count: u64) {
        let mut current_multiplier = PCG_MULTIPLIER;
        let mut current_increment = PCG_INCREMENT;
        let mut accumulated_multiplier: u128 = 1;
        let mut accumulated_increment: u128 = 0;
        while advance_count > 0 {
            if advance_count & 1 != 0 {
                accumulated_multiplier = accumulated_multiplier.wrapping_mul(current_multiplier);
                accumulated_increment = accumulated_increment
                    .wrapping_mul(current_multiplier)
                    .wrapping_add(current_increment);
            }
            current_increment = current_multiplier
                .wrapping_add(1)
                .wrapping_mul(current_increment);
            current_multiplier = current_multiplier.wrapping_mul(current_multiplier);
            advance_count /= 2;
        }
        self.state_value = accumulated_multiplier
            .wrapping_mul(self.state_value)
            .wrapping_add(accumulated_increment);
    }
}

/// `Xoshiro256StarStar`'s state.
#[derive(Clone)]
pub struct XoshiroState {
    pub state_items: [u64; 4],
}

impl XoshiroState {
    pub fn create_from_seed(mut seed_value: u64) -> Self {
        let mut split_next = || {
            seed_value = seed_value.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut mixed_value = seed_value;
            mixed_value = (mixed_value ^ (mixed_value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            mixed_value = (mixed_value ^ (mixed_value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            mixed_value ^ (mixed_value >> 31)
        };
        XoshiroState {
            state_items: [split_next(), split_next(), split_next(), split_next()],
        }
    }

    pub fn generate_value(&mut self) -> u64 {
        let state_items = &mut self.state_items;
        let result_value = state_items[1]
            .wrapping_mul(5)
            .rotate_left(7)
            .wrapping_mul(9);
        let shifted_value = state_items[1] << 17;
        state_items[2] ^= state_items[0];
        state_items[3] ^= state_items[1];
        state_items[1] ^= state_items[2];
        state_items[0] ^= state_items[3];
        state_items[2] ^= shifted_value;
        state_items[3] = state_items[3].rotate_left(45);
        result_value
    }

    /// `jump()` (2^128 steps) or `jumpLong()` (2^192 steps).
    pub fn jump_state(&mut self, is_long: bool) {
        const JUMP_ITEMS: [u64; 4] = [
            0x180e_c6d3_3cfd_0aba,
            0xd5a6_1266_f0c9_392c,
            0xa958_2618_e03f_c9aa,
            0x39ab_dc45_29b1_661c,
        ];
        const LONG_JUMP_ITEMS: [u64; 4] = [
            0x76e1_5d3e_fefd_cbbf,
            0xc500_4e44_1c52_2fb3,
            0x7771_0069_854e_e241,
            0x3910_9bb0_2acb_e635,
        ];
        let jump_items = if is_long { LONG_JUMP_ITEMS } else { JUMP_ITEMS };
        let mut combined_items = [0u64; 4];
        for jump_word in jump_items {
            for bit_index in 0..64 {
                if jump_word & (1u64 << bit_index) != 0 {
                    for (combined_word, state_word) in
                        combined_items.iter_mut().zip(self.state_items)
                    {
                        *combined_word ^= state_word;
                    }
                }
                self.generate_value();
            }
        }
        self.state_items = combined_items;
    }
}

/// Random bytes from the operating system.
pub fn fill_secure_bytes(target_bytes: &mut [u8]) -> bool {
    getrandom::getrandom(target_bytes).is_ok()
}

pub fn generate_secure_value() -> u64 {
    let mut value_bytes = [0u8; 8];
    fill_secure_bytes(&mut value_bytes);
    u64::from_le_bytes(value_bytes)
}
