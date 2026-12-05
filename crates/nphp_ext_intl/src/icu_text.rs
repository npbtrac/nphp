//! Text conversions between PHP's UTF-8 strings and ICU's UTF-16, as
//! php-src's `intl_convert.c` does them (an ill-formed sequence is
//! `U_INVALID_CHAR_FOUND`), and the buffer handling of ICU's "preflight"
//! calls.

use std::ffi::{CStr, CString, c_char};

use nphp_icu_sys::{U_BUFFER_OVERFLOW_ERROR, U_ZERO_ERROR, UChar, UErrorCode, is_icu_failure};

/// `U_INVALID_CHAR_FOUND`.
pub(crate) const U_INVALID_CHAR_FOUND: UErrorCode = 10;
/// `U_ILLEGAL_ARGUMENT_ERROR`.
pub(crate) const U_ILLEGAL_ARGUMENT_ERROR: UErrorCode = 1;
/// `U_MEMORY_ALLOCATION_ERROR`.
pub(crate) const U_MEMORY_ALLOCATION_ERROR: UErrorCode = 7;
/// `U_UNSUPPORTED_ERROR`.
pub(crate) const U_UNSUPPORTED_ERROR: UErrorCode = 16;

/// The longest text ICU takes (lengths are `int32_t`).
const MAX_ICU_LENGTH: usize = i32::MAX as usize;

/// `intl_convert_utf8_to_utf16()`.
pub(crate) fn convert_utf8_to_utf16(text_bytes: &[u8]) -> Result<Vec<u16>, UErrorCode> {
    if text_bytes.len() > MAX_ICU_LENGTH {
        return Err(U_BUFFER_OVERFLOW_ERROR);
    }
    let utf8_text = std::str::from_utf8(text_bytes).map_err(|_| U_INVALID_CHAR_FOUND)?;
    let utf16_items: Vec<u16> = utf8_text.encode_utf16().collect();
    if utf16_items.len() > MAX_ICU_LENGTH {
        return Err(U_BUFFER_OVERFLOW_ERROR);
    }
    Ok(utf16_items)
}

/// `intl_convert_utf16_to_utf8()`.
pub(crate) fn convert_utf16_to_utf8(utf16_items: &[u16]) -> Result<Vec<u8>, UErrorCode> {
    String::from_utf16(utf16_items)
        .map(String::into_bytes)
        .map_err(|_| U_INVALID_CHAR_FOUND)
}

/// The length of a UTF-16 text as ICU takes it.
pub(crate) fn get_icu_length(utf16_items: &[u16]) -> i32 {
    utf16_items.len().min(MAX_ICU_LENGTH) as i32
}

/// Calls an ICU function that writes UTF-16 into a buffer, again with a
/// buffer of the size it asked for when the first was too small.
pub(crate) fn fill_uchar_buffer(
    initial_capacity: usize,
    mut fill_buffer: impl FnMut(*mut UChar, i32, &mut UErrorCode) -> i32,
) -> Result<Vec<u16>, UErrorCode> {
    let mut buffer_items = vec![0u16; initial_capacity.max(1)];
    let mut error_code = U_ZERO_ERROR;
    let mut needed_length = fill_buffer(
        buffer_items.as_mut_ptr(),
        (buffer_items.len() - 1) as i32,
        &mut error_code,
    );
    if error_code == U_BUFFER_OVERFLOW_ERROR && needed_length >= 0 {
        buffer_items = vec![0u16; needed_length as usize + 1];
        error_code = U_ZERO_ERROR;
        needed_length = fill_buffer(
            buffer_items.as_mut_ptr(),
            (buffer_items.len() - 1) as i32,
            &mut error_code,
        );
    }
    if is_icu_failure(error_code) {
        return Err(error_code);
    }
    let used_length = (needed_length.max(0) as usize).min(buffer_items.len() - 1);
    buffer_items.truncate(used_length);
    Ok(buffer_items)
}

/// [`fill_uchar_buffer`] for functions that write `char`s.
pub(crate) fn fill_char_buffer(
    initial_capacity: usize,
    mut fill_buffer: impl FnMut(*mut c_char, i32, &mut UErrorCode) -> i32,
) -> Result<Vec<u8>, UErrorCode> {
    let mut buffer_items = vec![0u8; initial_capacity.max(1)];
    let mut error_code = U_ZERO_ERROR;
    let mut needed_length = fill_buffer(
        buffer_items.as_mut_ptr().cast(),
        (buffer_items.len() - 1) as i32,
        &mut error_code,
    );
    if error_code == U_BUFFER_OVERFLOW_ERROR && needed_length >= 0 {
        buffer_items = vec![0u8; needed_length as usize + 1];
        error_code = U_ZERO_ERROR;
        needed_length = fill_buffer(
            buffer_items.as_mut_ptr().cast(),
            (buffer_items.len() - 1) as i32,
            &mut error_code,
        );
    }
    if is_icu_failure(error_code) {
        return Err(error_code);
    }
    let used_length = (needed_length.max(0) as usize).min(buffer_items.len() - 1);
    buffer_items.truncate(used_length);
    Ok(buffer_items)
}

/// A C string of the bytes up to the first NUL, as C code sees a PHP
/// string that has one.
pub(crate) fn make_c_text(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

/// The bytes of a C string ICU returned; empty for null.
pub(crate) fn read_c_text(text_pointer: *const c_char) -> Vec<u8> {
    if text_pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: ICU returns NUL-terminated strings; they are copied at once.
    unsafe { CStr::from_ptr(text_pointer) }.to_bytes().to_vec()
}

/// ICU's `U8_NEXT()`: the code point at `byte_offset` (negative for an
/// ill-formed sequence) and the offset after it. At the end of the text
/// it reads the terminating NUL, as the C macro does.
pub(crate) fn read_utf8_next(text_bytes: &[u8], byte_offset: usize) -> (i32, usize) {
    let Some(&lead_byte) = text_bytes.get(byte_offset) else {
        return (0, byte_offset + 1);
    };
    let mut next_offset = byte_offset + 1;
    if lead_byte < 0x80 {
        return (i32::from(lead_byte), next_offset);
    }
    let read_trail = |trail_offset: usize| text_bytes.get(trail_offset).copied();
    let (trail_count, mut code_point, first_range) = match lead_byte {
        0xC2..=0xDF => (1, u32::from(lead_byte & 0x1F), 0x80..=0xBF),
        0xE0 => (2, 0, 0xA0..=0xBF),
        0xE1..=0xEC | 0xEE..=0xEF => (2, u32::from(lead_byte & 0x0F), 0x80..=0xBF),
        0xED => (2, 0x0D, 0x80..=0x9F),
        0xF0 => (3, 0, 0x90..=0xBF),
        0xF1..=0xF3 => (3, u32::from(lead_byte & 0x07), 0x80..=0xBF),
        0xF4 => (3, 4, 0x80..=0x8F),
        _ => return (-1, next_offset),
    };
    for trail_index in 0..trail_count {
        let Some(trail_byte) = read_trail(next_offset) else {
            return (-1, next_offset);
        };
        let is_valid = if trail_index == 0 {
            first_range.contains(&trail_byte)
        } else {
            (0x80..=0xBF).contains(&trail_byte)
        };
        if !is_valid {
            return (-1, next_offset);
        }
        code_point = (code_point << 6) | u32::from(trail_byte & 0x3F);
        next_offset += 1;
    }
    (code_point as i32, next_offset)
}
