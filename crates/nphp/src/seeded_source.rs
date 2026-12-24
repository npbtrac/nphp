//! The numbers of `rand` and `mt_rand` after `srand` or `mt_srand` gave
//! them a seed (epic 20, story 6): PHP's own row of numbers for that
//! seed, from its generator, the Mersenne Twister MT19937 of Makoto
//! Matsumoto and Takuji Nishimura. Without a seed the numbers are
//! `random_source.rs`'s, which are faster, and which no script can tell
//! from PHP's.
//!
//! The generator is there only from the seed on (5 KiB), and is one for
//! a whole run: code from `eval` and included files share it. nphp keeps
//! it for the thread that runs the script; a compiled program keeps it on
//! its string heap, at the address in `SEEDED_STATE_FIELD`.

/// How many numbers of 32 bits the generator's state has.
const STATE_LENGTH: usize = 624;
/// The distance between the state's numbers that make a new one.
const STATE_DISTANCE: usize = 397;
/// The largest number `mt_rand()` and `rand()` give with no values.
pub const LARGEST_NUMBER: i64 = 0x7FFF_FFFF;

/// Added to the next number's index in the old variant, so that a compiled
/// program's own code, which knows only the usual one, leaves it to
/// [`SeededSource::pick_from`].
const OLD_VARIANT_MARK: u32 = 1 << 16;
/// Where a compiled program's own code finds the numbers ready, the index
/// of the next one, and how many there are.
#[cfg(not(nphp_runtime))]
pub const READY_WORDS_OFFSET: u32 = core::mem::offset_of!(SeededSource, ready_words) as u32;
#[cfg(not(nphp_runtime))]
pub const NEXT_INDEX_OFFSET: u32 = core::mem::offset_of!(SeededSource, next_index) as u32;
#[cfg(not(nphp_runtime))]
pub const READY_WORD_COUNT: u32 = STATE_LENGTH as u32;

/// The state of the generator.
#[repr(C)]
pub struct SeededSource {
    state_words: [u32; STATE_LENGTH],
    /// What the generator gives for each number of its state, all worked
    /// out when the state is renewed.
    ready_words: [u32; STATE_LENGTH],
    /// The next of `ready_words`, with [`OLD_VARIANT_MARK`] in the old
    /// variant.
    next_index: u32,
    /// `MT_RAND_PHP`: the generator as PHP had it before 7.1, with its
    /// two mistakes.
    is_old_variant: bool,
}

impl SeededSource {
    /// Starts the row of numbers of `seed_number`.
    pub fn fill_state(&mut self, seed_number: u32, is_old_variant: bool) {
        self.is_old_variant = is_old_variant;
        let mut state_word = seed_number;
        self.state_words[0] = state_word;
        for word_index in 1..STATE_LENGTH {
            state_word = 1_812_433_253_u32
                .wrapping_mul(state_word ^ (state_word >> 30))
                .wrapping_add(word_index as u32);
            self.state_words[word_index] = state_word;
        }
        self.renew_state();
    }

    /// The next number of the row, of 32 bits.
    #[inline]
    pub fn produce_word(&mut self) -> u32 {
        let mut word_index = self.next_index & !OLD_VARIANT_MARK;
        if word_index as usize >= STATE_LENGTH {
            self.renew_state();
            word_index = 0;
        }
        self.next_index += 1;
        self.ready_words[word_index as usize]
    }

    /// The number `mt_rand(low, high)` gives: from `low_value` on, among
    /// `range_size` values (0 for all 2^64).
    #[inline]
    pub fn pick_from(&mut self, low_value: i64, range_size: u64) -> i64 {
        let range_distance = range_size.wrapping_sub(1);
        if self.is_old_variant {
            let high_value = low_value.wrapping_add(range_distance as i64);
            let picked_part = f64::from(self.produce_word() >> 1) / (LARGEST_NUMBER as f64 + 1.0);
            let picked_offset = (high_value as f64 - low_value as f64 + 1.0) * picked_part;
            return low_value.wrapping_add(picked_offset as u64 as i64);
        }
        low_value.wrapping_add(pick_within(range_distance, || self.produce_word()) as i64)
    }

    /// Makes the next [`STATE_LENGTH`] numbers of the state.
    #[cold]
    #[inline(never)]
    fn renew_state(&mut self) {
        if self.is_old_variant {
            renew_words::<true>(&mut self.state_words);
        } else {
            renew_words::<false>(&mut self.state_words);
        }
        for (ready_word, &state_word) in self.ready_words.iter_mut().zip(&self.state_words) {
            *ready_word = temper_word(state_word);
        }
        self.next_index = if self.is_old_variant {
            OLD_VARIANT_MARK
        } else {
            0
        };
    }
}

/// The number the generator gives for a number of its state.
#[inline(always)]
fn temper_word(mut state_word: u32) -> u32 {
    state_word ^= state_word >> 11;
    state_word ^= (state_word << 7) & 0x9D2C_5680;
    state_word ^= (state_word << 15) & 0xEFC6_0000;
    state_word ^ (state_word >> 18)
}

/// Each word made from itself, the next one and the one
/// [`STATE_DISTANCE`] after it, counted around the end. In stretches whose
/// words don't need each other's new values, so that the processor makes
/// four at a time.
fn renew_words<const IS_OLD_VARIANT: bool>(state_words: &mut [u32; STATE_LENGTH]) {
    const FIRST_COUNT: usize = STATE_LENGTH - STATE_DISTANCE;
    const LAST_INDEX: usize = STATE_LENGTH - 1;
    let mix_words = |this_word: u32, next_word: u32, far_word: u32| {
        let mixed_word = (this_word & 0x8000_0000) | (next_word & 0x7FFF_FFFF);
        // The old variant looks at the wrong one of the two.
        let odd_word = if IS_OLD_VARIANT { this_word } else { next_word };
        let twist_mask = (odd_word & 1).wrapping_neg() & 0x9908_B0DF;
        far_word ^ (mixed_word >> 1) ^ twist_mask
    };
    // Their far words are old ones.
    let (first_words, far_words) = state_words.split_at_mut(STATE_DISTANCE);
    for word_index in 0..FIRST_COUNT {
        first_words[word_index] = mix_words(
            first_words[word_index],
            first_words[word_index + 1],
            far_words[word_index],
        );
    }
    // Their far words are new ones, made at least one stretch before.
    let mut stretch_start = FIRST_COUNT;
    while stretch_start < LAST_INDEX {
        let stretch_length = FIRST_COUNT.min(LAST_INDEX - stretch_start);
        let (new_words, old_words) = state_words.split_at_mut(stretch_start);
        let far_words = &new_words[stretch_start - FIRST_COUNT..][..stretch_length];
        let old_words = &mut old_words[..=stretch_length];
        for word_index in 0..stretch_length {
            old_words[word_index] = mix_words(
                old_words[word_index],
                old_words[word_index + 1],
                far_words[word_index],
            );
        }
        stretch_start += stretch_length;
    }
    state_words[LAST_INDEX] = mix_words(
        state_words[LAST_INDEX],
        state_words[0],
        state_words[STATE_DISTANCE - 1],
    );
}

/// A number from 0 to `range_distance`, none more likely than another, as
/// PHP picks it from numbers of 32 bits (`php_random_range`).
#[inline(always)]
pub fn pick_within(range_distance: u64, mut produce_word: impl FnMut() -> u32) -> u64 {
    if range_distance <= u64::from(u32::MAX) {
        let mut picked_word = produce_word();
        if range_distance == u64::from(u32::MAX) {
            return u64::from(picked_word);
        }
        let range_size = range_distance as u32 + 1;
        if range_size.is_power_of_two() {
            return u64::from(picked_word & (range_size - 1));
        }
        // Numbers past the last whole range would make the first ones of
        // it more likely.
        // They are among the last `range_size` numbers: the division that
        // finds the limit is for those alone.
        if picked_word > u32::MAX - range_size {
            let word_limit = u32::MAX - (u32::MAX % range_size) - 1;
            while picked_word > word_limit {
                picked_word = produce_word();
            }
        }
        return u64::from(picked_word % range_size);
    }
    let mut produce_pair = || {
        let low_word = u64::from(produce_word());
        low_word | (u64::from(produce_word()) << 32)
    };
    let mut picked_pair = produce_pair();
    if range_distance == u64::MAX {
        return picked_pair;
    }
    let range_size = range_distance + 1;
    if range_size.is_power_of_two() {
        return picked_pair & (range_size - 1);
    }
    let pair_limit = u64::MAX - (u64::MAX % range_size) - 1;
    while picked_pair > pair_limit {
        picked_pair = produce_pair();
    }
    picked_pair % range_size
}

/// Whether the script gave a seed, so that `rand` and `mt_rand` take
/// [`use_seeded`]'s numbers.
#[inline(always)]
pub fn is_seeded() -> bool {
    state_place::is_seeded()
}

/// What `use_source` makes of the generator the script gave a seed;
/// `None` when it gave none.
pub fn use_seeded<Made>(use_source: impl FnOnce(&mut SeededSource) -> Made) -> Option<Made> {
    state_place::use_seeded(use_source)
}

/// `mt_srand(seed)`: from now on the numbers are the row of
/// `seed_number`; `None` for a seed picked at random, which is as no seed
/// at all. Gives `false` when there is no memory for the generator.
pub fn start_seeded(seed_number: Option<u32>, is_old_variant: bool) -> bool {
    let Some(seed_number) = seed_number else {
        state_place::drop_seeded();
        return true;
    };
    state_place::start_seeded(seed_number, is_old_variant)
}

/// Fills `target_bytes` with random bytes fit for secrets, from the
/// system, as `random_bytes` and `random_int` give; `false` when the
/// system has none.
pub fn fill_secure_bytes(target_bytes: &mut [u8]) -> bool {
    const GET_RANDOM_CALL: i64 = 318;
    const INTERRUPTED_ERROR: i64 = -4;
    let mut filled_count = 0;
    while filled_count < target_bytes.len() {
        let left_bytes = &mut target_bytes[filled_count..];
        let mut call_result = GET_RANDOM_CALL;
        // Safety: `getrandom` writes only the bytes it is given.
        unsafe {
            core::arch::asm!(
                "syscall",
                inout("rax") call_result,
                in("rdi") left_bytes.as_mut_ptr(),
                in("rsi") left_bytes.len(),
                in("rdx") 0,
                out("rcx") _,
                out("r11") _,
                options(nostack),
            );
        }
        match call_result {
            1.. => filled_count += call_result as usize,
            INTERRUPTED_ERROR => {}
            _ => return false,
        }
    }
    true
}

/// Where nphp keeps the generator: with the thread that runs the script.
#[cfg(not(nphp_runtime))]
mod state_place {
    use super::{STATE_LENGTH, SeededSource};
    use std::cell::{Cell, RefCell};

    thread_local! {
        static IS_SEEDED: Cell<bool> = const { Cell::new(false) };
        static SEEDED_STATE: RefCell<Option<Box<SeededSource>>> = const { RefCell::new(None) };
    }

    #[inline(always)]
    pub fn is_seeded() -> bool {
        IS_SEEDED.get()
    }

    pub fn use_seeded<Made>(use_source: impl FnOnce(&mut SeededSource) -> Made) -> Option<Made> {
        SEEDED_STATE.with_borrow_mut(|seeded_state| seeded_state.as_deref_mut().map(use_source))
    }

    pub fn start_seeded(seed_number: u32, is_old_variant: bool) -> bool {
        SEEDED_STATE.with_borrow_mut(|seeded_state| {
            seeded_state
                .get_or_insert_with(|| {
                    Box::new(SeededSource {
                        state_words: [0; STATE_LENGTH],
                        ready_words: [0; STATE_LENGTH],
                        next_index: 0,
                        is_old_variant,
                    })
                })
                .fill_state(seed_number, is_old_variant);
        });
        IS_SEEDED.set(true);
        true
    }

    pub fn drop_seeded() {
        IS_SEEDED.set(false);
        SEEDED_STATE.set(None);
    }
}

/// Where a compiled program keeps the generator: in a block of its string
/// heap, which its field gives the address of (0 with no seed).
#[cfg(nphp_runtime)]
mod state_place {
    use super::SeededSource;
    use crate::native_layout::SEEDED_STATE_ADDRESS;
    use crate::text_heap::{TextBlock, find_text_bytes};
    use crate::value_cells::{allocate_uncounted, release_uncounted};

    const _: () = assert!(align_of::<SeededSource>() <= 8);

    fn read_state_block() -> *mut TextBlock {
        // Safety: the field is 8 bytes of the program's memory at a fixed place.
        unsafe { *(SEEDED_STATE_ADDRESS as *const *mut TextBlock) }
    }

    fn write_state_block(state_block: *mut TextBlock) {
        // Safety: the field is 8 bytes of the program's memory at a fixed place.
        unsafe { *(SEEDED_STATE_ADDRESS as *mut *mut TextBlock) = state_block };
    }

    #[inline(always)]
    pub fn is_seeded() -> bool {
        !read_state_block().is_null()
    }

    pub fn use_seeded<Made>(use_source: impl FnOnce(&mut SeededSource) -> Made) -> Option<Made> {
        let state_block = read_state_block();
        if state_block.is_null() {
            return None;
        }
        // Safety: the field holds a live block with room for a generator,
        // filled before the field was written; a program has one thread.
        Some(use_source(unsafe {
            &mut *find_text_bytes(state_block).cast::<SeededSource>()
        }))
    }

    pub fn start_seeded(seed_number: u32, is_old_variant: bool) -> bool {
        let mut state_block = read_state_block();
        if state_block.is_null() {
            state_block = allocate_uncounted(size_of::<SeededSource>() as u64);
            if state_block.is_null() {
                return false;
            }
        }
        // Safety: the block has room for a generator, whose every byte is
        // written before anything reads it; any bytes are valid but for
        // `is_old_variant`, written first.
        unsafe {
            let seeded_source = find_text_bytes(state_block).cast::<SeededSource>();
            core::ptr::write_bytes(seeded_source, 0, 1);
            (*seeded_source).fill_state(seed_number, is_old_variant);
        }
        write_state_block(state_block);
        true
    }

    pub fn drop_seeded() {
        let state_block = read_state_block();
        if !state_block.is_null() {
            write_state_block(core::ptr::null_mut());
            // Safety: a live block of allocate_uncounted, which the field
            // no longer gives.
            unsafe { release_uncounted(state_block) };
        }
    }
}

#[cfg(test)]
mod seeded_source_tests {
    use super::*;

    #[test]
    fn give_php_numbers() {
        // `php -r 'mt_srand(3); ...'`, PHP 8.5.
        assert!(start_seeded(Some(3), false));
        assert!(is_seeded());
        let picked_items = use_seeded(|seeded_source| {
            (
                seeded_source.produce_word() >> 1,
                seeded_source.produce_word() >> 1,
                seeded_source.pick_from(1, 10),
                seeded_source.pick_from(1, 10),
                seeded_source.pick_from(1, 10),
                seeded_source.pick_from(0, 1 << 63),
                seeded_source.pick_from(i64::MIN, 0),
            )
        });
        assert_eq!(
            picked_items,
            Some((
                1_182_829_493,
                151_880_524,
                8,
                8,
                1,
                199_733_984_288_007_112,
                7_248_591_968_324_707_093
            ))
        );
        // The same with `mt_srand(3, MT_RAND_PHP)`.
        assert!(start_seeded(Some(3), true));
        let picked_items = use_seeded(|seeded_source| {
            (
                seeded_source.produce_word() >> 1,
                seeded_source.pick_from(1, 10),
                seeded_source.pick_from(1, 10),
                seeded_source.pick_from(0, 1 << 63),
                seeded_source.pick_from(1, 10),
            )
        });
        assert_eq!(
            picked_items,
            Some((969_637_571, 10, 8, 1_497_594_446_882_013_184, 3))
        );
        assert!(start_seeded(None, false));
        assert!(!is_seeded());
        assert_eq!(use_seeded(|_| ()), None);
    }

    #[test]
    fn fill_every_byte() {
        // 40 bytes that are all 0 come once in 2^320 times.
        let mut secure_bytes = [0_u8; 1000];
        assert!(fill_secure_bytes(&mut secure_bytes));
        assert!(
            secure_bytes
                .chunks(40)
                .all(|byte_part| byte_part.iter().any(|&secure_byte| secure_byte != 0))
        );
        assert!(fill_secure_bytes(&mut []));
    }
}
