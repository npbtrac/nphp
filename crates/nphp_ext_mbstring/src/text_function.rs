//! The mbstring functions that measure, search, cut and change text:
//! `mb_strlen()`, `mb_strpos()` and its variants, `mb_substr()`,
//! `mb_strcut()`, `mb_str_split()`, `mb_strwidth()`, `mb_strimwidth()`,
//! the case functions, `mb_trim()`, `mb_str_pad()`, `mb_ord()`,
//! `mb_chr()`, `mb_check_encoding()` and `mb_scrub()` (php-src's
//! `PHP_FUNCTION`s in `mbstring.c`).

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult, PhpArray,
    PhpString, PhpValue, make_string_value,
};
use nphp_libmbfl_sys::{
    ERROR_ENCODING, ERROR_NOT_FOUND, ERROR_OFFSET, TextEncoding, UNTIL_END, check_text_encoding,
    convert_case, convert_text, count_characters, count_occurrences, cut_bytes, extract_characters,
    find_text_position, make_character, measure_width, read_code_point, split_characters,
    take_illegal_count, trim_characters, trim_to_width,
};

use crate::{
    MbState, VALUE_ERROR_CLASS, VisitedReferenceSet, check_nesting_depth, resolve_encoding_argument,
};

pub(crate) const TEXT_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("mb_str_split", run_mb_str_split),
    ("mb_strlen", run_mb_strlen),
    ("mb_strpos", run_mb_strpos),
    ("mb_strrpos", run_mb_strrpos),
    ("mb_stripos", run_mb_stripos),
    ("mb_strripos", run_mb_strripos),
    ("mb_strstr", run_mb_strstr),
    ("mb_strrchr", run_mb_strrchr),
    ("mb_stristr", run_mb_stristr),
    ("mb_strrichr", run_mb_strrichr),
    ("mb_substr_count", run_mb_substr_count),
    ("mb_substr", run_mb_substr),
    ("mb_strcut", run_mb_strcut),
    ("mb_strwidth", run_mb_strwidth),
    ("mb_strimwidth", run_mb_strimwidth),
    ("mb_convert_case", run_mb_convert_case),
    ("mb_strtoupper", run_mb_strtoupper),
    ("mb_strtolower", run_mb_strtolower),
    ("mb_ucfirst", run_mb_ucfirst),
    ("mb_lcfirst", run_mb_lcfirst),
    ("mb_trim", run_mb_trim),
    ("mb_ltrim", run_mb_ltrim),
    ("mb_rtrim", run_mb_rtrim),
    ("mb_check_encoding", run_mb_check_encoding),
    ("mb_scrub", run_mb_scrub),
    ("mb_ord", run_mb_ord),
    ("mb_chr", run_mb_chr),
    ("mb_str_pad", run_mb_str_pad),
];

/// php-src's `php_case_mode` values (`MB_CASE_*`).
const CASE_UPPER: i32 = 0;
const CASE_LOWER: i32 = 1;
const CASE_TITLE: i32 = 2;
const CASE_MODE_COUNT: i64 = 8;

/// `STR_PAD_*`.
const PAD_LEFT: i64 = 0;
const PAD_RIGHT: i64 = 1;
const PAD_BOTH: i64 = 2;

/// The longest string a function builds (as `str_repeat()` allows).
const MAX_RESULT_LENGTH: usize = (1 << 31) * 8;

/// php-src's `mb_trim_mode`.
const TRIM_LEFT: i32 = 1;
const TRIM_RIGHT: i32 = 2;
const TRIM_BOTH: i32 = 3;

fn create_value_error(
    native_context: &dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
    error_text: &str,
) -> NativeError {
    native_context.create_argument_error(
        VALUE_ERROR_CLASS,
        argument_number,
        parameter_name,
        error_text,
    )
}

/// `zend_argument_must_not_be_empty_error()`.
fn create_empty_error(
    native_context: &dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
) -> NativeError {
    create_value_error(
        native_context,
        argument_number,
        parameter_name,
        "must not be empty",
    )
}

/// `mb_str_split(string $string, int $length = 1, ?string $encoding = null): array`
fn run_mb_str_split(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let split_length = native_context.read_int_argument(1);
    if split_length <= 0 {
        return Err(create_value_error(
            native_context,
            2,
            "length",
            "must be greater than 0",
        ));
    }
    if split_length > i64::from(u32::MAX / 4) {
        return Err(create_value_error(
            native_context,
            2,
            "length",
            "is too large",
        ));
    }
    let split_length = (split_length as usize).min(source_text.get_length());
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    if source_text.is_empty() {
        return Ok(PhpValue::Array(PhpArray::create_empty()));
    }
    let chunk_items = split_characters(source_text.get_byte_slice(), split_length, text_encoding);
    Ok(PhpValue::Array(PhpArray::create_list(
        chunk_items
            .iter()
            .map(|chunk_bytes| make_string_value(chunk_bytes))
            .collect(),
    )))
}

/// `mb_strlen(string $string, ?string $encoding = null): int`
fn run_mb_strlen(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    Ok(PhpValue::Int(
        count_characters(source_text.get_byte_slice(), text_encoding) as i64,
    ))
}

/// php-src's `handle_strpos_error()`, then false.
fn handle_position_error(
    native_context: &mut dyn NativeContext,
    error_code: usize,
) -> NativeResult {
    match error_code {
        ERROR_NOT_FOUND => {}
        ERROR_ENCODING => native_context.report_warning("Conversion error"),
        ERROR_OFFSET => {
            return Err(create_value_error(
                native_context,
                3,
                "offset",
                "must be contained in argument #1 ($haystack)",
            ));
        }
        _ => {
            return Err(NativeError::create_throw(
                VALUE_ERROR_CLASS,
                "mb_strpos(): Unknown error",
            ));
        }
    }
    Ok(PhpValue::Bool(false))
}

/// `mb_strpos()`, `mb_strrpos()`, `mb_stripos()`, `mb_strripos()`:
/// `(string $haystack, string $needle, int $offset = 0, ?string $encoding = null): int|false`
fn run_position_search(
    native_context: &mut dyn NativeContext,
    is_reverse: bool,
    ignores_case: bool,
) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let start_offset = native_context.read_int_argument(2);
    let text_encoding = resolve_encoding_argument(native_context, 3, "encoding")?;
    let start_offset = isize::try_from(start_offset).unwrap_or(if start_offset < 0 {
        isize::MIN
    } else {
        isize::MAX
    });
    let found_position = find_text_position(
        haystack_text.get_byte_slice(),
        needle_text.get_byte_slice(),
        text_encoding,
        start_offset,
        is_reverse,
        ignores_case,
    );
    if is_position_error(found_position) {
        return handle_position_error(native_context, found_position);
    }
    Ok(PhpValue::Int(found_position as i64))
}

/// `mbfl_is_error()`: the top values of `size_t` are error codes.
fn is_position_error(found_position: usize) -> bool {
    found_position >= usize::MAX - 16
}

fn run_mb_strpos(native_context: &mut dyn NativeContext) -> NativeResult {
    run_position_search(native_context, false, false)
}

fn run_mb_strrpos(native_context: &mut dyn NativeContext) -> NativeResult {
    run_position_search(native_context, true, false)
}

fn run_mb_stripos(native_context: &mut dyn NativeContext) -> NativeResult {
    run_position_search(native_context, false, true)
}

fn run_mb_strripos(native_context: &mut dyn NativeContext) -> NativeResult {
    run_position_search(native_context, true, true)
}

/// php-src's `php_mb_strstr_variants()`:
/// `(string $haystack, string $needle, bool $before_needle = false, ?string $encoding = null): string|false`
fn run_part_search(
    native_context: &mut dyn NativeContext,
    is_reverse: bool,
    ignores_case: bool,
) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    let is_before_needle = native_context.read_bool_argument(2);
    let text_encoding = resolve_encoding_argument(native_context, 3, "encoding")?;
    let found_position = find_text_position(
        haystack_text.get_byte_slice(),
        needle_text.get_byte_slice(),
        text_encoding,
        0,
        is_reverse,
        ignores_case,
    );
    if is_position_error(found_position) {
        return Ok(PhpValue::Bool(false));
    }
    let part_bytes = if is_before_needle {
        extract_characters(
            haystack_text.get_byte_slice(),
            0,
            found_position,
            text_encoding,
        )
    } else {
        extract_characters(
            haystack_text.get_byte_slice(),
            found_position,
            UNTIL_END,
            text_encoding,
        )
    };
    Ok(make_string_value(&part_bytes))
}

fn run_mb_strstr(native_context: &mut dyn NativeContext) -> NativeResult {
    run_part_search(native_context, false, false)
}

fn run_mb_strrchr(native_context: &mut dyn NativeContext) -> NativeResult {
    run_part_search(native_context, true, false)
}

fn run_mb_stristr(native_context: &mut dyn NativeContext) -> NativeResult {
    run_part_search(native_context, false, true)
}

fn run_mb_strrichr(native_context: &mut dyn NativeContext) -> NativeResult {
    run_part_search(native_context, true, true)
}

/// `mb_substr_count(string $haystack, string $needle, ?string $encoding = null): int`
fn run_mb_substr_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let haystack_text = native_context.read_string_argument(0);
    let needle_text = native_context.read_string_argument(1);
    if needle_text.is_empty() {
        return Err(create_empty_error(native_context, 2, "needle"));
    }
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    match count_occurrences(
        haystack_text.get_byte_slice(),
        needle_text.get_byte_slice(),
        text_encoding,
    ) {
        Some(occurrence_count) => Ok(PhpValue::Int(occurrence_count as i64)),
        None => Err(create_empty_error(native_context, 2, "needle")),
    }
}

/// The message of a `ZEND_LONG_MIN` argument.
fn make_long_range_text() -> String {
    format!("must be between {} and {}", i64::MIN + 1, i64::MAX)
}

/// `mb_substr(string $string, int $start, ?int $length = null, ?string $encoding = null): string`
fn run_mb_substr(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let start_value = native_context.read_int_argument(1);
    let length_value = native_context.read_optional_int_argument(2);
    if start_value == i64::MIN {
        return Err(create_value_error(
            native_context,
            2,
            "start",
            &make_long_range_text(),
        ));
    }
    if length_value == Some(i64::MIN) {
        return Err(create_value_error(
            native_context,
            3,
            "length",
            &make_long_range_text(),
        ));
    }
    let text_encoding = resolve_encoding_argument(native_context, 3, "encoding")?;
    let source_bytes = source_text.get_byte_slice();
    let character_count =
        if start_value < 0 || length_value.is_some_and(|length_value| length_value < 0) {
            count_characters(source_bytes, text_encoding)
        } else {
            0
        };
    let real_start = if start_value >= 0 {
        start_value as usize
    } else if start_value.unsigned_abs() < character_count as u64 {
        character_count - start_value.unsigned_abs() as usize
    } else {
        0
    };
    let real_length = match length_value {
        None => UNTIL_END,
        Some(length_value) if length_value >= 0 => length_value as usize,
        Some(length_value)
            if real_start < character_count
                && length_value.unsigned_abs() < (character_count - real_start) as u64 =>
        {
            character_count - real_start - length_value.unsigned_abs() as usize
        }
        Some(_) => 0,
    };
    Ok(make_string_value(&extract_characters(
        source_bytes,
        real_start,
        real_length,
        text_encoding,
    )))
}

/// `mb_strcut(string $string, int $start, ?int $length = null, ?string $encoding = null): string`
fn run_mb_strcut(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let mut start_value = native_context.read_int_argument(1);
    let length_value = native_context.read_optional_int_argument(2);
    let text_encoding = resolve_encoding_argument(native_context, 3, "encoding")?;
    let source_length = source_text.get_length() as i64;
    let mut length_value = length_value.unwrap_or(source_length);
    if start_value < 0 {
        start_value = (source_length + start_value).max(0);
    }
    if length_value < 0 {
        length_value = ((source_length - start_value) + length_value).max(0);
    }
    if start_value > source_length || length_value == 0 {
        return Ok(make_string_value(b""));
    }
    Ok(make_string_value(&cut_bytes(
        source_text.get_byte_slice(),
        start_value as usize,
        length_value as usize,
        text_encoding,
    )))
}

/// `mb_strwidth(string $string, ?string $encoding = null): int`
fn run_mb_strwidth(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    Ok(PhpValue::Int(
        measure_width(source_text.get_byte_slice(), text_encoding) as i64,
    ))
}

/// `mb_strimwidth(string $string, int $start, int $width, string $trim_marker = "", ?string $encoding = null): string`
fn run_mb_strimwidth(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let mut start_value = native_context.read_int_argument(1);
    let mut width_value = native_context.read_int_argument(2);
    let marker_text = native_context.read_string_argument(3);
    let text_encoding = resolve_encoding_argument(native_context, 4, "encoding")?;
    let source_bytes = source_text.get_byte_slice();
    if start_value != 0 {
        let character_count = count_characters(source_bytes, text_encoding) as i64;
        if start_value < 0 {
            start_value += character_count;
        }
        if start_value < 0 || start_value > character_count {
            return Err(create_value_error(
                native_context,
                2,
                "start",
                "is out of range",
            ));
        }
    }
    if width_value < 0 {
        native_context
            .report_deprecation("passing a negative integer to argument #3 ($width) is deprecated");
        width_value += measure_width(source_bytes, text_encoding) as i64;
        if start_value > 0 {
            let skipped_bytes =
                extract_characters(source_bytes, 0, start_value as usize, text_encoding);
            width_value -= measure_width(&skipped_bytes, text_encoding) as i64;
        }
        if width_value < 0 {
            return Err(create_value_error(
                native_context,
                3,
                "width",
                "is out of range",
            ));
        }
    }
    Ok(make_string_value(&trim_to_width(
        source_bytes,
        marker_text.get_byte_slice(),
        text_encoding,
        start_value as usize,
        width_value as usize,
    )))
}

/// `mb_convert_case(string $string, int $mode, ?string $encoding = null): string`
fn run_mb_convert_case(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let case_mode = native_context.read_int_argument(1);
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    if !(0..CASE_MODE_COUNT).contains(&case_mode) {
        return Err(create_value_error(
            native_context,
            2,
            "mode",
            "must be one of the MB_CASE_* constants",
        ));
    }
    Ok(make_string_value(&convert_case(
        case_mode as i32,
        source_text.get_byte_slice(),
        text_encoding,
    )))
}

/// `mb_strtoupper()` and `mb_strtolower()`:
/// `(string $string, ?string $encoding = null): string`
fn run_case_change(native_context: &mut dyn NativeContext, case_mode: i32) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    Ok(make_string_value(&convert_case(
        case_mode,
        source_text.get_byte_slice(),
        text_encoding,
    )))
}

fn run_mb_strtoupper(native_context: &mut dyn NativeContext) -> NativeResult {
    run_case_change(native_context, CASE_UPPER)
}

fn run_mb_strtolower(native_context: &mut dyn NativeContext) -> NativeResult {
    run_case_change(native_context, CASE_LOWER)
}

/// php-src's `php_mb_ulcfirst()`: the first character in the case, the
/// rest unchanged.
fn run_first_case_change(native_context: &mut dyn NativeContext, case_mode: i32) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    let source_bytes = source_text.get_byte_slice();
    let first_bytes = extract_characters(source_bytes, 0, 1, text_encoding);
    let head_bytes = convert_case(case_mode, &first_bytes, text_encoding);
    if first_bytes == head_bytes {
        return Ok(PhpValue::String(source_text));
    }
    let mut result_bytes = head_bytes;
    result_bytes.extend_from_slice(&extract_characters(
        source_bytes,
        1,
        UNTIL_END,
        text_encoding,
    ));
    Ok(make_string_value(&result_bytes))
}

fn run_mb_ucfirst(native_context: &mut dyn NativeContext) -> NativeResult {
    run_first_case_change(native_context, CASE_TITLE)
}

fn run_mb_lcfirst(native_context: &mut dyn NativeContext) -> NativeResult {
    run_first_case_change(native_context, CASE_LOWER)
}

/// php-src's `php_do_mb_trim()`:
/// `(string $string, ?string $characters = null, ?string $encoding = null): string`
fn run_trim_function(native_context: &mut dyn NativeContext, trim_mode: i32) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let character_text = native_context.read_optional_string_argument(1);
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    Ok(make_string_value(&trim_characters(
        source_text.get_byte_slice(),
        character_text.as_ref().map(PhpString::get_byte_slice),
        trim_mode,
        text_encoding,
    )))
}

fn run_mb_trim(native_context: &mut dyn NativeContext) -> NativeResult {
    run_trim_function(native_context, TRIM_BOTH)
}

fn run_mb_ltrim(native_context: &mut dyn NativeContext) -> NativeResult {
    run_trim_function(native_context, TRIM_LEFT)
}

fn run_mb_rtrim(native_context: &mut dyn NativeContext) -> NativeResult {
    run_trim_function(native_context, TRIM_RIGHT)
}

/// php-src's `php_mb_check_encoding_recursive()`: keys and values, with
/// scalars passing and other types failing.
fn check_array_encoding(
    native_context: &mut dyn NativeContext,
    value_array: &PhpArray,
    text_encoding: TextEncoding,
    visited_set: &mut VisitedReferenceSet,
) -> Result<bool, NativeError> {
    check_nesting_depth(native_context)?;
    for (array_key, entry_value) in value_array.iterate_entry_items() {
        if let nphp_ext_api::ArrayKey::String(key_text) = &array_key
            && !check_text_encoding(key_text.get_byte_slice(), text_encoding)
        {
            return Ok(false);
        }
        let is_valid = match entry_value.resolve_reference() {
            PhpValue::String(entry_text) => {
                check_text_encoding(entry_text.get_byte_slice(), text_encoding)
            }
            PhpValue::Array(entry_array) => {
                if visited_set.is_visiting(entry_value) {
                    native_context.report_warning("Cannot not handle circular references");
                    return Ok(false);
                }
                visited_set.enter_value(entry_value);
                let is_valid =
                    check_array_encoding(native_context, &entry_array, text_encoding, visited_set);
                visited_set.leave_value(entry_value);
                is_valid?
            }
            PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::Null | PhpValue::Bool(_) => true,
            _ => false,
        };
        if !is_valid {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `mb_check_encoding(array|string|null $value = null, ?string $encoding = null): bool`
fn run_mb_check_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let checked_value = native_context.read_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    match checked_value {
        PhpValue::Array(value_array) => Ok(PhpValue::Bool(check_array_encoding(
            native_context,
            &value_array,
            text_encoding,
            &mut VisitedReferenceSet::default(),
        )?)),
        PhpValue::Null => {
            native_context
                .report_deprecation("Calling mb_check_encoding() without argument is deprecated");
            let mb_state = native_context.get_extension_state().get_state::<MbState>();
            mb_state.illegal_char_count += take_illegal_count();
            Ok(PhpValue::Bool(mb_state.illegal_char_count == 0))
        }
        other_value => {
            let checked_text = native_context.convert_to_string(&other_value)?;
            Ok(PhpValue::Bool(check_text_encoding(
                checked_text.get_byte_slice(),
                text_encoding,
            )))
        }
    }
}

/// `php_mb_convert_encoding_ex()`: counts the errors for
/// `mb_check_encoding()` without arguments.
pub(crate) fn convert_counting_errors(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    to_encoding: TextEncoding,
    from_encoding: TextEncoding,
) -> Vec<u8> {
    let converted_bytes = convert_text(source_bytes, to_encoding, from_encoding);
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .illegal_char_count += take_illegal_count();
    converted_bytes
}

/// `mb_scrub(string $string, ?string $encoding = null): string`
fn run_mb_scrub(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    Ok(make_string_value(&convert_counting_errors(
        native_context,
        source_text.get_byte_slice(),
        text_encoding,
        text_encoding,
    )))
}

/// `mb_ord(string $string, ?string $encoding = null): int|false`
fn run_mb_ord(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    if source_text.is_empty() {
        return Err(create_empty_error(native_context, 1, "string"));
    }
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    if text_encoding.is_unsupported_for_code_point() {
        return Err(NativeError::create_throw(
            VALUE_ERROR_CLASS,
            format!(
                "mb_ord() does not support the \"{}\" encoding",
                text_encoding.get_name()
            ),
        ));
    }
    Ok(
        match read_code_point(source_text.get_byte_slice(), text_encoding) {
            Some(code_point) => PhpValue::Int(i64::from(code_point)),
            None => PhpValue::Bool(false),
        },
    )
}

/// `mb_chr(int $codepoint, ?string $encoding = null): string|false`
fn run_mb_chr(native_context: &mut dyn NativeContext) -> NativeResult {
    let code_point = native_context.read_int_argument(0);
    let text_encoding = resolve_encoding_argument(native_context, 1, "encoding")?;
    if text_encoding.is_unsupported_for_code_point() {
        return Err(NativeError::create_throw(
            VALUE_ERROR_CLASS,
            format!(
                "mb_chr() does not support the \"{}\" encoding",
                text_encoding.get_name()
            ),
        ));
    }
    Ok(match make_character(code_point, text_encoding) {
        Some(character_bytes) => make_string_value(&character_bytes),
        None => PhpValue::Bool(false),
    })
}

/// `mb_str_pad(string $string, int $length, string $pad_string = " ", int $pad_type = STR_PAD_RIGHT, ?string $encoding = null): string`
fn run_mb_str_pad(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let pad_to_length = native_context.read_int_argument(1);
    let pad_text = native_context.read_string_argument(2);
    let pad_type = native_context.read_int_argument(3);
    let text_encoding = resolve_encoding_argument(native_context, 4, "encoding")?;
    let source_bytes = source_text.get_byte_slice();
    let source_length = count_characters(source_bytes, text_encoding);
    if pad_to_length < 0 || pad_to_length as usize <= source_length {
        return Ok(PhpValue::String(source_text));
    }
    if pad_text.is_empty() {
        return Err(create_empty_error(native_context, 3, "pad_string"));
    }
    if !(PAD_LEFT..=PAD_BOTH).contains(&pad_type) {
        return Err(create_value_error(
            native_context,
            4,
            "pad_type",
            "must be STR_PAD_LEFT, STR_PAD_RIGHT, or STR_PAD_BOTH",
        ));
    }
    let pad_bytes = pad_text.get_byte_slice();
    let pad_length = count_characters(pad_bytes, text_encoding);
    if pad_length == 0 {
        return Err(create_empty_error(native_context, 3, "pad_string"));
    }
    let pad_count = pad_to_length as usize - source_length;
    let (left_count, right_count) = match pad_type {
        PAD_RIGHT => (0, pad_count),
        PAD_LEFT => (pad_count, 0),
        _ => (pad_count / 2, pad_count - pad_count / 2),
    };
    // php-src's overflow checks: the whole copies of the pad on each side,
    // and the result, must fit in a string.
    let padded_length = [left_count, right_count].iter().try_fold(
        source_bytes.len(),
        |total_length, side_count| {
            (side_count / pad_length)
                .checked_mul(pad_bytes.len())
                .and_then(|side_length| side_length.checked_add(pad_bytes.len()))
                .and_then(|side_length| total_length.checked_add(side_length))
        },
    );
    if !padded_length.is_some_and(|padded_length| padded_length < MAX_RESULT_LENGTH) {
        return Err(NativeError::create_throw("Error", "String size overflow"));
    }
    let mut result_bytes = Vec::new();
    append_padding(
        &mut result_bytes,
        pad_bytes,
        pad_length,
        left_count,
        text_encoding,
    );
    result_bytes.extend_from_slice(source_bytes);
    append_padding(
        &mut result_bytes,
        pad_bytes,
        pad_length,
        right_count,
        text_encoding,
    );
    Ok(make_string_value(&result_bytes))
}

/// `side_count` characters of padding: whole copies of the pad, then its
/// first characters.
fn append_padding(
    result_bytes: &mut Vec<u8>,
    pad_bytes: &[u8],
    pad_length: usize,
    side_count: usize,
    text_encoding: TextEncoding,
) {
    for _ in 0..side_count / pad_length {
        result_bytes.extend_from_slice(pad_bytes);
    }
    result_bytes.extend_from_slice(&extract_characters(
        pad_bytes,
        0,
        side_count % pad_length,
        text_encoding,
    ));
}
