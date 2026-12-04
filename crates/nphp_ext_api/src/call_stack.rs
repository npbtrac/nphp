//! PHP's call stack limit (`zend_call_stack.c`): code that recurses on
//! the native stack (encoding nested arrays, filtering nested input, ...)
//! asks [`check_stack_limit`] before going one level deeper, so deeply
//! nested input throws an `Error` instead of overflowing the stack.

use std::cell::Cell;

use crate::NativeContext;

/// The real stack nphp always keeps free, whatever the settings say, so
/// that `zend.max_allowed_stack_size=-1` can never crash nphp.
const SAFETY_RESERVE_SIZE: usize = 256 * 1024;

/// The smallest `zend.reserved_stack_size` (`ZEND_ALLOCA_MAX_SIZE + 16K`),
/// also used when it is 0.
const MINIMUM_RESERVED_SIZE: usize = 48 * 1024;

/// Farther than this from the remembered base, the stack is another one
/// (a segment nested fibers run on), whose size the settings don't
/// describe; used when the main stack's bounds aren't known.
const SAME_STACK_DISTANCE: usize = 1 << 32;

thread_local! {
    static STACK_BASE_ADDRESS: Cell<usize> = const { Cell::new(0) };
    /// The lowest and highest address of the main thread's real stack, when
    /// [`find_main_stack_bound`] could tell (0 and 0 otherwise).
    static MAIN_STACK_BOUND: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// Remembers the current stack position as the base the stack size is
/// measured from (`EG(stack_base)`), and where the real stack ends. The
/// engine calls this when a script starts.
pub fn remember_stack_base() {
    let base_marker = 0u8;
    let base_address = std::hint::black_box(&base_marker) as *const u8 as usize;
    STACK_BASE_ADDRESS.with(|base_cell| base_cell.set(base_address));
    let stack_bound = find_main_stack_bound(base_address).unwrap_or((0, 0));
    MAIN_STACK_BOUND.with(|bound_cell| bound_cell.set(stack_bound));
}

/// php-src's `zend_call_stack_overflowed()`: `Some(maximum size)` when the
/// stack used is past `zend.max_allowed_stack_size - zend.reserved_stack_size`
/// (or the real stack is nearly full); the size is the one
/// [`describe_stack_error`] reports.
pub fn check_stack_limit(native_context: &dyn NativeContext) -> Option<usize> {
    let current_marker = 0u8;
    let current_address = std::hint::black_box(&current_marker) as *const u8 as usize;
    let base_address = STACK_BASE_ADDRESS.with(Cell::get);
    // Outside the main stack's known bounds, this is another stack (a
    // segment a nested fiber runs on), whatever the distance.
    let (lowest_address, highest_address) = MAIN_STACK_BOUND.with(Cell::get);
    let is_other_stack = lowest_address != 0
        && !(lowest_address < current_address && current_address <= highest_address);
    let used_size = (base_address != 0 && !is_other_stack)
        .then(|| base_address.checked_sub(current_address))
        .flatten()
        .filter(|used_size| *used_size < SAME_STACK_DISTANCE);
    let reserved_size = read_quantity(native_context, "zend.reserved_stack_size")
        .filter(|reserved_size| *reserved_size > 0)
        .map_or(MINIMUM_RESERVED_SIZE, |reserved_size| {
            usize::try_from(reserved_size).map_or(MINIMUM_RESERVED_SIZE, |reserved_size| {
                reserved_size.max(MINIMUM_RESERVED_SIZE)
            })
        });
    let allowed_size = read_quantity(native_context, "zend.max_allowed_stack_size")
        .and_then(|maximum_size| usize::try_from(maximum_size).ok())
        .filter(|maximum_size| *maximum_size > 0)
        .map(|maximum_size| maximum_size.saturating_sub(reserved_size));
    if let (Some(allowed_size), Some(used_size)) = (allowed_size, used_size)
        && used_size >= allowed_size
    {
        return Some(allowed_size);
    }
    let remaining_size = read_remaining_size(current_address)?;
    if remaining_size >= SAFETY_RESERVE_SIZE.max(reserved_size) {
        return None;
    }
    // Past the real stack's end: the configured size, or, when it is
    // auto-detected (0) or unlimited (-1), the whole stack.
    Some(
        allowed_size.unwrap_or_else(|| {
            (used_size.unwrap_or(0) + remaining_size).saturating_sub(reserved_size)
        }),
    )
}

/// How much real stack the current thread has left: from the main
/// thread's bounds when they are known (see [`remember_stack_base`]), or
/// else from `stacker` (other threads, fiber stacks). Use this instead of
/// `stacker::remaining_stack()`, which sees only a few pages of the main
/// thread's stack under musl.
pub fn read_remaining_stack() -> Option<usize> {
    let current_marker = 0u8;
    let current_address = std::hint::black_box(&current_marker) as *const u8 as usize;
    read_remaining_size(current_address)
}

fn read_remaining_size(current_address: usize) -> Option<usize> {
    let (lowest_address, highest_address) = MAIN_STACK_BOUND.with(Cell::get);
    if lowest_address < current_address && current_address <= highest_address {
        return Some(current_address - lowest_address);
    }
    stacker::remaining_stack()
}

/// php-src's `zend_call_stack_get_linux_proc_maps()`: on the main thread,
/// the mapping in `/proc/self/maps` that holds `stack_address` ends at the
/// stack's base, and the stack may grow down from there by
/// `RLIMIT_STACK`, or up to the mapping below it. Thread libraries can't
/// tell this for the main thread (musl reports only the part already
/// used), so `stacker` alone would see a stack of a few pages there.
#[cfg(target_os = "linux")]
fn find_main_stack_bound(stack_address: usize) -> Option<(usize, usize)> {
    // SAFETY: getpid and gettid have no preconditions.
    let is_main_thread =
        unsafe { i64::from(libc::getpid()) == libc::syscall(libc::SYS_gettid) as i64 };
    if !is_main_thread {
        return None;
    }
    let map_text = std::fs::read_to_string("/proc/self/maps").ok()?;
    let mut previous_end = 0usize;
    let mut stack_end = None;
    for map_line in map_text.lines() {
        let address_range = map_line.split_whitespace().next()?;
        let (start_text, end_text) = address_range.split_once('-')?;
        let start_address = usize::from_str_radix(start_text, 16).ok()?;
        let end_address = usize::from_str_radix(end_text, 16).ok()?;
        if start_address <= stack_address && stack_address <= end_address {
            stack_end = Some(end_address);
            break;
        }
        previous_end = end_address;
    }
    let stack_end = stack_end?;
    let mut stack_limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes one rlimit into the struct it is given.
    if unsafe { libc::getrlimit(libc::RLIMIT_STACK, &mut stack_limit) } != 0
        || stack_limit.rlim_cur == libc::RLIM_INFINITY
    {
        return None;
    }
    let maximum_size = usize::try_from(stack_limit.rlim_cur)
        .ok()?
        .min(stack_end.saturating_sub(previous_end));
    Some((stack_end - maximum_size, stack_end))
}

#[cfg(not(target_os = "linux"))]
fn find_main_stack_bound(_stack_address: usize) -> Option<(usize, usize)> {
    None
}

/// The message of the `Error` php-src's `zend_call_stack_size_error()`
/// throws.
pub fn describe_stack_error(maximum_size: usize) -> String {
    format!(
        "Maximum call stack size of {maximum_size} bytes (zend.max_allowed_stack_size - zend.reserved_stack_size) reached. Infinite recursion?"
    )
}

/// An INI quantity such as `512K` (`zend_ini_parse_quantity()`), or `None`
/// when the setting is missing or isn't a number.
fn read_quantity(native_context: &dyn NativeContext, setting_name: &str) -> Option<i64> {
    let setting_value = native_context.read_ini_value(setting_name)?;
    parse_ini_quantity(setting_value.get_byte_slice())
}

/// `zend_ini_parse_quantity()` without its warnings: an optionally signed
/// integer (decimal, `0x`, `0o`, `0b` or a leading-0 octal) and an optional
/// `K`, `M` or `G` suffix.
fn parse_ini_quantity(quantity_bytes: &[u8]) -> Option<i64> {
    let trimmed_bytes = quantity_bytes.trim_ascii();
    let (is_negative, unsigned_bytes) = match trimmed_bytes.split_first() {
        Some((b'-', rest_bytes)) => (true, rest_bytes),
        Some((b'+', rest_bytes)) => (false, rest_bytes),
        _ => (false, trimmed_bytes),
    };
    let (number_base, digit_bytes) = match unsigned_bytes {
        [b'0', b'x' | b'X', rest_bytes @ ..] => (16, rest_bytes),
        [b'0', b'o' | b'O', rest_bytes @ ..] => (8, rest_bytes),
        [b'0', b'b' | b'B', rest_bytes @ ..] => (2, rest_bytes),
        [b'0', rest_bytes @ ..] if !rest_bytes.is_empty() => (8, rest_bytes),
        _ => (10, unsigned_bytes),
    };
    let digit_count = digit_bytes
        .iter()
        .take_while(|digit_byte| char::from(**digit_byte).is_digit(number_base))
        .count();
    if digit_count == 0 {
        return (unsigned_bytes == b"0").then_some(0);
    }
    let digit_text = std::str::from_utf8(&digit_bytes[..digit_count]).ok()?;
    let mut quantity_value = i64::from_str_radix(digit_text, number_base).ok()?;
    let multiplier_value = match digit_bytes[digit_count..].trim_ascii() {
        b"" => 1,
        b"k" | b"K" => 1 << 10,
        b"m" | b"M" => 1 << 20,
        b"g" | b"G" => 1 << 30,
        _ => return None,
    };
    quantity_value = quantity_value.checked_mul(multiplier_value)?;
    Some(if is_negative {
        -quantity_value
    } else {
        quantity_value
    })
}

#[cfg(test)]
mod tests {
    use super::parse_ini_quantity;

    #[test]
    fn parse_quantity_suffix() {
        assert_eq!(parse_ini_quantity(b"256K"), Some(262_144));
        assert_eq!(parse_ini_quantity(b" 2m "), Some(2_097_152));
        assert_eq!(parse_ini_quantity(b"-1"), Some(-1));
        assert_eq!(parse_ini_quantity(b"0"), Some(0));
        assert_eq!(parse_ini_quantity(b"0x10"), Some(16));
        assert_eq!(parse_ini_quantity(b"010"), Some(8));
        assert_eq!(parse_ini_quantity(b"abc"), None);
        assert_eq!(parse_ini_quantity(b"99999999999999999999G"), None);
    }
}
