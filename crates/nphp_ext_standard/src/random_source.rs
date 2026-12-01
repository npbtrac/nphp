//! Randomness for `shuffle()`, `array_rand()`, `str_shuffle()` and
//! `uniqid()`: the random extension's default engine, as in PHP.

use nphp_ext_api::{NativeContext, NativeError};

/// A random index below `index_limit` (which must be above 0).
pub fn pick_random_index(
    native_context: &mut dyn NativeContext,
    index_limit: usize,
) -> Result<usize, NativeError> {
    Ok(nphp_ext_random::pick_default_range(native_context, 0, index_limit as i64 - 1)? as usize)
}
