//! `rand(min, max)`: a uniform whole number from min to max, both
//! included, as PHP 8.5 gives. Like PHP's, it is seeded differently on
//! each run; the numbers are not PHP's (no script can tell which numbers
//! PHP would have picked).
//!
//! The generator is wyrand (64-bit state, one multiply per number); a
//! number in a range uses Lemire's method, so no value is more likely
//! than another. Once `srand` or `mt_srand` gave a seed, the numbers are
//! PHP's own for it (`seeded_source.rs`).

use crate::seeded_source::{is_seeded, use_seeded};

/// How many whole numbers there are from `low_value` to `high_value`
/// (`low_value` <= `high_value`), with 0 for all 2^64 of them: what
/// [`RandomSource::pick_from`] takes.
pub fn measure_range(low_value: i64, high_value: i64) -> u64 {
    (high_value.wrapping_sub(low_value) as u64).wrapping_add(1)
}

/// The seed's next number in a range, as [`RandomSource::pick_random`].
#[cold]
#[inline(never)]
pub fn pick_seeded(low_value: i64, range_size: u64) -> i64 {
    use_seeded(|seeded_source| seeded_source.pick_from(low_value, range_size))
        .expect("the script gave a seed")
}

/// The state of the generator.
#[derive(Debug, Clone)]
pub struct RandomSource {
    random_state: u64,
}

impl RandomSource {
    /// A generator seeded from the clock, the process id and a count of
    /// the generators made so far, so that two made at the same moment
    /// (two requests in the server) differ.
    #[cfg(not(nphp_runtime))]
    pub fn create_seeded() -> RandomSource {
        // A run starts with no seed, whatever this thread ran before.
        crate::seeded_source::start_seeded(None, false);
        static SEEDED_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let clock_nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed_time| elapsed_time.as_nanos() as u64);
        let process_number = u64::from(std::process::id());
        let seeded_count = SEEDED_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut random_source = RandomSource::create_from_seed(
            clock_nanos
                ^ process_number.rotate_left(32)
                ^ seeded_count.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        // Mix the seed once, so close seeds give unrelated numbers.
        random_source.random_state = random_source.produce_bits();
        random_source
    }

    /// A generator that always gives the same numbers, for tests.
    pub fn create_from_seed(seed_value: u64) -> RandomSource {
        RandomSource {
            random_state: seed_value,
        }
    }

    /// `rand(minimum_value, maximum_value)`. When minimum_value is above
    /// maximum_value, PHP picks from maximum_value to minimum_value, and
    /// so does this.
    pub fn pick_number(&mut self, minimum_value: i64, maximum_value: i64) -> i64 {
        let (low_value, high_value) = if minimum_value <= maximum_value {
            (minimum_value, maximum_value)
        } else {
            (maximum_value, minimum_value)
        };
        self.pick_random(low_value, measure_range(low_value, high_value))
    }

    /// What [`RandomSource::create_from_seed`] makes this generator from.
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_state(&self) -> u64 {
        self.random_state
    }

    /// The number `rand` or `mt_rand` gives, from `low_value` on, among
    /// `range_size` values ([`measure_range`]): the seed's next one, when
    /// the script gave a seed.
    #[inline(always)]
    pub fn pick_random(&mut self, low_value: i64, range_size: u64) -> i64 {
        if is_seeded() {
            return pick_seeded(low_value, range_size);
        }
        self.pick_from(low_value, range_size)
    }

    /// A uniform number from `low_value` on, among `range_size` values
    /// ([`measure_range`]); 0 stands for all 2^64 of them. A seed changes
    /// nothing here.
    #[inline(always)]
    pub fn pick_from(&mut self, low_value: i64, range_size: u64) -> i64 {
        if range_size == 0 {
            return self.produce_bits() as i64;
        }
        low_value.wrapping_add(self.pick_below(range_size) as i64)
    }

    /// A uniform number from 0 to `limit_value - 1` (Lemire's method).
    #[inline(always)]
    fn pick_below(&mut self, limit_value: u64) -> u64 {
        let mut wide_product = u128::from(self.produce_bits()) * u128::from(limit_value);
        if (wide_product as u64) < limit_value {
            let rejected_below = limit_value.wrapping_neg() % limit_value;
            while (wide_product as u64) < rejected_below {
                wide_product = u128::from(self.produce_bits()) * u128::from(limit_value);
            }
        }
        (wide_product >> 64) as u64
    }

    /// 64 random bits (wyrand).
    #[inline(always)]
    fn produce_bits(&mut self) -> u64 {
        self.random_state = self.random_state.wrapping_add(0xA076_1D64_78BD_642F);
        let wide_product =
            u128::from(self.random_state) * u128::from(self.random_state ^ 0xE703_7ED1_A0B4_28DB);
        ((wide_product >> 64) as u64) ^ (wide_product as u64)
    }
}

#[cfg(test)]
mod random_source_tests {
    use super::RandomSource;

    #[test]
    fn stays_in_range_and_reaches_both_ends() {
        let mut random_source = RandomSource::create_from_seed(7);
        let mut seen_counts = [0u32; 10];
        for _ in 0..100_000 {
            let picked_number = random_source.pick_number(1, 10);
            assert!((1..=10).contains(&picked_number));
            seen_counts[(picked_number - 1) as usize] += 1;
        }
        // Each value about 10,000 times.
        assert!(
            seen_counts
                .iter()
                .all(|&seen_count| (9_000..11_000).contains(&seen_count)),
            "{seen_counts:?}"
        );
    }

    #[test]
    fn handles_reversed_and_extreme_ranges() {
        let mut random_source = RandomSource::create_from_seed(11);
        for _ in 0..1000 {
            assert!((1..=10).contains(&random_source.pick_number(10, 1)));
            assert_eq!(random_source.pick_number(3, 3), 3);
            assert!(random_source.pick_number(i64::MAX - 1, i64::MAX) >= i64::MAX - 1);
            assert!(random_source.pick_number(i64::MIN, i64::MIN + 1) <= i64::MIN + 1);
            random_source.pick_number(i64::MIN, i64::MAX);
            random_source.pick_number(i64::MAX, i64::MIN);
        }
    }
}
