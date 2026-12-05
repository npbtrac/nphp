//! The `grapheme_*()` functions, ported from php-src's
//! `ext/intl/grapheme`: string functions that count in grapheme clusters
//! (ICU's character break iterator) instead of bytes.

use std::ffi::c_char;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString, PhpValue,
    make_string_value,
};
use nphp_icu_sys::{
    U_ZERO_ERROR, UBRK_CHARACTER, UBRK_DONE, UBreakIterator, UErrorCode, USEARCH_DONE,
    UStringSearch, UText, is_icu_failure,
};

use crate::icu_text::{
    U_ILLEGAL_ARGUMENT_ERROR, convert_utf8_to_utf16, convert_utf16_to_utf8, get_icu_length,
    make_c_text,
};
use crate::intl_error::{set_global_custom_message, set_global_error, set_global_error_code};

const EXTRACT_TYPE_COUNT: i64 = 0;
const EXTRACT_TYPE_MAXCHARS: i64 = 2;
/// `UINT_MAX / 4`.
const MAX_SPLIT_LENGTH: i64 = 1073741823;
/// `UCOL_STRENGTH` and `UCOL_SECONDARY`.
const COLLATION_STRENGTH_ATTRIBUTE: i32 = 5;
const COLLATION_SECONDARY_STRENGTH: i32 = 1;

/// An owned character break iterator.
struct OwnedBreakIterator(*mut UBreakIterator);

impl OwnedBreakIterator {
    /// `grapheme_get_break_iterator()`.
    fn open_iterator() -> Result<Self, UErrorCode> {
        nphp_icu_sys::load_icu_data();
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: no text yet; the caller owns the iterator.
        let iterator_pointer = unsafe {
            nphp_icu_sys::ubrk_open(
                UBRK_CHARACTER,
                std::ptr::null(),
                std::ptr::null(),
                0,
                &mut error_code,
            )
        };
        let owned_iterator = OwnedBreakIterator(iterator_pointer);
        if is_icu_failure(error_code) || iterator_pointer.is_null() {
            return Err(if is_icu_failure(error_code) {
                error_code
            } else {
                crate::icu_text::U_MEMORY_ALLOCATION_ERROR
            });
        }
        Ok(owned_iterator)
    }

    /// `ubrk_setText()`: the text must outlive the iteration.
    fn set_text(&self, text_items: &[u16]) -> UErrorCode {
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the iterator is open; callers keep the text alive while
        // they iterate.
        unsafe {
            nphp_icu_sys::ubrk_setText(
                self.0,
                text_items.as_ptr(),
                get_icu_length(text_items),
                &mut error_code,
            )
        };
        error_code
    }

    fn move_next(&self) -> i32 {
        // SAFETY: the iterator is open.
        unsafe { nphp_icu_sys::ubrk_next(self.0) }
    }

    fn move_previous(&self) -> i32 {
        // SAFETY: the iterator is open.
        unsafe { nphp_icu_sys::ubrk_previous(self.0) }
    }

    fn move_first(&self) -> i32 {
        // SAFETY: the iterator is open.
        unsafe { nphp_icu_sys::ubrk_first(self.0) }
    }

    fn move_last(&self) -> i32 {
        // SAFETY: the iterator is open.
        unsafe { nphp_icu_sys::ubrk_last(self.0) }
    }

    fn get_current(&self) -> i32 {
        // SAFETY: the iterator is open.
        unsafe { nphp_icu_sys::ubrk_current(self.0) }
    }

    /// `grapheme_count_graphemes()`.
    fn count_graphemes(&self, text_items: &[u16]) -> i32 {
        self.set_text(text_items);
        let mut grapheme_count = 0;
        while self.move_next() != UBRK_DONE {
            grapheme_count += 1;
        }
        grapheme_count
    }

    /// `grapheme_get_haystack_offset()`: the UTF-16 position `offset`
    /// graphemes from the start (or the end when negative); -1 when the
    /// text is shorter.
    fn find_haystack_offset(&self, mut grapheme_offset: i32) -> i32 {
        if grapheme_offset == 0 {
            return 0;
        }
        let is_backward = grapheme_offset < 0;
        if is_backward {
            self.move_last();
        }
        let mut break_position = 0;
        while break_position != UBRK_DONE && grapheme_offset != 0 {
            break_position = if is_backward {
                self.move_previous()
            } else {
                self.move_next()
            };
            if break_position != UBRK_DONE {
                grapheme_offset += if is_backward { 1 } else { -1 };
            }
        }
        if grapheme_offset != 0 {
            return -1;
        }
        break_position
    }
}

impl Drop for OwnedBreakIterator {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: opened by ubrk_open, closed once.
            unsafe { nphp_icu_sys::ubrk_close(self.0) };
        }
    }
}

/// An owned UTF-8 `UText`.
struct OwnedUnicodeText(*mut UText);

impl OwnedUnicodeText {
    fn open_text(text_bytes: &[u8]) -> Result<Self, UErrorCode> {
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: ICU allocates the UText; the bytes outlive it (callers
        // keep them alive).
        let text_pointer = unsafe {
            nphp_icu_sys::utext_openUTF8(
                std::ptr::null_mut(),
                text_bytes.as_ptr() as *const c_char,
                text_bytes.len() as i64,
                &mut error_code,
            )
        };
        let owned_text = OwnedUnicodeText(text_pointer);
        if is_icu_failure(error_code) || text_pointer.is_null() {
            return Err(if is_icu_failure(error_code) {
                error_code
            } else {
                crate::icu_text::U_MEMORY_ALLOCATION_ERROR
            });
        }
        Ok(owned_text)
    }
}

impl Drop for OwnedUnicodeText {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: opened by utext_openUTF8, closed once.
            unsafe { nphp_icu_sys::utext_close(self.0) };
        }
    }
}

/// An owned string search.
struct OwnedStringSearch(*mut UStringSearch);

impl Drop for OwnedStringSearch {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: opened by usearch_open, closed once.
            unsafe { nphp_icu_sys::usearch_close(self.0) };
        }
    }
}

/// `grapheme_ascii_check()`: whether the text is ASCII without "\r\n".
fn is_plain_ascii(text_bytes: &[u8]) -> bool {
    text_bytes
        .iter()
        .enumerate()
        .all(|(byte_index, text_byte)| {
            *text_byte <= 0x7f
                && !(*text_byte == b'\r' && text_bytes.get(byte_index + 1) == Some(&b'\n'))
        })
}

/// `php_memnstr()`: the first position of the needle at or after `start`.
fn find_bytes(haystack_bytes: &[u8], needle_bytes: &[u8], start_index: usize) -> Option<usize> {
    let search_bytes = haystack_bytes.get(start_index..)?;
    if needle_bytes.is_empty() {
        return Some(start_index);
    }
    search_bytes
        .windows(needle_bytes.len())
        .position(|window_bytes| window_bytes == needle_bytes)
        .map(|found_index| found_index + start_index)
}

/// `U8_IS_LEAD()`.
fn is_utf8_lead(text_byte: u8) -> bool {
    text_byte.wrapping_sub(0xc2) <= 0x32
}

/// `U8_IS_TRAIL()`.
fn is_utf8_trail(text_byte: u8) -> bool {
    (text_byte as i8) < -0x40
}

/// `U8_FWD_1()`: the position after the code point at `byte_index`.
fn skip_utf8_char(text_bytes: &[u8], mut byte_index: usize) -> usize {
    const LEAD3_T1_BITS: &[u8; 16] =
        b"\x20\x30\x30\x30\x30\x30\x30\x30\x30\x30\x30\x30\x30\x10\x30\x30";
    const LEAD4_T1_BITS: &[u8; 16] =
        b"\x00\x00\x00\x00\x00\x00\x00\x00\x1E\x0F\x0F\x0F\x00\x00\x00\x00";
    let text_length = text_bytes.len();
    let Some(&lead_byte) = text_bytes.get(byte_index) else {
        return byte_index + 1;
    };
    byte_index += 1;
    if !is_utf8_lead(lead_byte) || byte_index == text_length {
        return byte_index;
    }
    let first_trail = text_bytes[byte_index];
    if (0xe0..0xf0).contains(&lead_byte) {
        if LEAD3_T1_BITS[usize::from(lead_byte & 0xf)] & (1 << (first_trail >> 5)) != 0 {
            byte_index += 1;
            if byte_index != text_length && is_utf8_trail(text_bytes[byte_index]) {
                byte_index += 1;
            }
        }
    } else if lead_byte < 0xe0 {
        if is_utf8_trail(first_trail) {
            byte_index += 1;
        }
    } else if LEAD4_T1_BITS[usize::from(first_trail >> 4)] & (1 << (lead_byte & 7)) != 0 {
        byte_index += 1;
        if byte_index != text_length && is_utf8_trail(text_bytes[byte_index]) {
            byte_index += 1;
            if byte_index != text_length && is_utf8_trail(text_bytes[byte_index]) {
                byte_index += 1;
            }
        }
    }
    byte_index
}

/// `OUTSIDE_STRING()`.
fn is_outside_string(offset_value: i64, text_length: usize) -> bool {
    offset_value <= i64::from(i32::MIN)
        || offset_value > i64::from(i32::MAX)
        || if offset_value < 0 {
            -offset_value > text_length as i64
        } else {
            offset_value > text_length as i64
        }
}

/// A `Z_PARAM_PATH` locale argument: no NUL bytes.
fn read_locale_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<PhpString, NativeError> {
    if !native_context.is_argument_passed(parameter_index) {
        return Ok(PhpString::from(&b""[..]));
    }
    let locale_text = native_context.read_string_argument(parameter_index);
    if locale_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "locale",
            "must not contain any null bytes",
        ));
    }
    Ok(locale_text)
}

fn read_optional_int(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    default_value: i64,
) -> i64 {
    if native_context.is_argument_passed(parameter_index) {
        native_context.read_int_argument(parameter_index)
    } else {
        default_value
    }
}

fn create_offset_error(native_context: &mut dyn NativeContext) -> NativeError {
    native_context.create_argument_error(
        "ValueError",
        3,
        "offset",
        "must be contained in argument #1 ($haystack)",
    )
}

/// What `grapheme_strpos_utf16()` searches for.
struct SearchRequest<'a> {
    haystack_bytes: &'a [u8],
    needle_bytes: &'a [u8],
    grapheme_offset: i32,
    ignores_case: bool,
    is_last: bool,
    locale_bytes: &'a [u8],
}

/// `grapheme_strpos_utf16()`: the grapheme position of the match and the
/// code point position, or -1.
fn search_graphemes(
    native_context: &mut dyn NativeContext,
    search_request: &SearchRequest<'_>,
) -> Result<(i32, i32), NativeError> {
    let SearchRequest {
        haystack_bytes,
        needle_bytes,
        grapheme_offset,
        ignores_case,
        is_last,
        locale_bytes,
    } = *search_request;
    if haystack_bytes.is_empty() && !needle_bytes.is_empty() {
        return Ok((-1, -1));
    }
    let fail_search = |native_context: &mut dyn NativeContext, error_code, error_text: &str| {
        set_global_error(native_context, error_code, error_text);
        Ok((-1, -1))
    };
    let haystack_items = match convert_utf8_to_utf16(haystack_bytes) {
        Ok(haystack_items) => haystack_items,
        Err(error_code) => {
            return fail_search(
                native_context,
                error_code,
                "Error converting input string to UTF-16",
            );
        }
    };
    let needle_items = match convert_utf8_to_utf16(needle_bytes) {
        Ok(needle_items) => needle_items,
        Err(error_code) => {
            return fail_search(
                native_context,
                error_code,
                "Error converting needle string to UTF-16",
            );
        }
    };
    let break_iterator = match OwnedBreakIterator::open_iterator() {
        Ok(break_iterator) => break_iterator,
        Err(error_code) => {
            return fail_search(native_context, error_code, "Failed to get iterator");
        }
    };
    let error_code = break_iterator.set_text(&haystack_items);
    if is_icu_failure(error_code) {
        return fail_search(native_context, error_code, "Failed to set up iterator");
    }
    if needle_items.is_empty() {
        let offset_position = break_iterator.find_haystack_offset(grapheme_offset);
        if offset_position == -1 {
            return Err(create_offset_error(native_context));
        }
        let grapheme_count = if is_last && grapheme_offset >= 0 {
            break_iterator.count_graphemes(&haystack_items)
        } else {
            break_iterator.count_graphemes(&haystack_items[..offset_position as usize])
        };
        return Ok((grapheme_count, -1));
    }
    let locale_text = make_c_text(locale_bytes);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the needle, the haystack, the locale and the iterator
    // outlive the search.
    let string_search = OwnedStringSearch(unsafe {
        nphp_icu_sys::usearch_open(
            needle_items.as_ptr(),
            get_icu_length(&needle_items),
            haystack_items.as_ptr(),
            get_icu_length(&haystack_items),
            locale_text.as_ptr(),
            break_iterator.0,
            &mut error_code,
        )
    });
    if is_icu_failure(error_code) || string_search.0.is_null() {
        return fail_search(native_context, error_code, "Error creating search object");
    }
    if ignores_case {
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the search is open and owns its collator.
        unsafe {
            let search_collator = nphp_icu_sys::usearch_getCollator(string_search.0);
            nphp_icu_sys::ucol_setAttribute(
                search_collator,
                COLLATION_STRENGTH_ATTRIBUTE,
                COLLATION_SECONDARY_STRENGTH,
                &mut error_code,
            );
        }
        if is_icu_failure(error_code) {
            return fail_search(
                native_context,
                error_code,
                "Error setting collation strength",
            );
        }
        // SAFETY: the search is open.
        unsafe { nphp_icu_sys::usearch_reset(string_search.0) };
    }
    let mut offset_position = 0;
    if grapheme_offset != 0 {
        offset_position = break_iterator.find_haystack_offset(grapheme_offset);
        if offset_position == -1 {
            return Err(create_offset_error(native_context));
        }
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the search is open.
        unsafe {
            nphp_icu_sys::usearch_setOffset(
                string_search.0,
                if is_last { 0 } else { offset_position },
                &mut error_code,
            )
        };
        if is_icu_failure(error_code) {
            return fail_search(native_context, error_code, "Invalid search offset");
        }
    }
    let mut error_code = U_ZERO_ERROR;
    let match_position = if is_last {
        if grapheme_offset >= 0 {
            // SAFETY: the search is open.
            let match_position =
                unsafe { nphp_icu_sys::usearch_last(string_search.0, &mut error_code) };
            if match_position < offset_position {
                USEARCH_DONE
            } else {
                match_position
            }
        } else {
            // Searching backwards is broken in ICU: search forwards.
            let mut previous_position = USEARCH_DONE;
            loop {
                // SAFETY: the search is open.
                let match_position =
                    unsafe { nphp_icu_sys::usearch_next(string_search.0, &mut error_code) };
                if match_position == USEARCH_DONE || match_position > offset_position {
                    break previous_position;
                }
                previous_position = match_position;
                // SAFETY: the iterator is open.
                let next_position =
                    unsafe { nphp_icu_sys::ubrk_following(break_iterator.0, match_position) };
                if next_position == UBRK_DONE {
                    break previous_position;
                }
                // SAFETY: the search is open.
                unsafe {
                    nphp_icu_sys::usearch_setOffset(string_search.0, next_position, &mut error_code)
                };
                if is_icu_failure(error_code) {
                    return fail_search(native_context, error_code, "Invalid search offset");
                }
            }
        }
    } else {
        // SAFETY: the search is open.
        unsafe { nphp_icu_sys::usearch_next(string_search.0, &mut error_code) }
    };
    if is_icu_failure(error_code) {
        return fail_search(native_context, error_code, "Error looking up string");
    }
    // SAFETY: the iterator is open.
    let is_boundary = match_position != USEARCH_DONE
        && unsafe { nphp_icu_sys::ubrk_isBoundary(break_iterator.0, match_position) } != 0;
    if !is_boundary {
        return Ok((-1, -1));
    }
    let prefix_end = (match_position.max(0) as usize).min(haystack_items.len());
    let grapheme_position = break_iterator.count_graphemes(&haystack_items[..prefix_end]);
    // SAFETY: the prefix is part of the haystack.
    let char_position =
        unsafe { nphp_icu_sys::u_countChar32(haystack_items.as_ptr(), prefix_end as i32) };
    drop(string_search);
    Ok((grapheme_position, char_position))
}

/// `grapheme_strlen(string $string): int|false|null`
pub(crate) fn run_grapheme_strlen(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let source_bytes = source_text.get_byte_slice();
    if is_plain_ascii(source_bytes) {
        return Ok(PhpValue::Int(source_bytes.len() as i64));
    }
    let source_items = match convert_utf8_to_utf16(source_bytes) {
        Ok(source_items) => source_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "Error converting input string to UTF-16",
            );
            return Ok(PhpValue::Null);
        }
    };
    match OwnedBreakIterator::open_iterator() {
        Ok(break_iterator) => Ok(PhpValue::Int(i64::from(
            break_iterator.count_graphemes(&source_items),
        ))),
        Err(_) => Ok(PhpValue::Bool(false)),
    }
}

/// The arguments of `grapheme_strpos()` and its kin.
struct PositionArguments {
    haystack_text: PhpString,
    needle_text: PhpString,
    grapheme_offset: i32,
    locale_text: PhpString,
}

fn read_position_arguments(
    native_context: &mut dyn NativeContext,
) -> Result<PositionArguments, NativeError> {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let offset_value = read_optional_int(native_context, 2, 0);
    let locale_text = read_locale_argument(native_context, 3)?;
    if is_outside_string(offset_value, haystack_text.get_byte_slice().len()) {
        return Err(create_offset_error(native_context));
    }
    Ok(PositionArguments {
        haystack_text,
        needle_text,
        grapheme_offset: offset_value as i32,
        locale_text,
    })
}

fn make_position_value(grapheme_position: i32) -> PhpValue {
    if grapheme_position >= 0 {
        PhpValue::Int(i64::from(grapheme_position))
    } else {
        PhpValue::Bool(false)
    }
}

/// `grapheme_strpos(string $haystack, string $needle, int $offset = 0, string $locale = ""): int|false`
pub(crate) fn run_grapheme_strpos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_position(native_context, false)
}

/// `grapheme_stripos(string $haystack, string $needle, int $offset = 0, string $locale = ""): int|false`
pub(crate) fn run_grapheme_stripos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_position(native_context, true)
}

fn find_position(native_context: &mut dyn NativeContext, ignores_case: bool) -> NativeResult {
    let position_arguments = read_position_arguments(native_context)?;
    let haystack_bytes = position_arguments.haystack_text.get_byte_slice();
    let needle_bytes = position_arguments.needle_text.get_byte_slice();
    let grapheme_offset = position_arguments.grapheme_offset;
    let start_index = if grapheme_offset >= 0 {
        grapheme_offset as usize
    } else {
        (haystack_bytes.len() as i64 + i64::from(grapheme_offset)) as usize
    };
    let is_ascii_haystack = is_plain_ascii(haystack_bytes);
    if ignores_case && is_ascii_haystack {
        let lower_haystack = haystack_bytes.to_ascii_lowercase();
        let lower_needle = needle_bytes.to_ascii_lowercase();
        if let Some(found_index) = find_bytes(&lower_haystack, &lower_needle, start_index) {
            return Ok(PhpValue::Int(found_index as i64));
        }
        if is_plain_ascii(needle_bytes) {
            return Ok(PhpValue::Bool(false));
        }
    } else if !ignores_case && grapheme_offset >= 0 && is_ascii_haystack {
        if let Some(found_index) = find_bytes(haystack_bytes, needle_bytes, start_index) {
            return Ok(PhpValue::Int(found_index as i64));
        }
        if is_plain_ascii(needle_bytes) {
            return Ok(PhpValue::Bool(false));
        }
    }
    let (grapheme_position, _) = search_graphemes(
        native_context,
        &SearchRequest {
            haystack_bytes,
            needle_bytes,
            grapheme_offset,
            ignores_case,
            is_last: false,
            locale_bytes: position_arguments.locale_text.get_byte_slice(),
        },
    )?;
    Ok(make_position_value(grapheme_position))
}

/// `grapheme_strrpos_ascii()`.
fn find_last_ascii(haystack_bytes: &[u8], needle_bytes: &[u8], grapheme_offset: i32) -> i64 {
    let haystack_length = haystack_bytes.len() as i64;
    let needle_length = needle_bytes.len() as i64;
    let offset_value = i64::from(grapheme_offset);
    let (start_index, mut end_index) = if offset_value >= 0 {
        (offset_value, haystack_length - needle_length)
    } else if needle_length > -offset_value {
        (0, haystack_length - needle_length)
    } else {
        (0, haystack_length + offset_value)
    };
    let result_bias = if offset_value > 0 { offset_value } else { 0 };
    while end_index >= start_index {
        let match_end = (end_index + needle_length) as usize;
        if haystack_bytes.get(end_index as usize..match_end) == Some(needle_bytes) {
            return end_index - start_index + result_bias;
        }
        end_index -= 1;
    }
    -1
}

/// `grapheme_strrpos(string $haystack, string $needle, int $offset = 0, string $locale = ""): int|false`
pub(crate) fn run_grapheme_strrpos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_last_position(native_context, false)
}

/// `grapheme_strripos(string $haystack, string $needle, int $offset = 0, string $locale = ""): int|false`
pub(crate) fn run_grapheme_strripos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_last_position(native_context, true)
}

fn find_last_position(native_context: &mut dyn NativeContext, ignores_case: bool) -> NativeResult {
    let position_arguments = read_position_arguments(native_context)?;
    let haystack_bytes = position_arguments.haystack_text.get_byte_slice();
    let needle_bytes = position_arguments.needle_text.get_byte_slice();
    let grapheme_offset = position_arguments.grapheme_offset;
    if is_plain_ascii(haystack_bytes) {
        let found_index = if ignores_case {
            find_last_ascii(
                &haystack_bytes.to_ascii_lowercase(),
                &needle_bytes.to_ascii_lowercase(),
                grapheme_offset,
            )
        } else {
            find_last_ascii(haystack_bytes, needle_bytes, grapheme_offset)
        };
        if found_index >= 0 {
            return Ok(PhpValue::Int(found_index));
        }
        if is_plain_ascii(needle_bytes) {
            return Ok(PhpValue::Bool(false));
        }
    }
    let (grapheme_position, _) = search_graphemes(
        native_context,
        &SearchRequest {
            haystack_bytes,
            needle_bytes,
            grapheme_offset,
            ignores_case,
            is_last: true,
            locale_bytes: position_arguments.locale_text.get_byte_slice(),
        },
    )?;
    Ok(make_position_value(grapheme_position))
}

/// `grapheme_substr_ascii()`.
fn cut_ascii_text(text_bytes: &[u8], mut start_index: i32, mut cut_length: i32) -> &[u8] {
    let text_length = text_bytes.len() as i32;
    if start_index < 0 {
        start_index = (text_length + start_index).max(0);
    } else if start_index > text_length {
        start_index = text_length;
    }
    if cut_length < 0 {
        cut_length = ((text_length - start_index) + cut_length).max(0);
    } else if cut_length > text_length - start_index {
        cut_length = text_length - start_index;
    }
    &text_bytes[start_index as usize..(start_index + cut_length) as usize]
}

/// `grapheme_substr(string $string, int $offset, ?int $length = null, string $locale = ""): string|false`
pub(crate) fn run_grapheme_substr(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let start_value = native_context.read_int_argument(1);
    let length_value = if native_context.is_argument_passed(2)
        && !matches!(native_context.read_argument(2), PhpValue::Null)
    {
        Some(native_context.read_int_argument(2))
    } else {
        None
    };
    read_locale_argument(native_context, 3)?;
    let source_bytes = source_text.get_byte_slice();
    if i32::try_from(start_value).is_err() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "offset",
            "is too large",
        ));
    }
    let mut start_index = start_value as i32;
    let mut cut_length = length_value.unwrap_or(source_bytes.len() as i64);
    if i32::try_from(cut_length).is_err() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "length",
            "is too large",
        ));
    }
    if is_plain_ascii(source_bytes) {
        if source_bytes.len() > i32::MAX as usize {
            set_global_error(
                native_context,
                U_ILLEGAL_ARGUMENT_ERROR,
                "invalid parameters",
            );
            return Ok(PhpValue::Bool(false));
        }
        return Ok(make_string_value(cut_ascii_text(
            source_bytes,
            start_index,
            cut_length as i32,
        )));
    }
    let source_items = match convert_utf8_to_utf16(source_bytes) {
        Ok(source_items) => source_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "Error converting input string to UTF-16",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let Ok(break_iterator) = OwnedBreakIterator::open_iterator() else {
        return Ok(PhpValue::Bool(false));
    };
    break_iterator.set_text(&source_items);
    let is_backward = start_index < 0;
    if is_backward {
        break_iterator.move_last();
    }
    let mut sub_start = 0;
    while start_index != 0 {
        sub_start = if is_backward {
            break_iterator.move_previous()
        } else {
            break_iterator.move_next()
        };
        if sub_start == UBRK_DONE {
            break;
        }
        start_index += if is_backward { 1 } else { -1 };
    }
    if start_index != 0 {
        if start_index > 0 {
            return Ok(make_string_value(b""));
        }
        sub_start = 0;
        break_iterator.move_first();
    }
    let sub_start = sub_start.max(0) as usize;
    let convert_part =
        |native_context: &mut dyn NativeContext, part_items: &[u16]| match convert_utf16_to_utf8(
            part_items,
        ) {
            Ok(part_bytes) => Ok(make_string_value(&part_bytes)),
            Err(error_code) => {
                set_global_error(
                    native_context,
                    error_code,
                    "Error converting output string to UTF-8",
                );
                Ok(PhpValue::Bool(false))
            }
        };
    if cut_length >= i64::from(source_bytes.len() as i32) {
        return convert_part(
            native_context,
            &source_items[sub_start.min(source_items.len())..],
        );
    }
    if cut_length == 0 {
        return Ok(make_string_value(b""));
    }
    let is_backward = cut_length < 0;
    if is_backward {
        break_iterator.move_last();
    }
    let mut sub_end = 0;
    while cut_length != 0 {
        sub_end = if is_backward {
            break_iterator.move_previous()
        } else {
            break_iterator.move_next()
        };
        if sub_end == UBRK_DONE {
            break;
        }
        cut_length += if is_backward { 1 } else { -1 };
    }
    if sub_end == UBRK_DONE {
        if cut_length < 0 {
            return Ok(make_string_value(b""));
        }
        sub_end = source_items.len() as i32;
    }
    let sub_end = sub_end.max(0) as usize;
    if sub_start > sub_end {
        return Ok(make_string_value(b""));
    }
    convert_part(
        native_context,
        &source_items[sub_start..sub_end.min(source_items.len())],
    )
}

/// `grapheme_strstr(string $haystack, string $needle, bool $beforeNeedle = false, string $locale = ""): string|false`
pub(crate) fn run_grapheme_strstr(native_context: &mut dyn NativeContext) -> NativeResult {
    find_part(native_context, false)
}

/// `grapheme_stristr(string $haystack, string $needle, bool $beforeNeedle = false, string $locale = ""): string|false`
pub(crate) fn run_grapheme_stristr(native_context: &mut dyn NativeContext) -> NativeResult {
    find_part(native_context, true)
}

fn find_part(native_context: &mut dyn NativeContext, ignores_case: bool) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let wants_before = native_context.is_argument_passed(2) && native_context.read_bool_argument(2);
    let locale_text = read_locale_argument(native_context, 3)?;
    let haystack_bytes = haystack_text.get_byte_slice();
    let needle_bytes = needle_text.get_byte_slice();
    let split_index =
        if !ignores_case && is_plain_ascii(haystack_bytes) && is_plain_ascii(needle_bytes) {
            match find_bytes(haystack_bytes, needle_bytes, 0) {
                Some(found_index) => found_index,
                None => return Ok(PhpValue::Bool(false)),
            }
        } else {
            let (grapheme_position, char_position) = search_graphemes(
                native_context,
                &SearchRequest {
                    haystack_bytes,
                    needle_bytes,
                    grapheme_offset: 0,
                    ignores_case,
                    is_last: false,
                    locale_bytes: locale_text.get_byte_slice(),
                },
            )?;
            if grapheme_position < 0 {
                return Ok(PhpValue::Bool(false));
            }
            let mut byte_index = 0;
            for _ in 0..char_position.max(0) {
                if byte_index >= haystack_bytes.len() {
                    break;
                }
                byte_index = skip_utf8_char(haystack_bytes, byte_index);
            }
            byte_index.min(haystack_bytes.len())
        };
    if wants_before {
        Ok(make_string_value(&haystack_bytes[..split_index]))
    } else {
        Ok(make_string_value(&haystack_bytes[split_index..]))
    }
}

/// `grapheme_extract(string $haystack, int $size, int $type = GRAPHEME_EXTR_COUNT, int $offset = 0, &$next = null): string|false`
pub(crate) fn run_grapheme_extract(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let extract_size = native_context.read_int_argument(1);
    let extract_type = read_optional_int(native_context, 2, EXTRACT_TYPE_COUNT);
    let mut start_value = read_optional_int(native_context, 3, 0);
    let wants_next = native_context.is_argument_passed(4);
    let source_bytes = source_text.get_byte_slice();
    if start_value < 0 {
        start_value = start_value.wrapping_add(source_bytes.len() as i64);
    }
    if wants_next {
        native_context.write_reference_argument(4, PhpValue::Int(start_value));
    }
    if !(EXTRACT_TYPE_COUNT..=EXTRACT_TYPE_MAXCHARS).contains(&extract_type) {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "type",
            "must be one of GRAPHEME_EXTR_COUNT, GRAPHEME_EXTR_MAXBYTES, or GRAPHEME_EXTR_MAXCHARS",
        ));
    }
    if start_value > i64::from(i32::MAX)
        || start_value < 0
        || start_value as usize >= source_bytes.len()
    {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "start not contained in string",
        );
        return Ok(PhpValue::Bool(false));
    }
    if extract_size < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "size",
            "must be greater than or equal to 0",
        ));
    }
    if extract_size > i64::from(i32::MAX) {
        return Err(native_context.create_argument_error("ValueError", 2, "size", "is too large"));
    }
    if extract_size == 0 {
        return Ok(make_string_value(b""));
    }
    let mut start_index = start_value as usize;
    while source_bytes[start_index] & 0x80 != 0 && !is_utf8_lead(source_bytes[start_index]) {
        start_index += 1;
        if start_index >= source_bytes.len() {
            set_global_error(
                native_context,
                U_ILLEGAL_ARGUMENT_ERROR,
                "grapheme_extract: invalid input string",
            );
            return Ok(PhpValue::Bool(false));
        }
    }
    let part_bytes = &source_bytes[start_index..];
    let checked_length = (extract_size as usize + 1).min(part_bytes.len());
    if is_plain_ascii(&part_bytes[..checked_length]) {
        let result_length = (extract_size as usize).min(part_bytes.len());
        if wants_next {
            native_context
                .write_reference_argument(4, PhpValue::Int((start_index + result_length) as i64));
        }
        return Ok(make_string_value(&part_bytes[..result_length]));
    }
    let unicode_text = match OwnedUnicodeText::open_text(part_bytes) {
        Ok(unicode_text) => unicode_text,
        Err(error_code) => {
            set_global_error_code(native_context, error_code);
            set_global_custom_message(native_context, "Error opening UTF-8 text");
            return Ok(PhpValue::Bool(false));
        }
    };
    let Ok(break_iterator) = OwnedBreakIterator::open_iterator() else {
        return Ok(PhpValue::Bool(false));
    };
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the iterator and the text are open; the text outlives the
    // iteration.
    unsafe { nphp_icu_sys::ubrk_setUText(break_iterator.0, unicode_text.0, &mut error_code) };
    let extract_size = extract_size as i32;
    let result_length = match extract_type {
        EXTRACT_TYPE_COUNT => {
            let mut remaining_count = extract_size;
            let mut result_position = 0;
            while remaining_count != 0 {
                let next_position = break_iterator.move_next();
                if next_position == UBRK_DONE {
                    break;
                }
                result_position = next_position;
                remaining_count -= 1;
            }
            result_position
        }
        EXTRACT_TYPE_MAXCHARS => {
            let mut char_limit = extract_size;
            let mut result_position: i32 = 0;
            let mut char_count = 0;
            loop {
                let next_position = break_iterator.move_next();
                if next_position == UBRK_DONE {
                    break;
                }
                let mut break_position = result_position;
                while break_position < next_position {
                    char_count += 1;
                    let previous_position = break_position;
                    break_position = skip_utf8_char(part_bytes, break_position as usize) as i32;
                    if previous_position == break_position {
                        char_limit = 0;
                        break;
                    }
                }
                if char_count > char_limit {
                    break;
                }
                result_position = break_position;
            }
            result_position
        }
        _ => {
            let mut result_position = 0;
            loop {
                let next_position = break_iterator.move_next();
                if next_position == UBRK_DONE || next_position > extract_size {
                    break;
                }
                result_position = next_position;
            }
            result_position
        }
    };
    drop(break_iterator);
    drop(unicode_text);
    let result_length = (result_length.max(0) as usize).min(part_bytes.len());
    if wants_next {
        native_context
            .write_reference_argument(4, PhpValue::Int((start_index + result_length) as i64));
    }
    Ok(make_string_value(&part_bytes[..result_length]))
}

/// `grapheme_str_split(string $string, int $length = 1): array|false`
pub(crate) fn run_grapheme_str_split(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let split_length = read_optional_int(native_context, 1, 1);
    if split_length <= 0 || split_length > MAX_SPLIT_LENGTH {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            &format!("must be greater than 0 and less than or equal to {MAX_SPLIT_LENGTH}"),
        ));
    }
    let source_bytes = source_text.get_byte_slice();
    let mut part_array = PhpArray::create_empty();
    if source_bytes.is_empty() {
        return Ok(PhpValue::Array(part_array));
    }
    let unicode_text = match OwnedUnicodeText::open_text(source_bytes) {
        Ok(unicode_text) => unicode_text,
        Err(error_code) => {
            set_global_error_code(native_context, error_code);
            set_global_custom_message(native_context, "Error opening UTF-8 text");
            return Ok(PhpValue::Bool(false));
        }
    };
    let Ok(break_iterator) = OwnedBreakIterator::open_iterator() else {
        return Ok(PhpValue::Bool(false));
    };
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the iterator and the text are open; the text outlives the
    // iteration.
    unsafe { nphp_icu_sys::ubrk_setUText(break_iterator.0, unicode_text.0, &mut error_code) };
    let mut break_position: i32 = 0;
    let mut current_position: i32 = 0;
    let mut part_count: i64 = 0;
    let mut end_length: i32 = 0;
    let mut part_start: usize = 0;
    let mut end_start: usize = 0;
    while break_position != UBRK_DONE {
        end_length = break_position - current_position;
        break_position = break_iterator.move_next();
        if part_count == split_length - 1 {
            if break_position != UBRK_DONE {
                let part_end = part_start + (break_position - current_position) as usize;
                let part_bytes = &source_bytes
                    [part_start.min(source_bytes.len())..part_end.min(source_bytes.len())];
                if part_array
                    .push_value(make_string_value(part_bytes))
                    .is_err()
                {
                    break;
                }
                end_start = part_end;
                part_count = 0;
                part_start = part_end;
                current_position = break_position;
            }
        } else {
            part_count += 1;
        }
    }
    if part_count != 0 && end_length != 0 {
        let end_stop = (end_start + end_length.max(0) as usize).min(source_bytes.len());
        let _ = part_array.push_value(make_string_value(
            &source_bytes[end_start.min(end_stop)..end_stop],
        ));
    }
    Ok(PhpValue::Array(part_array))
}

/// `grapheme_levenshtein(string $string1, string $string2, int $insertion_cost = 1, int $replacement_cost = 1, int $deletion_cost = 1, string $locale = ""): int|false`
pub(crate) fn run_grapheme_levenshtein(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut first_text = native_context.read_string_argument(0);
    let mut second_text = native_context.read_string_argument(1);
    let insertion_cost = read_optional_int(native_context, 2, 1);
    let replacement_cost = read_optional_int(native_context, 3, 1);
    let deletion_cost = read_optional_int(native_context, 4, 1);
    let locale_text = read_locale_argument(native_context, 5)?;
    for (cost_number, cost_name, cost_value) in [
        (3, "insertion_cost", insertion_cost),
        (4, "replacement_cost", replacement_cost),
        (5, "deletion_cost", deletion_cost),
    ] {
        if cost_value <= 0 || cost_value > MAX_SPLIT_LENGTH {
            return Err(native_context.create_argument_error(
                "ValueError",
                cost_number,
                cost_name,
                &format!("must be greater than 0 and less than or equal to {MAX_SPLIT_LENGTH}"),
            ));
        }
    }
    if first_text.get_byte_slice().len() < second_text.get_byte_slice().len()
        && insertion_cost == replacement_cost
        && replacement_cost == deletion_cost
    {
        std::mem::swap(&mut first_text, &mut second_text);
    }
    let first_items = match convert_utf8_to_utf16(first_text.get_byte_slice()) {
        Ok(first_items) => first_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "Error converting input string to UTF-16",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let second_items = match convert_utf8_to_utf16(second_text.get_byte_slice()) {
        Ok(second_items) => second_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "Error converting input string to UTF-16",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let (Ok(first_iterator), Ok(second_iterator)) = (
        OwnedBreakIterator::open_iterator(),
        OwnedBreakIterator::open_iterator(),
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    let first_length = i64::from(first_iterator.count_graphemes(&first_items));
    let second_length = i64::from(second_iterator.count_graphemes(&second_items));
    if first_length == 0 {
        return Ok(PhpValue::Int(second_length * insertion_cost));
    }
    if second_length == 0 {
        return Ok(PhpValue::Int(first_length * deletion_cost));
    }
    first_iterator.set_text(&first_items);
    second_iterator.set_text(&second_items);
    let locale_name = make_c_text(locale_text.get_byte_slice());
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the locale is a valid C string; closed below.
    let collator_pointer =
        unsafe { nphp_icu_sys::ucol_open(locale_name.as_ptr(), &mut error_code) };
    if is_icu_failure(error_code) || collator_pointer.is_null() {
        if !collator_pointer.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::ucol_close(collator_pointer) };
        }
        set_global_error(native_context, error_code, "Error on ucol_open");
        return Ok(PhpValue::Bool(false));
    }
    let row_length = second_length as usize + 1;
    let mut previous_row: Vec<i64> = (0..row_length as i64)
        .map(|row_index| row_index * insertion_cost)
        .collect();
    let mut current_row = vec![0i64; row_length];
    loop {
        let first_start = first_iterator.get_current();
        let first_end = first_iterator.move_next();
        if first_end == UBRK_DONE {
            break;
        }
        current_row[0] = previous_row[0] + deletion_cost;
        let mut column_index = 0;
        loop {
            let second_start = second_iterator.get_current();
            let second_end = second_iterator.move_next();
            if second_end == UBRK_DONE || column_index + 1 >= row_length {
                break;
            }
            // SAFETY: both ranges are grapheme boundaries inside the texts.
            let collation_result = unsafe {
                nphp_icu_sys::ucol_strcoll(
                    collator_pointer,
                    first_items.as_ptr().add(first_start as usize),
                    first_end - first_start,
                    second_items.as_ptr().add(second_start as usize),
                    second_end - second_start,
                )
            };
            let mut best_cost = if collation_result == 0 {
                previous_row[column_index]
            } else {
                previous_row[column_index] + replacement_cost
            };
            best_cost = best_cost.min(previous_row[column_index + 1] + deletion_cost);
            best_cost = best_cost.min(current_row[column_index] + insertion_cost);
            current_row[column_index + 1] = best_cost;
            column_index += 1;
        }
        second_iterator.move_first();
        std::mem::swap(&mut previous_row, &mut current_row);
    }
    // SAFETY: opened above, closed once.
    unsafe { nphp_icu_sys::ucol_close(collator_pointer) };
    Ok(PhpValue::Int(previous_row[row_length - 1]))
}
