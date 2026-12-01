//! Randomness for `shuffle()`, `array_rand()` and `str_shuffle()`.

use nphp_ext_api::NativeContext;

/// The request's random generator (xorshift64*, seeded from the clock
/// and the process id).
struct RandomState {
    state_value: u64,
}

impl Default for RandomState {
    fn default() -> Self {
        let clock_seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed_time| elapsed_time.as_nanos() as u64);
        Self {
            state_value: clock_seed ^ (u64::from(std::process::id()) << 32) | 1,
        }
    }
}

impl RandomState {
    fn take_next_value(&mut self) -> u64 {
        self.state_value ^= self.state_value >> 12;
        self.state_value ^= self.state_value << 25;
        self.state_value ^= self.state_value >> 27;
        self.state_value.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

/// A random index below `index_limit` (which must be above 0).
pub fn pick_random_index(native_context: &mut dyn NativeContext, index_limit: usize) -> usize {
    let random_state = native_context
        .get_extension_state()
        .get_state::<RandomState>();
    (random_state.take_next_value() % index_limit as u64) as usize
}
