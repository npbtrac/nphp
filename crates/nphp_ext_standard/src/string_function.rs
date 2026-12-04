//! String functions: searching, slicing, padding, case, splitting and
//! joining, replacing.

use nphp_ext_api::nphp_runtime::allocation_counter;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

/// The characters `trim()` strips by default.
const DEFAULT_TRIM_CHARACTERS: &[u8] = b" \n\r\t\x0b\0";

pub fn run_strtoupper(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(
        &source_text.get_byte_slice().to_ascii_uppercase(),
    ))
}

pub fn run_strtolower(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    Ok(make_string_value(
        &source_text.get_byte_slice().to_ascii_lowercase(),
    ))
}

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
    let result_length =
        check_result_length(source_text.get_length().checked_mul(repeat_count as usize))?;
    // php-src's fallible allocation: past `memory_limit` nothing is made.
    if !allocation_counter::reserve_memory_room(result_length) {
        return Ok(PhpValue::Null);
    }
    // Built in place: a copy would hold the result twice.
    Ok(PhpValue::String(PhpString::from(
        source_text.get_byte_slice().repeat(repeat_count as usize),
    )))
}

/// PHP's error for a result too long to allocate.
pub fn check_result_length(result_length: Option<usize>) -> Result<usize, NativeError> {
    match result_length {
        Some(result_length) if result_length < (1 << 31) * 8 => Ok(result_length),
        _ => Err(NativeError::create_throw(
            "Error",
            "Possible integer overflow in memory allocation",
        )),
    }
}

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

pub fn run_str_starts_with(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    Ok(PhpValue::Bool(
        haystack_text
            .get_byte_slice()
            .starts_with(needle_text.get_byte_slice()),
    ))
}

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
    if needle_slice.len() == 1 {
        return haystack_slice
            .get(start_offset..)?
            .iter()
            .position(|haystack_byte| *haystack_byte == needle_slice[0])
            .map(|found_offset| found_offset + start_offset);
    }
    haystack_slice
        .get(start_offset..)?
        .windows(needle_slice.len())
        .position(|window_slice| window_slice == needle_slice)
        .map(|found_offset| found_offset + start_offset)
}

/// The last position of `needle_slice` that starts at or before
/// `last_start` and ends at or before `search_end`.
fn find_last_byte_slice(
    haystack_slice: &[u8],
    needle_slice: &[u8],
    search_start: usize,
    search_end: usize,
) -> Option<usize> {
    let search_slice = haystack_slice.get(search_start..search_end)?;
    if needle_slice.is_empty() {
        return Some(search_end);
    }
    if needle_slice.len() > search_slice.len() {
        return None;
    }
    (0..=search_slice.len() - needle_slice.len())
        .rev()
        .find(|window_start| {
            &search_slice[*window_start..*window_start + needle_slice.len()] == needle_slice
        })
        .map(|window_start| window_start + search_start)
}

/// `substr(string $string, int $offset, ?int $length = null): string`
pub fn run_substr(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let start_offset = native_context.read_int_argument(1);
    let slice_length = native_context.read_optional_int_argument(2);
    let source_bytes = source_text.get_byte_slice();
    let (slice_start, slice_end) =
        find_substring_range(source_bytes.len(), start_offset, slice_length);
    Ok(make_string_value(&source_bytes[slice_start..slice_end]))
}

/// The byte range `substr()` takes: a negative offset counts from the
/// end, a negative length leaves that many bytes off the end.
pub fn find_substring_range(
    source_length: usize,
    start_offset: i64,
    slice_length: Option<i64>,
) -> (usize, usize) {
    let source_length = source_length as i64;
    let slice_start = if start_offset < 0 {
        (source_length + start_offset).max(0)
    } else {
        start_offset.min(source_length)
    };
    let slice_end = match slice_length {
        None => source_length,
        Some(slice_length) if slice_length < 0 => (source_length + slice_length).max(slice_start),
        Some(slice_length) => slice_start.saturating_add(slice_length).min(source_length),
    };
    (slice_start as usize, slice_end.max(slice_start) as usize)
}

/// The set of bytes a character list names, with `a..z` ranges, as
/// `trim()` and `addcslashes()` read it. Bad ranges warn.
pub fn read_character_mask(
    native_context: &mut dyn NativeContext,
    character_list: &[u8],
) -> [bool; 256] {
    let mut character_mask = [false; 256];
    let list_length = character_list.len();
    let mut list_index = 0;
    while list_index < list_length {
        let current_byte = character_list[list_index];
        if list_index + 3 < list_length
            && character_list[list_index + 1] == b'.'
            && character_list[list_index + 2] == b'.'
            && character_list[list_index + 3] >= current_byte
        {
            for range_byte in current_byte..=character_list[list_index + 3] {
                character_mask[range_byte as usize] = true;
            }
            list_index += 4;
            continue;
        }
        if list_index + 1 < list_length
            && current_byte == b'.'
            && character_list[list_index + 1] == b'.'
        {
            let warning_text = if list_index == 0 {
                "Invalid '..'-range, no character to the left of '..'"
            } else if list_index + 2 >= list_length {
                "Invalid '..'-range, no character to the right of '..'"
            } else if character_list[list_index - 1] > character_list[list_index + 2] {
                "Invalid '..'-range, '..'-range needs to be incrementing"
            } else {
                "Invalid '..'-range"
            };
            native_context.report_warning(warning_text);
            list_index += 1;
            continue;
        }
        character_mask[current_byte as usize] = true;
        list_index += 1;
    }
    character_mask
}

/// `trim()`, `ltrim()` and `rtrim()`.
fn trim_text(
    native_context: &mut dyn NativeContext,
    trim_left: bool,
    trim_right: bool,
) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let character_list = if native_context.is_argument_passed(1) {
        native_context
            .read_string_argument(1)
            .get_byte_slice()
            .to_vec()
    } else {
        DEFAULT_TRIM_CHARACTERS.to_vec()
    };
    let character_mask = read_character_mask(native_context, &character_list);
    let source_bytes = source_text.get_byte_slice();
    let mut slice_start = 0;
    let mut slice_end = source_bytes.len();
    if trim_left {
        while slice_start < slice_end && character_mask[source_bytes[slice_start] as usize] {
            slice_start += 1;
        }
    }
    if trim_right {
        while slice_end > slice_start && character_mask[source_bytes[slice_end - 1] as usize] {
            slice_end -= 1;
        }
    }
    if slice_start == 0 && slice_end == source_bytes.len() {
        return Ok(PhpValue::String(source_text));
    }
    Ok(make_string_value(&source_bytes[slice_start..slice_end]))
}

pub fn run_trim(native_context: &mut dyn NativeContext) -> NativeResult {
    trim_text(native_context, true, true)
}

pub fn run_ltrim(native_context: &mut dyn NativeContext) -> NativeResult {
    trim_text(native_context, true, false)
}

pub fn run_rtrim(native_context: &mut dyn NativeContext) -> NativeResult {
    trim_text(native_context, false, true)
}

/// A value as a string, the way `implode()` and `str_replace()` convert
/// array elements.
pub fn convert_element_to_string(
    native_context: &mut dyn NativeContext,
    element_value: &PhpValue,
) -> Result<PhpString, NativeError> {
    match element_value.resolve_reference() {
        PhpValue::String(string_value) => Ok(string_value),
        other_value => native_context.convert_to_string(&other_value),
    }
}

/// `implode(array|string $separator, ?array $array = null): string`
pub fn run_implode(native_context: &mut dyn NativeContext) -> NativeResult {
    let first_value = native_context.read_argument(0);
    let second_value = native_context.read_argument(1);
    let (separator_text, piece_array) = match (first_value, second_value) {
        (PhpValue::Array(piece_array), PhpValue::Null) => (PhpString::create_empty(), piece_array),
        (PhpValue::String(separator_text), PhpValue::Array(piece_array)) => {
            (separator_text, piece_array)
        }
        (PhpValue::Array(piece_array), PhpValue::String(separator_text)) => {
            // The old argument order is gone since PHP 8.
            let _ = (piece_array, separator_text);
            return Err(NativeError::create_type_error(
                "implode(): Argument #1 ($array) must be of type array, string given",
            ));
        }
        (PhpValue::String(_), PhpValue::Null) => {
            return Err(NativeError::create_type_error(
                "implode(): Argument #2 ($array) must be of type ?array, null given",
            ));
        }
        (_, other_value) => {
            return Err(NativeError::create_type_error(format!(
                "implode(): Argument #2 ($array) must be of type ?array, {} given",
                other_value.get_type_name()
            )));
        }
    };
    join_array_elements(native_context, &separator_text, &piece_array)
}

pub fn join_array_elements(
    native_context: &mut dyn NativeContext,
    separator_text: &PhpString,
    piece_array: &PhpArray,
) -> NativeResult {
    let mut joined_bytes = Vec::new();
    for (element_index, (_, element_value)) in piece_array.iterate_entry_items().enumerate() {
        if element_index > 0 {
            joined_bytes.extend_from_slice(separator_text.get_byte_slice());
        }
        let element_text = convert_element_to_string(native_context, element_value)?;
        joined_bytes.extend_from_slice(element_text.get_byte_slice());
    }
    Ok(make_string_value(&joined_bytes))
}

/// `explode(string $separator, string $string, int $limit = PHP_INT_MAX): array`
pub fn run_explode(native_context: &mut dyn NativeContext) -> NativeResult {
    let separator_text = native_context.read_string_argument(0);
    let source_text = native_context.read_string_argument(1);
    // A limit of 0 means 1.
    let piece_limit = match native_context.read_int_argument(2) {
        0 => 1,
        other_limit => other_limit,
    };
    if separator_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "separator",
            "must not be empty",
        ));
    }
    let separator_bytes = separator_text.get_byte_slice();
    let source_bytes = source_text.get_byte_slice();
    let mut piece_items: Vec<&[u8]> = Vec::new();
    let mut piece_start = 0;
    while let Some(found_offset) = find_byte_slice(source_bytes, separator_bytes, piece_start) {
        if piece_limit > 0 && piece_items.len() as i64 >= piece_limit - 1 {
            break;
        }
        piece_items.push(&source_bytes[piece_start..found_offset]);
        piece_start = found_offset + separator_bytes.len();
    }
    piece_items.push(&source_bytes[piece_start..]);
    if piece_limit < 0 {
        let keep_count = piece_items.len() as i64 + piece_limit;
        if keep_count <= 0 {
            return Ok(PhpValue::Array(PhpArray::create_empty()));
        }
        piece_items.truncate(keep_count as usize);
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        piece_items.into_iter().map(make_string_value).collect(),
    )))
}

/// The start of a search with an offset (`strpos()`): a negative offset
/// counts from the end; out of range is a `ValueError`.
fn read_search_offset(
    native_context: &mut dyn NativeContext,
    haystack_length: usize,
    start_offset: i64,
    argument_number: usize,
) -> Result<usize, NativeError> {
    let haystack_length = haystack_length as i64;
    let resolved_offset = if start_offset < 0 {
        haystack_length + start_offset
    } else {
        start_offset
    };
    if resolved_offset < 0 || resolved_offset > haystack_length {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_number,
            "offset",
            "must be contained in argument #1 ($haystack)",
        ));
    }
    Ok(resolved_offset as usize)
}

fn find_position(native_context: &mut dyn NativeContext, ignore_case: bool) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let start_offset = native_context.read_int_argument(2);
    let search_start =
        read_search_offset(native_context, haystack_text.get_length(), start_offset, 3)?;
    let found_offset = if ignore_case {
        find_byte_slice(
            &haystack_text.get_byte_slice().to_ascii_lowercase(),
            &needle_text.get_byte_slice().to_ascii_lowercase(),
            search_start,
        )
    } else {
        find_byte_slice(
            haystack_text.get_byte_slice(),
            needle_text.get_byte_slice(),
            search_start,
        )
    };
    Ok(found_offset.map_or(PhpValue::Bool(false), |found_offset| {
        PhpValue::Int(found_offset as i64)
    }))
}

pub fn run_strpos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_position(native_context, false)
}

pub fn run_stripos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_position(native_context, true)
}

fn find_last_position(native_context: &mut dyn NativeContext, ignore_case: bool) -> NativeResult {
    let mut haystack_bytes = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let mut needle_bytes = native_context
        .read_string_argument(1)
        .get_byte_slice()
        .to_vec();
    if ignore_case {
        haystack_bytes.make_ascii_lowercase();
        needle_bytes.make_ascii_lowercase();
    }
    let start_offset = native_context.read_int_argument(2);
    let haystack_length = haystack_bytes.len() as i64;
    let (search_start, search_end) = if start_offset >= 0 {
        if start_offset > haystack_length {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "offset",
                "must be contained in argument #1 ($haystack)",
            ));
        }
        (start_offset as usize, haystack_bytes.len())
    } else {
        if -start_offset > haystack_length {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "offset",
                "must be contained in argument #1 ($haystack)",
            ));
        }
        // The match may start at the offset from the end at the latest.
        let latest_start = haystack_length + start_offset;
        let search_end = (latest_start + needle_bytes.len() as i64).min(haystack_length);
        (0, search_end as usize)
    };
    Ok(
        match find_last_byte_slice(&haystack_bytes, &needle_bytes, search_start, search_end) {
            Some(found_offset) => PhpValue::Int(found_offset as i64),
            None => PhpValue::Bool(false),
        },
    )
}

pub fn run_strrpos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_last_position(native_context, false)
}

pub fn run_strripos(native_context: &mut dyn NativeContext) -> NativeResult {
    find_last_position(native_context, true)
}

pub fn run_ord(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    if source_text.is_empty() {
        native_context.report_deprecation("Providing an empty string is deprecated");
    }
    Ok(PhpValue::Int(i64::from(
        source_text.get_byte_slice().first().copied().unwrap_or(0),
    )))
}

pub fn run_chr(native_context: &mut dyn NativeContext) -> NativeResult {
    let code_point = native_context.read_int_argument(0);
    if !(0..=255).contains(&code_point) {
        native_context.report_deprecation(
            "Providing a value not in-between 0 and 255 is deprecated, this is because a byte value must be in the [0, 255] interval. The value used will be constrained using % 256",
        );
    }
    Ok(make_string_value(&[code_point.rem_euclid(256) as u8]))
}

/// `str_pad(string $string, int $length, string $pad_string = " ", int $pad_type = STR_PAD_RIGHT): string`
pub fn run_str_pad(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let target_length = native_context.read_int_argument(1);
    let pad_text = native_context.read_string_argument(2);
    let pad_type = native_context.read_int_argument(3);
    let source_length = source_text.get_length() as i64;
    if target_length <= source_length {
        return Ok(PhpValue::String(source_text));
    }
    if pad_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "pad_string",
            "must not be empty",
        ));
    }
    if !(0..=2).contains(&pad_type) {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "pad_type",
            "must be STR_PAD_LEFT, STR_PAD_RIGHT, or STR_PAD_BOTH",
        ));
    }
    let pad_count = (target_length - source_length) as usize;
    check_result_length(Some(target_length as usize))?;
    let (left_count, right_count) = match pad_type {
        0 => (pad_count, 0),
        1 => (0, pad_count),
        _ => (pad_count / 2, pad_count - pad_count / 2),
    };
    let pad_bytes = pad_text.get_byte_slice();
    let mut padded_bytes = Vec::with_capacity(target_length as usize);
    padded_bytes.extend((0..left_count).map(|pad_index| pad_bytes[pad_index % pad_bytes.len()]));
    padded_bytes.extend_from_slice(source_text.get_byte_slice());
    padded_bytes.extend((0..right_count).map(|pad_index| pad_bytes[pad_index % pad_bytes.len()]));
    Ok(make_string_value(&padded_bytes))
}

pub fn run_ucfirst(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut source_bytes = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    if let Some(first_byte) = source_bytes.first_mut() {
        first_byte.make_ascii_uppercase();
    }
    Ok(make_string_value(&source_bytes))
}

pub fn run_lcfirst(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut source_bytes = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    if let Some(first_byte) = source_bytes.first_mut() {
        first_byte.make_ascii_lowercase();
    }
    Ok(make_string_value(&source_bytes))
}

/// `ucwords(string $string, string $separators = " \t\r\n\f\v"): string`
pub fn run_ucwords(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut source_bytes = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let separator_list = native_context.read_string_argument(1);
    let separator_mask = read_character_mask(native_context, separator_list.get_byte_slice());
    let mut is_word_start = true;
    for source_byte in source_bytes.iter_mut() {
        if is_word_start {
            source_byte.make_ascii_uppercase();
        }
        is_word_start = separator_mask[*source_byte as usize];
    }
    Ok(make_string_value(&source_bytes))
}

pub fn run_strrev(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut source_bytes = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    source_bytes.reverse();
    Ok(make_string_value(&source_bytes))
}

/// `str_split(string $string, int $length = 1): array`
pub fn run_str_split(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let chunk_length = native_context.read_int_argument(1);
    if chunk_length < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must be greater than 0",
        ));
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        source_text
            .get_byte_slice()
            .chunks(chunk_length as usize)
            .map(make_string_value)
            .collect(),
    )))
}

/// `chunk_split(string $string, int $length = 76, string $separator = "\r\n"): string`
pub fn run_chunk_split(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let chunk_length = native_context.read_int_argument(1);
    let separator_text = native_context.read_string_argument(2);
    if chunk_length < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must be greater than 0",
        ));
    }
    let mut result_bytes = Vec::new();
    for chunk_slice in source_text.get_byte_slice().chunks(chunk_length as usize) {
        result_bytes.extend_from_slice(chunk_slice);
        result_bytes.extend_from_slice(separator_text.get_byte_slice());
    }
    Ok(make_string_value(&result_bytes))
}

/// `wordwrap(string $string, int $width = 75, string $break = "\n", bool $cut_long_words = false): string`
/// (php-src's algorithm).
pub fn run_wordwrap(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let line_width = native_context.read_int_argument(1);
    let break_text = native_context.read_string_argument(2);
    let cut_long_words = native_context.read_bool_argument(3);
    let source_bytes = source_text.get_byte_slice();
    let break_bytes = break_text.get_byte_slice();
    if source_bytes.is_empty() {
        return Ok(make_string_value(b""));
    }
    if break_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "break",
            "must not be empty",
        ));
    }
    if line_width == 0 && cut_long_words {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "width",
            "cannot be 0 when argument #4 ($cut_long_words) is true",
        ));
    }
    let source_length = source_bytes.len();
    let break_length = break_bytes.len();
    let line_width = line_width.max(0) as usize;
    // The simple case: a one-byte break, no cutting.
    if break_length == 1 && !cut_long_words {
        let mut result_bytes = source_bytes.to_vec();
        let break_byte = break_bytes[0];
        let mut last_start = 0;
        let mut last_space = 0;
        for current_index in 0..source_length {
            if result_bytes[current_index] == break_byte {
                last_start = current_index + 1;
                last_space = current_index + 1;
            } else if result_bytes[current_index] == b' ' {
                if current_index - last_start >= line_width {
                    result_bytes[current_index] = break_byte;
                    last_start = current_index + 1;
                }
                last_space = current_index;
            } else if current_index - last_start >= line_width && last_start != last_space {
                result_bytes[last_space] = break_byte;
                last_start = last_space + 1;
            }
        }
        return Ok(make_string_value(&result_bytes));
    }
    let mut result_bytes = Vec::with_capacity(source_length);
    let mut last_start = 0usize;
    let mut last_space = 0usize;
    let mut current_index = 0usize;
    while current_index < source_length {
        let current_byte = source_bytes[current_index];
        if current_byte == break_bytes[0]
            && current_index + break_length < source_length
            && &source_bytes[current_index..current_index + break_length] == break_bytes
        {
            result_bytes.extend_from_slice(&source_bytes[last_start..current_index + break_length]);
            current_index += break_length - 1;
            last_start = current_index + 1;
            last_space = last_start;
        } else if current_byte == b' ' {
            if current_index - last_start >= line_width {
                result_bytes.extend_from_slice(&source_bytes[last_start..current_index]);
                result_bytes.extend_from_slice(break_bytes);
                last_start = current_index + 1;
            }
            last_space = current_index;
        } else if current_index - last_start >= line_width
            && cut_long_words
            && last_start >= last_space
        {
            result_bytes.extend_from_slice(&source_bytes[last_start..current_index]);
            result_bytes.extend_from_slice(break_bytes);
            last_start = current_index;
            last_space = current_index;
        } else if current_index - last_start >= line_width && last_start < last_space {
            result_bytes.extend_from_slice(&source_bytes[last_start..last_space]);
            result_bytes.extend_from_slice(break_bytes);
            last_start = last_space + 1;
            last_space = last_start;
        }
        current_index += 1;
    }
    if last_start != current_index {
        result_bytes.extend_from_slice(&source_bytes[last_start..current_index]);
    }
    Ok(make_string_value(&result_bytes))
}

/// `nl2br(string $string, bool $use_xhtml = true): string`
pub fn run_nl2br(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let use_xhtml = native_context.read_bool_argument(1);
    let break_tag: &[u8] = if use_xhtml { b"<br />" } else { b"<br>" };
    let source_bytes = source_text.get_byte_slice();
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    let mut byte_index = 0;
    while byte_index < source_bytes.len() {
        let current_byte = source_bytes[byte_index];
        if current_byte == b'\r' || current_byte == b'\n' {
            result_bytes.extend_from_slice(break_tag);
            result_bytes.push(current_byte);
            let next_byte = source_bytes.get(byte_index + 1).copied();
            if (current_byte == b'\r' && next_byte == Some(b'\n'))
                || (current_byte == b'\n' && next_byte == Some(b'\r'))
            {
                result_bytes.push(next_byte.unwrap_or_default());
                byte_index += 1;
            }
        } else {
            result_bytes.push(current_byte);
        }
        byte_index += 1;
    }
    Ok(make_string_value(&result_bytes))
}

/// `strtr(string $string, string|array $from, ?string $to = null): string`
pub fn run_strtr(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let from_value = native_context.read_argument(1);
    if native_context.get_argument_count() == 2 {
        let PhpValue::Array(replace_array) = from_value else {
            return Err(native_context.create_argument_error(
                "TypeError",
                2,
                "from",
                "must be of type array, string given",
            ));
        };
        let mut pair_items = Vec::new();
        for (array_key, element_value) in replace_array.iterate_entry_items() {
            let key_bytes = match array_key {
                ArrayKey::Int(int_key) => int_key.to_string().into_bytes(),
                ArrayKey::String(string_key) => string_key.get_byte_slice().to_vec(),
            };
            if key_bytes.is_empty() {
                native_context.report_warning("Ignoring replacement of empty string");
                continue;
            }
            let replace_text = convert_element_to_string(native_context, element_value)?;
            pair_items.push((key_bytes, replace_text.get_byte_slice().to_vec()));
        }
        return Ok(make_string_value(&replace_by_pair_items(
            source_text.get_byte_slice(),
            &pair_items,
        )));
    }
    if matches!(native_context.read_argument(2), PhpValue::Null) {
        return Err(native_context.create_argument_error(
            "TypeError",
            2,
            "from",
            "must be of type array, string given",
        ));
    }
    if matches!(from_value, PhpValue::Array(_)) {
        return Err(native_context.create_argument_error(
            "TypeError",
            2,
            "from",
            "must be of type string, array given",
        ));
    }
    let from_text = native_context.convert_to_string(&from_value)?;
    let to_text = native_context.read_string_argument(2);
    let mut byte_map: [u8; 256] = std::array::from_fn(|byte_index| byte_index as u8);
    for (from_byte, to_byte) in from_text
        .get_byte_slice()
        .iter()
        .zip(to_text.get_byte_slice())
    {
        byte_map[*from_byte as usize] = *to_byte;
    }
    Ok(make_string_value(
        &source_text
            .get_byte_slice()
            .iter()
            .map(|source_byte| byte_map[*source_byte as usize])
            .collect::<Vec<u8>>(),
    ))
}

/// `strtr()` with an array: at each position the longest matching key is
/// replaced, and replaced text isn't searched again. Empty keys are
/// ignored.
pub fn replace_by_pair_items(source_bytes: &[u8], pair_items: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut pair_map: std::collections::HashMap<&[u8], &[u8]> = std::collections::HashMap::new();
    let mut length_items: Vec<usize> = Vec::new();
    for (key_bytes, replace_bytes) in pair_items {
        if key_bytes.is_empty() {
            continue;
        }
        pair_map.insert(key_bytes, replace_bytes);
        if !length_items.contains(&key_bytes.len()) {
            length_items.push(key_bytes.len());
        }
    }
    if pair_map.is_empty() {
        return source_bytes.to_vec();
    }
    length_items.sort_unstable_by(|left_length, right_length| right_length.cmp(left_length));
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    let mut byte_index = 0;
    'scan: while byte_index < source_bytes.len() {
        for key_length in &length_items {
            if byte_index + key_length <= source_bytes.len()
                && let Some(replace_bytes) =
                    pair_map.get(&source_bytes[byte_index..byte_index + key_length])
            {
                result_bytes.extend_from_slice(replace_bytes);
                byte_index += key_length;
                continue 'scan;
            }
        }
        result_bytes.push(source_bytes[byte_index]);
        byte_index += 1;
    }
    result_bytes
}

/// `substr_count(string $haystack, string $needle, int $offset = 0, ?int $length = null): int`
pub fn run_substr_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let start_offset = native_context.read_int_argument(2);
    let count_length = native_context.read_optional_int_argument(3);
    if needle_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "needle",
            "must not be empty",
        ));
    }
    let haystack_length = haystack_text.get_length() as i64;
    let search_start = if start_offset < 0 {
        haystack_length + start_offset
    } else {
        start_offset
    };
    if search_start < 0 || search_start > haystack_length {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "offset",
            "must be contained in argument #1 ($haystack)",
        ));
    }
    let search_end = match count_length {
        None => haystack_length,
        Some(count_length) => {
            let search_end = if count_length < 0 {
                haystack_length + count_length
            } else {
                search_start + count_length
            };
            if search_end < search_start || search_end > haystack_length {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    4,
                    "length",
                    "must be contained in argument #1 ($haystack)",
                ));
            }
            search_end
        }
    };
    let search_slice = &haystack_text.get_byte_slice()[search_start as usize..search_end as usize];
    let needle_bytes = needle_text.get_byte_slice();
    let mut match_count = 0;
    let mut scan_offset = 0;
    while let Some(found_offset) = find_byte_slice(search_slice, needle_bytes, scan_offset) {
        match_count += 1;
        scan_offset = found_offset + needle_bytes.len();
    }
    Ok(PhpValue::Int(match_count))
}

/// `substr_replace(array|string $string, array|string $replace, array|int $offset, array|int|null $length = null): string|array`
pub fn run_substr_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    let replace_value = native_context.read_argument(1);
    let offset_value = native_context.read_argument(2);
    let length_value = native_context.read_argument(3);
    let read_item = |item_value: &PhpValue, item_index: usize| -> Option<PhpValue> {
        match item_value {
            PhpValue::Array(item_array) => item_array
                .iterate_entry_items()
                .nth(item_index)
                .map(|(_, element_value)| element_value.resolve_reference()),
            other_value => Some(other_value.clone()),
        }
    };
    let PhpValue::Array(source_array) = &source_value else {
        if matches!(offset_value, PhpValue::Array(_)) {
            return Err(native_context.create_argument_error(
                "TypeError",
                3,
                "offset",
                "cannot be an array when working on a single string",
            ));
        }
        if matches!(length_value, PhpValue::Array(_)) {
            return Err(native_context.create_argument_error(
                "TypeError",
                4,
                "length",
                "cannot be an array when working on a single string",
            ));
        }
        let source_text = native_context.convert_to_string(&source_value)?;
        let replace_text = match &replace_value {
            PhpValue::Array(_) => read_item(&replace_value, 0)
                .map(|element_value| native_context.convert_to_string(&element_value))
                .transpose()?
                .unwrap_or_default(),
            other_value => native_context.convert_to_string(other_value)?,
        };
        let start_offset = native_context.convert_to_int(&offset_value);
        let slice_length = match &length_value {
            PhpValue::Null => None,
            other_value => Some(native_context.convert_to_int(other_value)),
        };
        return Ok(make_string_value(&replace_substring(
            source_text.get_byte_slice(),
            replace_text.get_byte_slice(),
            start_offset,
            slice_length,
        )));
    };
    let mut result_array = PhpArray::create_empty();
    for (element_index, (array_key, element_value)) in
        source_array.iterate_entry_items().enumerate()
    {
        let source_text = convert_element_to_string(native_context, element_value)?;
        let replace_text = match read_item(&replace_value, element_index) {
            Some(item_value) => native_context.convert_to_string(&item_value)?,
            None => PhpString::create_empty(),
        };
        let start_offset = match read_item(&offset_value, element_index) {
            Some(item_value) => native_context.convert_to_int(&item_value),
            None => 0,
        };
        let slice_length = match (&length_value, read_item(&length_value, element_index)) {
            (PhpValue::Null, _) => None,
            (PhpValue::Array(_), None) => None,
            (_, Some(item_value)) => Some(native_context.convert_to_int(&item_value)),
            (_, None) => None,
        };
        result_array.set_value(
            array_key,
            make_string_value(&replace_substring(
                source_text.get_byte_slice(),
                replace_text.get_byte_slice(),
                start_offset,
                slice_length,
            )),
        );
    }
    Ok(PhpValue::Array(result_array))
}

fn replace_substring(
    source_bytes: &[u8],
    replace_bytes: &[u8],
    start_offset: i64,
    slice_length: Option<i64>,
) -> Vec<u8> {
    let source_length = source_bytes.len() as i64;
    let slice_start = if start_offset < 0 {
        (source_length + start_offset).max(0)
    } else {
        start_offset.min(source_length)
    };
    let slice_length = slice_length.unwrap_or(source_length);
    let slice_end = if slice_length < 0 {
        (source_length + slice_length).max(slice_start)
    } else {
        slice_start.saturating_add(slice_length).min(source_length)
    };
    let mut result_bytes = source_bytes[..slice_start as usize].to_vec();
    result_bytes.extend_from_slice(replace_bytes);
    result_bytes.extend_from_slice(&source_bytes[slice_end as usize..]);
    result_bytes
}

/// `substr_compare(string $haystack, string $needle, int $offset, ?int $length = null, bool $case_insensitive = false): int`
pub fn run_substr_compare(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let start_offset = native_context.read_int_argument(2);
    let compare_length = native_context.read_optional_int_argument(3);
    let ignore_case = native_context.read_bool_argument(4);
    if let Some(compare_length) = compare_length
        && compare_length < 0
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "length",
            "must be greater than or equal to 0",
        ));
    }
    let haystack_length = haystack_text.get_length() as i64;
    let mut compare_start = start_offset;
    if compare_start < 0 {
        compare_start = (haystack_length + compare_start).max(0);
    }
    if compare_start > haystack_length {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "offset",
            "must be contained in argument #1 ($haystack)",
        ));
    }
    let haystack_part = &haystack_text.get_byte_slice()[compare_start as usize..];
    let needle_bytes = needle_text.get_byte_slice();
    let compare_length = compare_length.map_or(
        haystack_part.len().max(needle_bytes.len()),
        |compare_length| compare_length as usize,
    );
    Ok(PhpValue::Int(compare_byte_prefix(
        haystack_part,
        needle_bytes,
        compare_length,
        ignore_case,
    )))
}

/// `strncmp()`-style comparison of at most `compare_length` bytes,
/// returning the difference PHP returns (-1, 0, 1 since PHP 8.2).
pub fn compare_byte_prefix(
    left_bytes: &[u8],
    right_bytes: &[u8],
    compare_length: usize,
    ignore_case: bool,
) -> i64 {
    let left_part = &left_bytes[..left_bytes.len().min(compare_length)];
    let right_part = &right_bytes[..right_bytes.len().min(compare_length)];
    let ordering = if ignore_case {
        left_part
            .iter()
            .map(u8::to_ascii_lowercase)
            .cmp(right_part.iter().map(u8::to_ascii_lowercase))
    } else {
        left_part.cmp(right_part)
    };
    ordering as i64
}

/// `strspn()` and `strcspn()`.
fn count_span(native_context: &mut dyn NativeContext, is_complement: bool) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let character_text = native_context.read_string_argument(1);
    let start_offset = native_context.read_int_argument(2);
    let span_length = native_context.read_optional_int_argument(3);
    let (slice_start, slice_end) =
        find_substring_range(source_text.get_length(), start_offset, span_length);
    let character_bytes = character_text.get_byte_slice();
    let span_count = source_text.get_byte_slice()[slice_start..slice_end]
        .iter()
        .take_while(|source_byte| character_bytes.contains(source_byte) != is_complement)
        .count();
    Ok(PhpValue::Int(span_count as i64))
}

pub fn run_strspn(native_context: &mut dyn NativeContext) -> NativeResult {
    count_span(native_context, false)
}

pub fn run_strcspn(native_context: &mut dyn NativeContext) -> NativeResult {
    count_span(native_context, true)
}

fn find_substring_tail(native_context: &mut dyn NativeContext, ignore_case: bool) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let before_needle = native_context.read_bool_argument(2);
    let haystack_bytes = haystack_text.get_byte_slice();
    let found_offset = if ignore_case {
        find_byte_slice(
            &haystack_bytes.to_ascii_lowercase(),
            &needle_text.get_byte_slice().to_ascii_lowercase(),
            0,
        )
    } else {
        find_byte_slice(haystack_bytes, needle_text.get_byte_slice(), 0)
    };
    Ok(match found_offset {
        None => PhpValue::Bool(false),
        Some(found_offset) if before_needle => make_string_value(&haystack_bytes[..found_offset]),
        Some(found_offset) => make_string_value(&haystack_bytes[found_offset..]),
    })
}

pub fn run_strstr(native_context: &mut dyn NativeContext) -> NativeResult {
    find_substring_tail(native_context, false)
}

pub fn run_stristr(native_context: &mut dyn NativeContext) -> NativeResult {
    find_substring_tail(native_context, true)
}

/// `strrchr(string $haystack, string $needle, bool $before_needle = false): string|false`
pub fn run_strrchr(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let before_needle = native_context.read_bool_argument(2);
    let haystack_bytes = haystack_text.get_byte_slice();
    let needle_byte = needle_text.get_byte_slice().first().copied().unwrap_or(0);
    Ok(
        match haystack_bytes
            .iter()
            .rposition(|haystack_byte| *haystack_byte == needle_byte)
        {
            None => PhpValue::Bool(false),
            Some(found_offset) if before_needle => {
                make_string_value(&haystack_bytes[..found_offset])
            }
            Some(found_offset) => make_string_value(&haystack_bytes[found_offset..]),
        },
    )
}

pub fn run_strpbrk(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let character_text = native_context.read_string_argument(1);
    if character_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "characters",
            "must be a non-empty string",
        ));
    }
    let source_bytes = source_text.get_byte_slice();
    Ok(
        match source_bytes
            .iter()
            .position(|source_byte| character_text.get_byte_slice().contains(source_byte))
        {
            Some(found_offset) => make_string_value(&source_bytes[found_offset..]),
            None => PhpValue::Bool(false),
        },
    )
}

/// `strtok()`'s state: the string being split and where it is.
#[derive(Default)]
struct TokenState {
    source_bytes: Vec<u8>,
    scan_offset: usize,
}

/// `strtok(string $string, ?string $token = null): string|false`
pub fn run_strtok(native_context: &mut dyn NativeContext) -> NativeResult {
    let first_text = native_context.read_string_argument(0);
    let delimiter_bytes = match native_context.read_optional_string_argument(1) {
        Some(token_text) => {
            let token_state = native_context
                .get_extension_state()
                .get_state::<TokenState>();
            token_state.source_bytes = first_text.get_byte_slice().to_vec();
            token_state.scan_offset = 0;
            token_text.get_byte_slice().to_vec()
        }
        None => first_text.get_byte_slice().to_vec(),
    };
    let token_state = native_context
        .get_extension_state()
        .get_state::<TokenState>();
    let source_length = token_state.source_bytes.len();
    let mut token_start = token_state.scan_offset;
    while token_start < source_length
        && delimiter_bytes.contains(&token_state.source_bytes[token_start])
    {
        token_start += 1;
    }
    if token_start >= source_length {
        token_state.scan_offset = source_length;
        return Ok(PhpValue::Bool(false));
    }
    let mut token_end = token_start;
    while token_end < source_length
        && !delimiter_bytes.contains(&token_state.source_bytes[token_end])
    {
        token_end += 1;
    }
    token_state.scan_offset = (token_end + 1).min(source_length);
    if token_end >= source_length {
        token_state.scan_offset = source_length;
    }
    Ok(make_string_value(
        &token_state.source_bytes[token_start..token_end],
    ))
}

/// `str_replace()` and `str_ireplace()`.
fn replace_text(native_context: &mut dyn NativeContext, ignore_case: bool) -> NativeResult {
    let search_value = native_context.read_argument(0);
    let replace_value = native_context.read_argument(1);
    let subject_value = native_context.read_argument(2);
    if let (PhpValue::String(_), PhpValue::Array(_)) = (&search_value, &replace_value) {
        return Err(native_context.create_argument_error(
            "TypeError",
            2,
            "replace",
            "must be of type string when argument #1 ($search) is a string",
        ));
    }
    let search_items: Vec<Vec<u8>> = match &search_value {
        PhpValue::Array(search_array) => {
            let mut search_items = Vec::new();
            for (_, element_value) in search_array.iterate_entry_items() {
                search_items.push(
                    convert_element_to_string(native_context, element_value)?
                        .get_byte_slice()
                        .to_vec(),
                );
            }
            search_items
        }
        other_value => vec![
            native_context
                .convert_to_string(other_value)?
                .get_byte_slice()
                .to_vec(),
        ],
    };
    let replace_items: Vec<Vec<u8>> = match &replace_value {
        PhpValue::Array(replace_array) => {
            let mut replace_items = Vec::new();
            for (_, element_value) in replace_array.iterate_entry_items() {
                replace_items.push(
                    convert_element_to_string(native_context, element_value)?
                        .get_byte_slice()
                        .to_vec(),
                );
            }
            replace_items
        }
        other_value => {
            let replace_bytes = native_context
                .convert_to_string(other_value)?
                .get_byte_slice()
                .to_vec();
            vec![replace_bytes; search_items.len()]
        }
    };
    let mut replace_count = 0i64;
    let result_value = match &subject_value {
        PhpValue::Array(subject_array) => {
            let mut result_array = PhpArray::create_empty();
            for (array_key, element_value) in subject_array.iterate_entry_items() {
                let element_value = element_value.resolve_reference();
                let replaced_value = match &element_value {
                    PhpValue::Array(_) | PhpValue::Object(_) => element_value.clone(),
                    other_value => {
                        let subject_text = native_context.convert_to_string(other_value)?;
                        make_string_value(&replace_all_items(
                            subject_text.get_byte_slice(),
                            &search_items,
                            &replace_items,
                            ignore_case,
                            &mut replace_count,
                        ))
                    }
                };
                result_array.set_value(array_key, replaced_value);
            }
            PhpValue::Array(result_array)
        }
        other_value => {
            let subject_text = native_context.convert_to_string(other_value)?;
            make_string_value(&replace_all_items(
                subject_text.get_byte_slice(),
                &search_items,
                &replace_items,
                ignore_case,
                &mut replace_count,
            ))
        }
    };
    if native_context.is_argument_passed(3) {
        native_context.write_reference_argument(3, PhpValue::Int(replace_count));
    }
    Ok(result_value)
}

fn replace_all_items(
    subject_bytes: &[u8],
    search_items: &[Vec<u8>],
    replace_items: &[Vec<u8>],
    ignore_case: bool,
    replace_count: &mut i64,
) -> Vec<u8> {
    let mut current_bytes = subject_bytes.to_vec();
    for (search_index, search_bytes) in search_items.iter().enumerate() {
        if search_bytes.is_empty() {
            continue;
        }
        let replace_bytes = replace_items
            .get(search_index)
            .map_or(&[][..], Vec::as_slice);
        current_bytes = replace_one_needle(
            &current_bytes,
            search_bytes,
            replace_bytes,
            ignore_case,
            replace_count,
        );
        if current_bytes.is_empty() {
            break;
        }
    }
    current_bytes
}

fn replace_one_needle(
    subject_bytes: &[u8],
    search_bytes: &[u8],
    replace_bytes: &[u8],
    ignore_case: bool,
    replace_count: &mut i64,
) -> Vec<u8> {
    let lower_subject;
    let lower_search;
    let (scan_subject, scan_search) = if ignore_case {
        lower_subject = subject_bytes.to_ascii_lowercase();
        lower_search = search_bytes.to_ascii_lowercase();
        (&lower_subject[..], &lower_search[..])
    } else {
        (subject_bytes, search_bytes)
    };
    let mut result_bytes = Vec::with_capacity(subject_bytes.len());
    let mut copy_start = 0;
    while let Some(found_offset) = find_byte_slice(scan_subject, scan_search, copy_start) {
        result_bytes.extend_from_slice(&subject_bytes[copy_start..found_offset]);
        result_bytes.extend_from_slice(replace_bytes);
        copy_start = found_offset + search_bytes.len();
        *replace_count += 1;
    }
    result_bytes.extend_from_slice(&subject_bytes[copy_start..]);
    result_bytes
}

pub fn run_str_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    replace_text(native_context, false)
}

pub fn run_str_ireplace(native_context: &mut dyn NativeContext) -> NativeResult {
    replace_text(native_context, true)
}

/// `addslashes(string $string): string`
pub fn run_addslashes(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let mut result_bytes = Vec::with_capacity(source_text.get_length());
    for source_byte in source_text.get_byte_slice() {
        match source_byte {
            b'\'' | b'"' | b'\\' => {
                result_bytes.push(b'\\');
                result_bytes.push(*source_byte);
            }
            0 => result_bytes.extend_from_slice(b"\\0"),
            other_byte => result_bytes.push(*other_byte),
        }
    }
    Ok(make_string_value(&result_bytes))
}

/// `stripslashes(string $string): string`
pub fn run_stripslashes(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let source_bytes = source_text.get_byte_slice();
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    let mut byte_index = 0;
    while byte_index < source_bytes.len() {
        if source_bytes[byte_index] == b'\\' {
            byte_index += 1;
            if let Some(escaped_byte) = source_bytes.get(byte_index) {
                result_bytes.push(if *escaped_byte == b'0' {
                    0
                } else {
                    *escaped_byte
                });
            }
        } else {
            result_bytes.push(source_bytes[byte_index]);
        }
        byte_index += 1;
    }
    Ok(make_string_value(&result_bytes))
}

/// `addcslashes(string $string, string $characters): string`
pub fn run_addcslashes(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let character_text = native_context.read_string_argument(1);
    let character_mask = read_character_mask(native_context, character_text.get_byte_slice());
    let mut result_bytes = Vec::with_capacity(source_text.get_length());
    for source_byte in source_text.get_byte_slice() {
        if !character_mask[*source_byte as usize] {
            result_bytes.push(*source_byte);
            continue;
        }
        result_bytes.push(b'\\');
        if *source_byte < 32 || *source_byte > 126 {
            match source_byte {
                b'\n' => result_bytes.push(b'n'),
                b'\t' => result_bytes.push(b't'),
                b'\r' => result_bytes.push(b'r'),
                0x07 => result_bytes.push(b'a'),
                0x0b => result_bytes.push(b'v'),
                0x08 => result_bytes.push(b'b'),
                0x0c => result_bytes.push(b'f'),
                other_byte => {
                    result_bytes.extend_from_slice(format!("{other_byte:03o}").as_bytes())
                }
            }
        } else {
            result_bytes.push(*source_byte);
        }
    }
    Ok(make_string_value(&result_bytes))
}

/// `stripcslashes(string $string): string`
pub fn run_stripcslashes(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let source_bytes = source_text.get_byte_slice();
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    let mut byte_index = 0;
    while byte_index < source_bytes.len() {
        if source_bytes[byte_index] != b'\\' || byte_index + 1 >= source_bytes.len() {
            result_bytes.push(source_bytes[byte_index]);
            byte_index += 1;
            continue;
        }
        byte_index += 1;
        match source_bytes[byte_index] {
            b'n' => result_bytes.push(b'\n'),
            b't' => result_bytes.push(b'\t'),
            b'r' => result_bytes.push(b'\r'),
            b'a' => result_bytes.push(0x07),
            b'v' => result_bytes.push(0x0b),
            b'b' => result_bytes.push(0x08),
            b'f' => result_bytes.push(0x0c),
            b'x' if source_bytes
                .get(byte_index + 1)
                .is_some_and(u8::is_ascii_hexdigit) =>
            {
                let mut hex_value = 0u32;
                let mut digit_count = 0;
                while digit_count < 2
                    && let Some(hex_byte) = source_bytes
                        .get(byte_index + 1)
                        .filter(|hex_byte| hex_byte.is_ascii_hexdigit())
                {
                    hex_value = hex_value * 16 + (*hex_byte as char).to_digit(16).unwrap_or(0);
                    byte_index += 1;
                    digit_count += 1;
                }
                result_bytes.push(hex_value as u8);
            }
            b'0'..=b'7' => {
                let mut octal_value = 0u32;
                let mut digit_count = 0;
                while digit_count < 3
                    && let Some(octal_byte) = source_bytes
                        .get(byte_index)
                        .filter(|octal_byte| (b'0'..=b'7').contains(octal_byte))
                {
                    octal_value = octal_value * 8 + u32::from(octal_byte - b'0');
                    byte_index += 1;
                    digit_count += 1;
                }
                byte_index -= 1;
                result_bytes.push(octal_value as u8);
            }
            other_byte => result_bytes.push(other_byte),
        }
        byte_index += 1;
    }
    Ok(make_string_value(&result_bytes))
}

pub fn run_bin2hex(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let mut hex_text = String::with_capacity(source_text.get_length() * 2);
    for source_byte in source_text.get_byte_slice() {
        hex_text.push_str(&format!("{source_byte:02x}"));
    }
    Ok(PhpValue::from(hex_text.as_str()))
}

pub fn run_hex2bin(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let source_bytes = source_text.get_byte_slice();
    if !source_bytes.len().is_multiple_of(2) {
        native_context.report_warning("Hexadecimal input string must have an even length");
        return Ok(PhpValue::Bool(false));
    }
    let mut result_bytes = Vec::with_capacity(source_bytes.len() / 2);
    for hex_pair in source_bytes.chunks(2) {
        let (Some(high_digit), Some(low_digit)) = (
            (hex_pair[0] as char).to_digit(16),
            (hex_pair[1] as char).to_digit(16),
        ) else {
            native_context.report_warning("Input string must be hexadecimal string");
            return Ok(PhpValue::Bool(false));
        };
        result_bytes.push((high_digit * 16 + low_digit) as u8);
    }
    Ok(make_string_value(&result_bytes))
}

/// `strrev()`'s friend: `str_word_count(string $string, int $format = 0, ?string $characters = null): array|int`
pub fn run_str_word_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let output_format = native_context.read_int_argument(1);
    let extra_mask = match native_context.read_optional_string_argument(2) {
        Some(character_text) => {
            read_character_mask(native_context, character_text.get_byte_slice())
        }
        None => [false; 256],
    };
    if !(0..=2).contains(&output_format) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "format",
            "must be a valid format value",
        ));
    }
    let source_bytes = source_text.get_byte_slice();
    let is_word_byte = |byte_index: usize| {
        let current_byte = source_bytes[byte_index];
        current_byte.is_ascii_alphabetic()
            || extra_mask[current_byte as usize]
            || current_byte == b'\''
            || current_byte == b'-'
    };
    let mut word_items: Vec<(usize, &[u8])> = Vec::new();
    let mut byte_index = 0;
    // A leading `'` or `-`, or a trailing `-`, isn't part of a word.
    while byte_index < source_bytes.len() {
        let word_start = byte_index;
        while byte_index < source_bytes.len() && is_word_byte(byte_index) {
            let current_byte = source_bytes[byte_index];
            if byte_index == word_start
                && (current_byte == b'\'' || current_byte == b'-')
                && !extra_mask[current_byte as usize]
            {
                break;
            }
            byte_index += 1;
        }
        let mut word_end = byte_index;
        if word_end > word_start
            && source_bytes[word_end - 1] == b'-'
            && !extra_mask[b'-' as usize]
            && word_end == source_bytes.len()
        {
            word_end -= 1;
        }
        if word_end > word_start {
            word_items.push((word_start, &source_bytes[word_start..word_end]));
        }
        if byte_index == word_start {
            byte_index += 1;
        }
    }
    Ok(match output_format {
        0 => PhpValue::Int(word_items.len() as i64),
        1 => PhpValue::Array(PhpArray::create_list(
            word_items
                .iter()
                .map(|(_, word_bytes)| make_string_value(word_bytes))
                .collect(),
        )),
        _ => {
            let mut word_array = PhpArray::create_empty();
            for (word_start, word_bytes) in word_items {
                word_array.set_value(
                    ArrayKey::Int(word_start as i64),
                    make_string_value(word_bytes),
                );
            }
            PhpValue::Array(word_array)
        }
    })
}

/// `similar_text(string $string1, string $string2, &$percent = null): int`
pub fn run_similar_text(native_context: &mut dyn NativeContext) -> NativeResult {
    let first_text = native_context.read_string_argument(0);
    let second_text = native_context.read_string_argument(1);
    let similar_count =
        count_similar_bytes(first_text.get_byte_slice(), second_text.get_byte_slice());
    let total_length = first_text.get_length() + second_text.get_length();
    if native_context.is_argument_passed(2) {
        let similarity_percent = if total_length == 0 {
            0.0
        } else {
            similar_count as f64 * 2.0 * 100.0 / total_length as f64
        };
        native_context.write_reference_argument(2, PhpValue::Float(similarity_percent));
    }
    Ok(PhpValue::Int(similar_count as i64))
}

fn count_similar_bytes(first_bytes: &[u8], second_bytes: &[u8]) -> usize {
    let mut best_length = 0;
    let mut best_first = 0;
    let mut best_second = 0;
    for first_start in 0..first_bytes.len() {
        for second_start in 0..second_bytes.len() {
            let mut match_length = 0;
            while first_start + match_length < first_bytes.len()
                && second_start + match_length < second_bytes.len()
                && first_bytes[first_start + match_length]
                    == second_bytes[second_start + match_length]
            {
                match_length += 1;
            }
            if match_length > best_length {
                best_length = match_length;
                best_first = first_start;
                best_second = second_start;
            }
        }
    }
    if best_length == 0 {
        return 0;
    }
    best_length
        + count_similar_bytes(&first_bytes[..best_first], &second_bytes[..best_second])
        + count_similar_bytes(
            &first_bytes[best_first + best_length..],
            &second_bytes[best_second + best_length..],
        )
}

/// `levenshtein(string $string1, string $string2, int $insertion_cost = 1, int $replacement_cost = 1, int $deletion_cost = 1): int`
pub fn run_levenshtein(native_context: &mut dyn NativeContext) -> NativeResult {
    let first_text = native_context.read_string_argument(0);
    let second_text = native_context.read_string_argument(1);
    let insert_cost = native_context.read_int_argument(2);
    let replace_cost = native_context.read_int_argument(3);
    let delete_cost = native_context.read_int_argument(4);
    let first_bytes = first_text.get_byte_slice();
    let second_bytes = second_text.get_byte_slice();
    if first_bytes.is_empty() {
        return Ok(PhpValue::Int(second_bytes.len() as i64 * insert_cost));
    }
    if second_bytes.is_empty() {
        return Ok(PhpValue::Int(first_bytes.len() as i64 * delete_cost));
    }
    let mut previous_row: Vec<i64> = (0..=second_bytes.len() as i64)
        .map(|column_index| column_index * insert_cost)
        .collect();
    let mut current_row = vec![0i64; second_bytes.len() + 1];
    for (first_index, first_byte) in first_bytes.iter().enumerate() {
        current_row[0] = previous_row[0] + delete_cost;
        for (second_index, second_byte) in second_bytes.iter().enumerate() {
            let replace_total = previous_row[second_index]
                + if first_byte == second_byte {
                    0
                } else {
                    replace_cost
                };
            let insert_total = current_row[second_index] + insert_cost;
            let delete_total = previous_row[second_index + 1] + delete_cost;
            current_row[second_index + 1] = replace_total.min(insert_total).min(delete_total);
        }
        let _ = first_index;
        std::mem::swap(&mut previous_row, &mut current_row);
    }
    Ok(PhpValue::Int(previous_row[second_bytes.len()]))
}

/// `soundex(string $string): string`
pub fn run_soundex(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    // A B C D E F G H I J K L M N O P Q R S T U V W X Y Z
    const SOUNDEX_TABLE: &[u8; 26] = b"01230120022455012623010202";
    let mut soundex_bytes = Vec::with_capacity(4);
    let mut last_code = 0u8;
    for source_byte in source_text.get_byte_slice() {
        if !source_byte.is_ascii_alphabetic() {
            continue;
        }
        let upper_byte = source_byte.to_ascii_uppercase();
        let code_byte = SOUNDEX_TABLE[(upper_byte - b'A') as usize];
        if soundex_bytes.is_empty() {
            soundex_bytes.push(upper_byte);
            last_code = code_byte;
        } else if code_byte != last_code {
            if code_byte != b'0' {
                soundex_bytes.push(code_byte);
            }
            if upper_byte != b'H' && upper_byte != b'W' {
                last_code = code_byte;
            }
        }
        if soundex_bytes.len() == 4 {
            break;
        }
    }
    while soundex_bytes.len() < 4 {
        soundex_bytes.push(b'0');
    }
    Ok(make_string_value(&soundex_bytes))
}

/// `count_chars(string $string, int $mode = 0): array|string`
pub fn run_count_chars(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let count_mode = native_context.read_int_argument(1);
    if !(0..=4).contains(&count_mode) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "mode",
            "must be between 0 and 4 (inclusive)",
        ));
    }
    let mut byte_count_items = [0i64; 256];
    for source_byte in source_text.get_byte_slice() {
        byte_count_items[*source_byte as usize] += 1;
    }
    Ok(match count_mode {
        0..=2 => {
            let mut count_array = PhpArray::create_empty();
            for (byte_value, byte_count) in byte_count_items.iter().enumerate() {
                if count_mode == 0
                    || (count_mode == 1 && *byte_count > 0)
                    || (count_mode == 2 && *byte_count == 0)
                {
                    count_array
                        .set_value(ArrayKey::Int(byte_value as i64), PhpValue::Int(*byte_count));
                }
            }
            PhpValue::Array(count_array)
        }
        _ => make_string_value(
            &(0..=255u8)
                .filter(|byte_value| {
                    (byte_count_items[*byte_value as usize] > 0) == (count_mode == 3)
                })
                .collect::<Vec<u8>>(),
        ),
    })
}

/// php-src's `strnatcmp_ex()`: natural order ("img12" after "img2").
pub fn compare_natural_order(left_bytes: &[u8], right_bytes: &[u8], ignore_case: bool) -> i64 {
    if left_bytes.is_empty() || right_bytes.is_empty() {
        return (left_bytes.len().cmp(&right_bytes.len())) as i64;
    }
    let mut left_index = 0;
    let mut right_index = 0;
    let read_byte =
        |source_bytes: &[u8], byte_index: usize| source_bytes.get(byte_index).copied().unwrap_or(0);
    // C's `isspace()`: `\v` too.
    let is_c_space = |byte_value: u8| byte_value.is_ascii_whitespace() || byte_value == 0x0B;
    // Leading zeros before a digit are skipped once, at the start.
    while left_bytes[left_index] == b'0'
        && left_index + 1 < left_bytes.len()
        && left_bytes[left_index + 1].is_ascii_digit()
    {
        left_index += 1;
    }
    while right_bytes[right_index] == b'0'
        && right_index + 1 < right_bytes.len()
        && right_bytes[right_index + 1].is_ascii_digit()
    {
        right_index += 1;
    }
    loop {
        let mut left_byte = read_byte(left_bytes, left_index);
        let mut right_byte = read_byte(right_bytes, right_index);
        // Skip consecutive whitespace.
        while is_c_space(left_byte) {
            left_index += 1;
            left_byte = read_byte(left_bytes, left_index);
        }
        while is_c_space(right_byte) {
            right_index += 1;
            right_byte = read_byte(right_bytes, right_index);
        }
        if left_byte.is_ascii_digit() && right_byte.is_ascii_digit() {
            // Leading zeros: a fractional comparison.
            let is_fractional = left_byte == b'0' || right_byte == b'0';
            let compare_result = if is_fractional {
                compare_left_aligned(left_bytes, &mut left_index, right_bytes, &mut right_index)
            } else {
                compare_right_aligned(left_bytes, &mut left_index, right_bytes, &mut right_index)
            };
            if compare_result != 0 {
                return compare_result;
            }
            if left_index >= left_bytes.len() && right_index >= right_bytes.len() {
                return 0;
            }
            if left_index >= left_bytes.len() {
                return -1;
            }
            if right_index >= right_bytes.len() {
                return 1;
            }
            // php-src goes on from here without skipping whitespace.
            left_byte = read_byte(left_bytes, left_index);
            right_byte = read_byte(right_bytes, right_index);
        }
        if ignore_case {
            left_byte = left_byte.to_ascii_uppercase();
            right_byte = right_byte.to_ascii_uppercase();
        }
        if left_byte < right_byte {
            return -1;
        }
        if left_byte > right_byte {
            return 1;
        }
        left_index += 1;
        right_index += 1;
        if left_index >= left_bytes.len() && right_index >= right_bytes.len() {
            return 0;
        }
        if left_index >= left_bytes.len() {
            return -1;
        }
        if right_index >= right_bytes.len() {
            return 1;
        }
    }
}

fn compare_right_aligned(
    left_bytes: &[u8],
    left_index: &mut usize,
    right_bytes: &[u8],
    right_index: &mut usize,
) -> i64 {
    let mut bias_result = 0;
    loop {
        let left_byte = left_bytes.get(*left_index).copied().unwrap_or(0);
        let right_byte = right_bytes.get(*right_index).copied().unwrap_or(0);
        let left_digit = left_byte.is_ascii_digit();
        let right_digit = right_byte.is_ascii_digit();
        if !left_digit && !right_digit {
            return bias_result;
        }
        if !left_digit {
            return -1;
        }
        if !right_digit {
            return 1;
        }
        if bias_result == 0 {
            bias_result = (left_byte.cmp(&right_byte)) as i64;
        }
        *left_index += 1;
        *right_index += 1;
    }
}

fn compare_left_aligned(
    left_bytes: &[u8],
    left_index: &mut usize,
    right_bytes: &[u8],
    right_index: &mut usize,
) -> i64 {
    loop {
        let left_byte = left_bytes.get(*left_index).copied().unwrap_or(0);
        let right_byte = right_bytes.get(*right_index).copied().unwrap_or(0);
        let left_digit = left_byte.is_ascii_digit();
        let right_digit = right_byte.is_ascii_digit();
        if !left_digit && !right_digit {
            return 0;
        }
        if !left_digit {
            return -1;
        }
        if !right_digit {
            return 1;
        }
        if left_byte != right_byte {
            return (left_byte.cmp(&right_byte)) as i64;
        }
        *left_index += 1;
        *right_index += 1;
    }
}

pub fn run_strnatcmp(native_context: &mut dyn NativeContext) -> NativeResult {
    let left_text = native_context.read_string_argument(0);
    let right_text = native_context.read_string_argument(1);
    Ok(PhpValue::Int(compare_natural_order(
        left_text.get_byte_slice(),
        right_text.get_byte_slice(),
        false,
    )))
}

pub fn run_strnatcasecmp(native_context: &mut dyn NativeContext) -> NativeResult {
    let left_text = native_context.read_string_argument(0);
    let right_text = native_context.read_string_argument(1);
    Ok(PhpValue::Int(compare_natural_order(
        left_text.get_byte_slice(),
        right_text.get_byte_slice(),
        true,
    )))
}

/// `strcoll()`: in the C locale, a byte comparison.
pub fn run_strcoll(native_context: &mut dyn NativeContext) -> NativeResult {
    let left_text = native_context.read_string_argument(0);
    let right_text = native_context.read_string_argument(1);
    Ok(PhpValue::Int(
        left_text.get_byte_slice().cmp(right_text.get_byte_slice()) as i64,
    ))
}

/// `str_shuffle(string $string): string`
pub fn run_str_shuffle(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let shuffled_bytes = nphp_ext_random::shuffle_byte_items(
        native_context,
        source_text.get_byte_slice().to_vec(),
        true,
    )?;
    Ok(make_string_value(&shuffled_bytes))
}

/// `quotemeta(string $string): string`
pub fn run_quotemeta(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let mut result_bytes = Vec::with_capacity(source_text.get_length());
    for source_byte in source_text.get_byte_slice() {
        if b".\\+*?[^]$()".contains(source_byte) {
            result_bytes.push(b'\\');
        }
        result_bytes.push(*source_byte);
    }
    Ok(make_string_value(&result_bytes))
}

/// `utf8_encode()`: Latin-1 to UTF-8 (deprecated since PHP 8.2).
pub fn run_utf8_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let encoded_text: String = source_text
        .get_byte_slice()
        .iter()
        .map(|source_byte| *source_byte as char)
        .collect();
    Ok(PhpValue::from(encoded_text.as_str()))
}

/// `utf8_decode()`: UTF-8 to Latin-1, `?` for what Latin-1 lacks.
pub fn run_utf8_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let mut result_bytes = Vec::with_capacity(source_text.get_length());
    for decoded_char in String::from_utf8_lossy(source_text.get_byte_slice()).chars() {
        let code_point = decoded_char as u32;
        result_bytes.push(if code_point < 256 && decoded_char != '\u{fffd}' {
            code_point as u8
        } else {
            b'?'
        });
    }
    Ok(make_string_value(&result_bytes))
}
