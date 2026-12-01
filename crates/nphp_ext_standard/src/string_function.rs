//! String functions.

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpString, PhpValue,
};

/// `strtoupper(string $string): string` (ASCII only, as in PHP 8).
pub fn run_strtoupper(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(PhpValue::String(PhpString::from(
        source_text.get_byte_slice().to_ascii_uppercase().as_slice(),
    )))
}

/// `strtolower(string $string): string` (ASCII only, as in PHP 8).
pub fn run_strtolower(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(PhpValue::String(PhpString::from(
        source_text.get_byte_slice().to_ascii_lowercase().as_slice(),
    )))
}

/// `str_repeat(string $string, int $times): string`
pub fn run_str_repeat(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let repeat_count = native_context.read_int_argument(1);
    if repeat_count < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "times",
            "must be greater than or equal to 0",
        ));
    }
    let total_length = source_text
        .get_length()
        .checked_mul(repeat_count as usize)
        .filter(|total_length| *total_length < isize::MAX as usize);
    let Some(_) = total_length else {
        return Err(NativeError::create_throw(
            "Error",
            "Possible integer overflow in memory allocation",
        ));
    };
    Ok(PhpValue::String(PhpString::from(
        source_text
            .get_byte_slice()
            .repeat(repeat_count as usize)
            .as_slice(),
    )))
}

/// `str_contains(string $haystack, string $needle): bool`
pub fn run_str_contains(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    Ok(PhpValue::Bool(
        find_byte_slice(
            haystack_text.get_byte_slice(),
            needle_text.get_byte_slice(),
            0,
        )
        .is_some(),
    ))
}

/// `str_starts_with(string $haystack, string $needle): bool`
pub fn run_str_starts_with(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    Ok(PhpValue::Bool(
        haystack_text
            .get_byte_slice()
            .starts_with(needle_text.get_byte_slice()),
    ))
}

/// `str_ends_with(string $haystack, string $needle): bool`
pub fn run_str_ends_with(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    Ok(PhpValue::Bool(
        haystack_text
            .get_byte_slice()
            .ends_with(needle_text.get_byte_slice()),
    ))
}

/// The first position of `needle_slice` in `haystack_slice` at or after
/// `start_offset`.
pub fn find_byte_slice(
    haystack_slice: &[u8],
    needle_slice: &[u8],
    start_offset: usize,
) -> Option<usize> {
    if needle_slice.is_empty() {
        return (start_offset <= haystack_slice.len()).then_some(start_offset);
    }
    haystack_slice
        .get(start_offset..)?
        .windows(needle_slice.len())
        .position(|window_slice| window_slice == needle_slice)
        .map(|found_offset| found_offset + start_offset)
}
