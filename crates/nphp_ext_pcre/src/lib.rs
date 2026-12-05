//! PHP's `pcre` extension: the `preg_*` functions, on a bundled PCRE2 (the
//! library PHP uses), ported from php-src's `ext/pcre/php_pcre.c`.

mod pcre_engine;

use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ExtensionModule, IniEntry, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, PhpArray, PhpString, PhpValue, make_string_value,
};
use nphp_pcre2_sys::{
    PCRE2_ANCHORED, PCRE2_ERROR_NOMATCH, PCRE2_NO_UTF_CHECK, PCRE2_NOTEMPTY_ATSTART,
};

/// Compiles a pattern as the preg functions do (used by SPL's
/// `RegexIterator` to check its pattern).
pub use crate::pcre_engine::compile_pattern;
use crate::pcre_engine::{
    CompiledPattern, MatchSession, PREG_INTERNAL_ERROR, PREG_NO_ERROR, UNSET_OFFSET,
    convert_match_error, pick_match_options, read_error_code, remember_valid_subject,
    write_error_code,
};

/// The `pcre` extension.
pub static PCRE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "pcre",
    extension_version: "8.5.13",
    stub_source: include_str!("pcre.stub.php"),
    function_items: PCRE_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: PCRE_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const PCRE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("preg_match", run_preg_match),
    ("preg_match_all", run_preg_match_all),
    ("preg_replace", run_preg_replace),
    ("preg_filter", run_preg_filter),
    ("preg_replace_callback", run_preg_replace_callback),
    (
        "preg_replace_callback_array",
        run_preg_replace_callback_array,
    ),
    ("preg_split", run_preg_split),
    ("preg_quote", run_preg_quote),
    ("preg_grep", run_preg_grep),
    ("preg_last_error", run_preg_last_error),
    ("preg_last_error_msg", run_preg_last_error_msg),
];

const PCRE_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "pcre.backtrack_limit",
        default_value: "1000000",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "pcre.recursion_limit",
        default_value: "100000",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "pcre.jit",
        default_value: "1",
        check_value: None,
        setting_deprecation: None,
    },
];

const PREG_PATTERN_ORDER: i64 = 1;
const PREG_SET_ORDER: i64 = 2;
const PREG_OFFSET_CAPTURE: i64 = 256;
const PREG_UNMATCHED_AS_NULL: i64 = 512;
const PREG_SPLIT_NO_EMPTY: i64 = 1;
const PREG_SPLIT_DELIM_CAPTURE: i64 = 2;
const PREG_SPLIT_OFFSET_CAPTURE: i64 = 4;
const PREG_GREP_INVERT: i64 = 1;

/// How groups are turned into values: the `PREG_OFFSET_CAPTURE` and
/// `PREG_UNMATCHED_AS_NULL` flags.
#[derive(Clone, Copy)]
struct CaptureMode {
    is_offset_capture: bool,
    is_unmatched_null: bool,
}

impl CaptureMode {
    fn create_from_flags(match_flags: i64) -> Self {
        CaptureMode {
            is_offset_capture: match_flags & PREG_OFFSET_CAPTURE != 0,
            is_unmatched_null: match_flags & PREG_UNMATCHED_AS_NULL != 0,
        }
    }
}

/// One match's groups, what the populate helpers read.
struct MatchGroup<'match_data> {
    subject_bytes: &'match_data [u8],
    offset_items: &'match_data [usize],
    group_count: usize,
    pair_count: usize,
    group_name_items: Option<&'match_data [Option<PhpString>]>,
    mark_bytes: Option<Vec<u8>>,
}

fn add_array_item(target_array: &mut PhpArray, item_value: PhpValue) {
    let _ = target_array.push_value(item_value);
}

fn make_name_key(group_name: &PhpString) -> ArrayKey {
    ArrayKey::String(group_name.clone())
}

/// php-src's `add_named()`: a matched group overwrites, an unmatched one
/// only fills a missing name (for `(?J)` duplicate names).
fn add_named_item(
    target_array: &mut PhpArray,
    group_name: &PhpString,
    item_value: &PhpValue,
    is_unmatched: bool,
) {
    let name_key = make_name_key(group_name);
    if !is_unmatched || !target_array.contains_key(&name_key) {
        target_array.set_value(name_key, item_value.clone());
    }
}

/// A group's text, or `""`/`null` when it didn't take part.
fn make_match_value(
    subject_bytes: &[u8],
    start_offset: usize,
    end_offset: usize,
    is_unmatched_null: bool,
) -> PhpValue {
    if start_offset == UNSET_OFFSET {
        if is_unmatched_null {
            PhpValue::Null
        } else {
            make_string_value(b"")
        }
    } else {
        make_string_value(&subject_bytes[start_offset..end_offset])
    }
}

/// `[text, offset]`, or `[""/null, -1]` for an unmatched group.
fn make_offset_pair(
    subject_bytes: &[u8],
    start_offset: usize,
    end_offset: usize,
    is_unmatched_null: bool,
) -> PhpValue {
    let pair_items = if start_offset == UNSET_OFFSET {
        vec![
            if is_unmatched_null {
                PhpValue::Null
            } else {
                make_string_value(b"")
            },
            PhpValue::Int(-1),
        ]
    } else {
        vec![
            make_string_value(&subject_bytes[start_offset..end_offset]),
            PhpValue::Int(start_offset as i64),
        ]
    };
    PhpValue::Array(PhpArray::create_list(pair_items))
}

/// php-src's `add_offset_pair()`.
fn add_offset_pair(
    target_array: &mut PhpArray,
    subject_bytes: &[u8],
    (start_offset, end_offset): (usize, usize),
    group_name: Option<&PhpString>,
    is_unmatched_null: bool,
) {
    let pair_value = make_offset_pair(subject_bytes, start_offset, end_offset, is_unmatched_null);
    if let Some(group_name) = group_name {
        add_named_item(
            target_array,
            group_name,
            &pair_value,
            start_offset == UNSET_OFFSET,
        );
    }
    add_array_item(target_array, pair_value);
}

/// php-src's `populate_subpat_array()`: one match as `$matches`.
fn populate_group_array(match_group: &MatchGroup<'_>, capture_mode: CaptureMode) -> PhpArray {
    let mut result_array = PhpArray::create_empty();
    let offset_items = match_group.offset_items;
    let read_name = |group_index: usize| {
        match_group
            .group_name_items
            .and_then(|name_items| name_items[group_index].as_ref())
    };
    for group_index in 0..match_group.group_count {
        let offset_range = (
            offset_items[2 * group_index],
            offset_items[2 * group_index + 1],
        );
        if capture_mode.is_offset_capture {
            add_offset_pair(
                &mut result_array,
                match_group.subject_bytes,
                offset_range,
                read_name(group_index),
                capture_mode.is_unmatched_null,
            );
        } else {
            let group_value = make_match_value(
                match_group.subject_bytes,
                offset_range.0,
                offset_range.1,
                capture_mode.is_unmatched_null,
            );
            if let Some(group_name) = read_name(group_index) {
                add_named_item(
                    &mut result_array,
                    group_name,
                    &group_value,
                    offset_range.0 == UNSET_OFFSET,
                );
            }
            add_array_item(&mut result_array, group_value);
        }
    }
    if capture_mode.is_unmatched_null {
        for group_index in match_group.group_count..match_group.pair_count {
            let group_value = if capture_mode.is_offset_capture {
                make_offset_pair(b"", UNSET_OFFSET, UNSET_OFFSET, true)
            } else {
                PhpValue::Null
            };
            if let Some(group_name) = read_name(group_index) {
                add_named_item(&mut result_array, group_name, &group_value, true);
            }
            add_array_item(&mut result_array, group_value);
        }
    }
    if let Some(mark_bytes) = &match_group.mark_bytes {
        result_array.set_value(
            ArrayKey::String(PhpString::from("MARK")),
            make_string_value(mark_bytes),
        );
    }
    result_array
}

fn report_too_many_substrings(native_context: &mut dyn NativeContext) {
    native_context.report_notice("Matched, but too many substrings");
}

/// The options of a search's first match: PCRE2 checks the subject's
/// UTF-8 only in `u` mode.
fn pick_first_options(compiled_pattern: &CompiledPattern) -> u32 {
    if compiled_pattern.is_utf() {
        0
    } else {
        PCRE2_NO_UTF_CHECK
    }
}

const RETRY_EMPTY_OPTIONS: u32 = PCRE2_NO_UTF_CHECK | PCRE2_NOTEMPTY_ATSTART | PCRE2_ANCHORED;

/// php-src's `php_pcre_match_impl()`.
fn run_match_search(native_context: &mut dyn NativeContext, is_global: bool) -> NativeResult {
    let regex_text = native_context.read_string_argument(0);
    let subject_text = native_context.read_string_argument(1);
    let wants_groups = native_context.is_argument_passed(2);
    let match_flags = native_context.read_int_argument(3);
    let start_offset = native_context.read_int_argument(4);
    let Some(compiled_pattern) = compile_pattern(native_context, regex_text.get_byte_slice())
    else {
        return Ok(PhpValue::Bool(false));
    };
    if start_offset == i64::MIN {
        return Err(native_context.create_argument_error(
            "ValueError",
            5,
            "offset",
            &format!("must be greater than {}", i64::MIN),
        ));
    }
    if wants_groups {
        native_context.write_reference_argument(2, PhpValue::Array(PhpArray::create_empty()));
    }
    let mut group_order = if is_global { PREG_PATTERN_ORDER } else { 0 };
    let capture_mode = CaptureMode::create_from_flags(match_flags);
    if match_flags & 0xff != 0 {
        group_order = match_flags & 0xff;
        if (is_global && !(PREG_PATTERN_ORDER..=PREG_SET_ORDER).contains(&group_order))
            || (!is_global && group_order != 0)
        {
            return Err(native_context.create_argument_error(
                "ValueError",
                4,
                "flags",
                "must be a PREG_* constant",
            ));
        }
    }
    let subject_bytes = subject_text.get_byte_slice();
    let subject_length = subject_bytes.len();
    let mut search_offset = if start_offset < 0 {
        subject_length.saturating_sub(start_offset.unsigned_abs() as usize)
    } else {
        start_offset as usize
    };
    if search_offset > subject_length {
        write_error_code(native_context, PREG_INTERNAL_ERROR);
        return Ok(PhpValue::Bool(false));
    }
    let pair_count = compiled_pattern.capture_count as usize + 1;
    let group_name_items = if wants_groups {
        compiled_pattern.group_name_items.clone()
    } else {
        None
    };
    write_error_code(native_context, PREG_NO_ERROR);
    let mut match_session = MatchSession::create(native_context, compiled_pattern.clone());
    let mut group_array = PhpArray::create_empty();
    let mut pattern_set_items: Option<Vec<PhpArray>> =
        (is_global && wants_groups && group_order == PREG_PATTERN_ORDER)
            .then(|| vec![PhpArray::create_empty(); pair_count]);
    let mut mark_array: Option<PhpArray> = None;
    let mut matched_count: i64 = 0;
    let original_offset = search_offset;
    let first_options = pick_match_options(
        native_context,
        &compiled_pattern,
        &subject_text,
        search_offset,
    );
    let mut match_result = match_session.run_match(subject_bytes, search_offset, first_options);
    'search: loop {
        if match_result >= 0 {
            if match_result == 0 {
                report_too_many_substrings(native_context);
                match_result = pair_count as i32;
            }
            loop {
                matched_count += 1;
                let offset_items = match_session.read_offset_items();
                let group_count = match_result as usize;
                if wants_groups {
                    if offset_items[1] < offset_items[0] {
                        native_context.report_warning("Get subpatterns list failed");
                        if !(is_global && group_order == PREG_SET_ORDER) {
                            group_array = PhpArray::create_empty();
                        }
                        native_context.write_reference_argument(2, PhpValue::Array(group_array));
                        return Ok(PhpValue::Bool(false));
                    }
                    if let Some(set_items) = &mut pattern_set_items {
                        for (group_index, set_array) in set_items.iter_mut().enumerate() {
                            let (group_start, group_end) = if group_index < group_count {
                                (
                                    offset_items[2 * group_index],
                                    offset_items[2 * group_index + 1],
                                )
                            } else {
                                (UNSET_OFFSET, UNSET_OFFSET)
                            };
                            if capture_mode.is_offset_capture {
                                add_offset_pair(
                                    set_array,
                                    subject_bytes,
                                    (group_start, group_end),
                                    None,
                                    capture_mode.is_unmatched_null,
                                );
                            } else {
                                add_array_item(
                                    set_array,
                                    make_match_value(
                                        subject_bytes,
                                        group_start,
                                        group_end,
                                        capture_mode.is_unmatched_null,
                                    ),
                                );
                            }
                        }
                        if let Some(mark_bytes) = match_session.read_mark() {
                            mark_array
                                .get_or_insert_with(PhpArray::create_empty)
                                .set_value(
                                    ArrayKey::Int(matched_count - 1),
                                    make_string_value(&mark_bytes),
                                );
                        }
                    } else {
                        let match_group = MatchGroup {
                            subject_bytes,
                            offset_items: &offset_items,
                            group_count,
                            pair_count,
                            group_name_items: group_name_items.as_deref(),
                            mark_bytes: match_session.read_mark(),
                        };
                        let match_array = populate_group_array(&match_group, capture_mode);
                        if is_global {
                            add_array_item(&mut group_array, PhpValue::Array(match_array));
                        } else {
                            group_array = match_array;
                            break 'search;
                        }
                    }
                }
                search_offset = offset_items[1];
                if search_offset == offset_items[0] {
                    match_result =
                        match_session.run_match(subject_bytes, search_offset, RETRY_EMPTY_OPTIONS);
                    if match_result >= 0 {
                        if is_global {
                            continue;
                        }
                        break 'search;
                    } else if match_result == PCRE2_ERROR_NOMATCH {
                        if search_offset < subject_length {
                            search_offset +=
                                compiled_pattern.measure_unit_length(subject_bytes, search_offset);
                        } else {
                            break 'search;
                        }
                    } else {
                        write_error_code(native_context, convert_match_error(match_result));
                        break 'search;
                    }
                }
                break;
            }
        } else if match_result == PCRE2_ERROR_NOMATCH {
            break;
        } else {
            write_error_code(native_context, convert_match_error(match_result));
            break;
        }
        if !is_global {
            break;
        }
        match_result = match_session.run_match(subject_bytes, search_offset, PCRE2_NO_UTF_CHECK);
    }
    if let Some(set_items) = pattern_set_items {
        for (group_index, set_array) in set_items.into_iter().enumerate() {
            let set_value = PhpValue::Array(set_array);
            if let Some(group_name) = group_name_items
                .as_ref()
                .and_then(|name_items| name_items[group_index].as_ref())
            {
                group_array.set_value(make_name_key(group_name), set_value.clone());
            }
            add_array_item(&mut group_array, set_value);
        }
        if let Some(mark_array) = mark_array {
            group_array.set_value(
                ArrayKey::String(PhpString::from("MARK")),
                PhpValue::Array(mark_array),
            );
        }
    }
    if wants_groups {
        native_context.write_reference_argument(2, PhpValue::Array(group_array));
    }
    if read_error_code(native_context) == PREG_NO_ERROR {
        if compiled_pattern.is_utf() && original_offset == 0 {
            remember_valid_subject(native_context, &subject_text);
        }
        Ok(PhpValue::Int(matched_count))
    } else {
        Ok(PhpValue::Bool(false))
    }
}

/// `preg_match(string $pattern, string $subject, &$matches = null, int $flags = 0, int $offset = 0): int|false`
fn run_preg_match(native_context: &mut dyn NativeContext) -> NativeResult {
    run_match_search(native_context, false)
}

/// `preg_match_all(...)`
fn run_preg_match_all(native_context: &mut dyn NativeContext) -> NativeResult {
    run_match_search(native_context, true)
}

/// php-src's `preg_get_backref()`: `\N`, `$N` or `${N}` at `walk_index`,
/// with N up to two digits.
fn parse_back_reference(replacement_bytes: &[u8], walk_index: usize) -> Option<(usize, usize)> {
    let read_byte = |byte_index: usize| replacement_bytes.get(byte_index).copied().unwrap_or(0);
    if read_byte(walk_index + 1) == 0 {
        return None;
    }
    let mut scan_index = walk_index;
    let is_in_brace = replacement_bytes[walk_index] == b'$' && read_byte(walk_index + 1) == b'{';
    if is_in_brace {
        scan_index += 1;
    }
    scan_index += 1;
    if !read_byte(scan_index).is_ascii_digit() {
        return None;
    }
    let mut group_number = usize::from(read_byte(scan_index) - b'0');
    scan_index += 1;
    if read_byte(scan_index).is_ascii_digit() {
        group_number = group_number * 10 + usize::from(read_byte(scan_index) - b'0');
        scan_index += 1;
    }
    if is_in_brace {
        if read_byte(scan_index) != b'}' {
            return None;
        }
        scan_index += 1;
    }
    Some((scan_index, group_number))
}

/// Writes a replacement string with its back references filled in.
fn expand_replacement(
    result_bytes: &mut Vec<u8>,
    replacement_bytes: &[u8],
    subject_bytes: &[u8],
    offset_items: &[usize],
    group_count: usize,
) {
    let mut walk_index = 0;
    let mut last_byte = 0u8;
    while walk_index < replacement_bytes.len() {
        let current_byte = replacement_bytes[walk_index];
        if current_byte == b'\\' || current_byte == b'$' {
            if last_byte == b'\\' {
                if let Some(previous_byte) = result_bytes.last_mut() {
                    *previous_byte = current_byte;
                }
                walk_index += 1;
                last_byte = 0;
                continue;
            }
            if let Some((next_index, group_number)) =
                parse_back_reference(replacement_bytes, walk_index)
            {
                if group_number < group_count && offset_items[group_number * 2] != UNSET_OFFSET {
                    result_bytes.extend_from_slice(
                        &subject_bytes
                            [offset_items[group_number * 2]..offset_items[group_number * 2 + 1]],
                    );
                }
                walk_index = next_index;
                continue;
            }
        }
        result_bytes.push(current_byte);
        walk_index += 1;
        last_byte = current_byte;
    }
}

/// What replaces each match: a string with back references, or a
/// callback's result.
enum ReplacementSource<'source> {
    Text(&'source [u8]),
    Callback(&'source PhpValue, i64),
}

/// Makes one match's replacement; `None` when the callback threw.
fn make_replacement(
    native_context: &mut dyn NativeContext,
    replacement_source: &ReplacementSource<'_>,
    match_session: &MatchSession,
    subject_bytes: &[u8],
    offset_items: &[usize],
    group_count: usize,
    result_bytes: &mut Vec<u8>,
) -> Result<(), NativeError> {
    match replacement_source {
        ReplacementSource::Text(replacement_bytes) => {
            expand_replacement(
                result_bytes,
                replacement_bytes,
                subject_bytes,
                offset_items,
                group_count,
            );
            Ok(())
        }
        ReplacementSource::Callback(callback_value, callback_flags) => {
            let compiled_pattern = &match_session.compiled_pattern;
            let match_group = MatchGroup {
                subject_bytes,
                offset_items,
                group_count,
                pair_count: compiled_pattern.capture_count as usize + 1,
                group_name_items: compiled_pattern.group_name_items.as_deref(),
                mark_bytes: match_session.read_mark(),
            };
            let match_array = populate_group_array(
                &match_group,
                CaptureMode::create_from_flags(*callback_flags),
            );
            let callback_result =
                native_context.call_value(callback_value, vec![PhpValue::Array(match_array)])?;
            let replacement_text = match callback_result {
                PhpValue::String(replacement_text) => replacement_text,
                other_value => native_context.convert_to_string(&other_value)?,
            };
            result_bytes.extend_from_slice(replacement_text.get_byte_slice());
            Ok(())
        }
    }
}

/// php-src's `php_pcre_replace_impl()` and `php_pcre_replace_func_impl()`:
/// the subject with up to `replace_limit` matches replaced, or `None` on
/// a match error.
fn replace_in_subject(
    native_context: &mut dyn NativeContext,
    compiled_pattern: Rc<CompiledPattern>,
    subject_bytes: &[u8],
    replacement_source: &ReplacementSource<'_>,
    mut replace_limit: usize,
    replace_count: &mut i64,
) -> Result<Option<Vec<u8>>, NativeError> {
    let pair_count = compiled_pattern.capture_count as usize + 1;
    write_error_code(native_context, PREG_NO_ERROR);
    let first_options = pick_first_options(&compiled_pattern);
    let mut match_session = MatchSession::create(native_context, compiled_pattern.clone());
    let subject_length = subject_bytes.len();
    let mut result_bytes: Option<Vec<u8>> = None;
    let mut search_offset = 0;
    let mut last_end_offset = 0;
    let mut match_result = match_session.run_match(subject_bytes, 0, first_options);
    loop {
        let mut piece_offset = last_end_offset;
        let mut is_finished = false;
        if match_result >= 0 && replace_limit > 0 {
            if match_result == 0 {
                report_too_many_substrings(native_context);
                match_result = pair_count as i32;
            }
            loop {
                let offset_items = match_session.read_offset_items();
                if offset_items[1] < offset_items[0] {
                    write_error_code(native_context, PREG_INTERNAL_ERROR);
                    return Ok(None);
                }
                *replace_count += 1;
                let output_bytes = result_bytes.get_or_insert_with(Vec::new);
                output_bytes.extend_from_slice(&subject_bytes[piece_offset..offset_items[0]]);
                let mut replacement_bytes = Vec::new();
                if let Err(native_error) = make_replacement(
                    native_context,
                    replacement_source,
                    &match_session,
                    subject_bytes,
                    &offset_items,
                    match_result as usize,
                    &mut replacement_bytes,
                ) {
                    write_error_code(native_context, PREG_INTERNAL_ERROR);
                    return Err(native_error);
                }
                result_bytes
                    .get_or_insert_with(Vec::new)
                    .extend_from_slice(&replacement_bytes);
                replace_limit -= 1;
                search_offset = offset_items[1];
                last_end_offset = offset_items[1];
                if search_offset == offset_items[0] {
                    match_result =
                        match_session.run_match(subject_bytes, search_offset, RETRY_EMPTY_OPTIONS);
                    piece_offset = search_offset;
                    if match_result >= 0 && replace_limit > 0 {
                        continue;
                    } else if match_result == PCRE2_ERROR_NOMATCH || replace_limit == 0 {
                        if search_offset < subject_length {
                            search_offset +=
                                compiled_pattern.measure_unit_length(subject_bytes, search_offset);
                        } else {
                            is_finished = true;
                        }
                    } else {
                        write_error_code(native_context, convert_match_error(match_result));
                        return Ok(None);
                    }
                }
                break;
            }
        } else if match_result == PCRE2_ERROR_NOMATCH || replace_limit == 0 {
            is_finished = true;
        } else {
            write_error_code(native_context, convert_match_error(match_result));
            return Ok(None);
        }
        if is_finished {
            let Some(mut output_bytes) = result_bytes else {
                return Ok(Some(subject_bytes.to_vec()));
            };
            output_bytes.extend_from_slice(&subject_bytes[last_end_offset..]);
            return Ok(Some(output_bytes));
        }
        match_result = match_session.run_match(subject_bytes, search_offset, PCRE2_NO_UTF_CHECK);
    }
}

/// Compiles and replaces; `None` when the pattern is bad or a match fails.
fn replace_with_pattern(
    native_context: &mut dyn NativeContext,
    regex_bytes: &[u8],
    subject_bytes: &[u8],
    replacement_source: &ReplacementSource<'_>,
    replace_limit: usize,
    replace_count: &mut i64,
) -> Result<Option<Vec<u8>>, NativeError> {
    let Some(compiled_pattern) = compile_pattern(native_context, regex_bytes) else {
        return Ok(None);
    };
    replace_in_subject(
        native_context,
        compiled_pattern,
        subject_bytes,
        replacement_source,
        replace_limit,
        replace_count,
    )
}

fn convert_limit(limit_value: i64) -> usize {
    if limit_value < 0 {
        usize::MAX
    } else {
        limit_value as usize
    }
}

/// The patterns of a replace call: one, or an array (each applied to the
/// previous result).
enum PatternSource {
    Single(PhpString),
    Multiple(PhpArray),
}

/// php-src's `php_replace_in_subject()` with a replacement string or array.
fn replace_text_in_subject(
    native_context: &mut dyn NativeContext,
    pattern_source: &PatternSource,
    replacement_value: &PhpValue,
    subject_text: PhpString,
    replace_limit: usize,
    replace_count: &mut i64,
) -> Result<Option<Vec<u8>>, NativeError> {
    match pattern_source {
        PatternSource::Single(regex_text) => {
            let PhpValue::String(replacement_text) = replacement_value else {
                return Ok(None);
            };
            let replacement_source = ReplacementSource::Text(replacement_text.get_byte_slice());
            replace_with_pattern(
                native_context,
                regex_text.get_byte_slice(),
                subject_text.get_byte_slice(),
                &replacement_source,
                replace_limit,
                replace_count,
            )
        }
        PatternSource::Multiple(regex_array) => {
            let mut current_subject = subject_text.get_byte_slice().to_vec();
            let replacement_items: Option<Vec<PhpValue>> = match replacement_value {
                PhpValue::Array(replacement_array) => Some(
                    replacement_array
                        .iterate_entry_items()
                        .map(|(_, entry_value)| entry_value.resolve_reference())
                        .collect(),
                ),
                _ => None,
            };
            for (regex_index, (_, regex_entry)) in regex_array.iterate_entry_items().enumerate() {
                let regex_text =
                    native_context.convert_to_string(&regex_entry.resolve_reference())?;
                let replacement_text = match (&replacement_items, replacement_value) {
                    (Some(replacement_items), _) => match replacement_items.get(regex_index) {
                        Some(replacement_entry) => {
                            native_context.convert_to_string(replacement_entry)?
                        }
                        None => PhpString::create_empty(),
                    },
                    (None, PhpValue::String(replacement_text)) => replacement_text.clone(),
                    (None, _) => PhpString::create_empty(),
                };
                let replacement_source = ReplacementSource::Text(replacement_text.get_byte_slice());
                match replace_with_pattern(
                    native_context,
                    regex_text.get_byte_slice(),
                    &current_subject,
                    &replacement_source,
                    replace_limit,
                    replace_count,
                )? {
                    Some(replaced_bytes) => current_subject = replaced_bytes,
                    None => return Ok(None),
                }
            }
            Ok(Some(current_subject))
        }
    }
}

fn read_pattern_source(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> PatternSource {
    match native_context.read_argument(parameter_index) {
        PhpValue::Array(regex_array) => PatternSource::Multiple(regex_array),
        PhpValue::String(regex_text) => PatternSource::Single(regex_text),
        _ => PatternSource::Single(PhpString::create_empty()),
    }
}

/// php-src's `_preg_replace_common()`.
fn run_replace_common(native_context: &mut dyn NativeContext, is_filter: bool) -> NativeResult {
    let pattern_source = read_pattern_source(native_context, 0);
    let replacement_value = native_context.read_argument(1);
    let subject_value = native_context.read_argument(2);
    let replace_limit = convert_limit(native_context.read_int_argument(3));
    if matches!(replacement_value, PhpValue::Array(_))
        && matches!(pattern_source, PatternSource::Single(_))
    {
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "pattern",
            "must be of type array when argument #2 ($replacement) is an array, string given",
        ));
    }
    let mut replace_count: i64 = 0;
    let return_value = match subject_value {
        PhpValue::Array(subject_array) => {
            let mut result_array = PhpArray::create_empty();
            for (subject_key, subject_entry) in subject_array.iterate_entry_items() {
                let previous_count = replace_count;
                let subject_text =
                    native_context.convert_to_string(&subject_entry.resolve_reference())?;
                let replaced_bytes = replace_text_in_subject(
                    native_context,
                    &pattern_source,
                    &replacement_value,
                    subject_text,
                    replace_limit,
                    &mut replace_count,
                )?;
                if let Some(replaced_bytes) = replaced_bytes
                    && (!is_filter || replace_count > previous_count)
                {
                    result_array.set_value(subject_key, make_string_value(&replaced_bytes));
                }
            }
            PhpValue::Array(result_array)
        }
        other_value => {
            let subject_text = native_context.convert_to_string(&other_value)?;
            match replace_text_in_subject(
                native_context,
                &pattern_source,
                &replacement_value,
                subject_text,
                replace_limit,
                &mut replace_count,
            )? {
                Some(replaced_bytes) if !is_filter || replace_count > 0 => {
                    make_string_value(&replaced_bytes)
                }
                _ => PhpValue::Null,
            }
        }
    };
    if native_context.is_argument_passed(4) {
        native_context.write_reference_argument(4, PhpValue::Int(replace_count));
    }
    Ok(return_value)
}

/// `preg_replace(array|string $pattern, array|string $replacement, array|string $subject, int $limit = -1, &$count = null): array|string|null`
fn run_preg_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    run_replace_common(native_context, false)
}

/// `preg_filter(...)`: like `preg_replace()`, keeping only subjects that
/// matched.
fn run_preg_filter(native_context: &mut dyn NativeContext) -> NativeResult {
    run_replace_common(native_context, true)
}

/// php-src's `php_replace_in_subject_func()`.
fn replace_callback_in_subject(
    native_context: &mut dyn NativeContext,
    pattern_source: &PatternSource,
    replacement_source: &ReplacementSource<'_>,
    subject_text: PhpString,
    replace_limit: usize,
    replace_count: &mut i64,
) -> Result<Option<Vec<u8>>, NativeError> {
    match pattern_source {
        PatternSource::Single(regex_text) => replace_with_pattern(
            native_context,
            regex_text.get_byte_slice(),
            subject_text.get_byte_slice(),
            replacement_source,
            replace_limit,
            replace_count,
        ),
        PatternSource::Multiple(regex_array) => {
            let mut current_subject = subject_text.get_byte_slice().to_vec();
            for (_, regex_entry) in regex_array.iterate_entry_items() {
                let regex_text =
                    native_context.convert_to_string(&regex_entry.resolve_reference())?;
                match replace_with_pattern(
                    native_context,
                    regex_text.get_byte_slice(),
                    &current_subject,
                    replacement_source,
                    replace_limit,
                    replace_count,
                )? {
                    Some(replaced_bytes) => current_subject = replaced_bytes,
                    None => return Ok(None),
                }
            }
            Ok(Some(current_subject))
        }
    }
}

/// php-src's `php_preg_replace_func_impl()`.
fn replace_callback_in_value(
    native_context: &mut dyn NativeContext,
    pattern_source: &PatternSource,
    replacement_source: &ReplacementSource<'_>,
    subject_value: &PhpValue,
    replace_limit: usize,
    replace_count: &mut i64,
) -> NativeResult {
    match subject_value {
        PhpValue::Array(subject_array) => {
            let mut result_array = PhpArray::create_empty();
            // After a callback throws, PHP still converts the remaining
            // subjects (with their warnings) but calls nothing.
            let mut pending_error: Option<NativeError> = None;
            for (subject_key, subject_entry) in subject_array.iterate_entry_items() {
                let subject_text =
                    match native_context.convert_to_string(&subject_entry.resolve_reference()) {
                        Ok(subject_text) => subject_text,
                        Err(native_error) => {
                            pending_error.get_or_insert(native_error);
                            break;
                        }
                    };
                if pending_error.is_some() {
                    continue;
                }
                match replace_callback_in_subject(
                    native_context,
                    pattern_source,
                    replacement_source,
                    subject_text,
                    replace_limit,
                    replace_count,
                ) {
                    Ok(Some(replaced_bytes)) => {
                        result_array.set_value(subject_key, make_string_value(&replaced_bytes))
                    }
                    Ok(None) => {}
                    Err(native_error) => pending_error = Some(native_error),
                }
            }
            match pending_error {
                Some(native_error) => Err(native_error),
                None => Ok(PhpValue::Array(result_array)),
            }
        }
        other_value => {
            let subject_text = native_context.convert_to_string(other_value)?;
            Ok(
                match replace_callback_in_subject(
                    native_context,
                    pattern_source,
                    replacement_source,
                    subject_text,
                    replace_limit,
                    replace_count,
                )? {
                    Some(replaced_bytes) => make_string_value(&replaced_bytes),
                    None => PhpValue::Null,
                },
            )
        }
    }
}

/// `preg_replace_callback(array|string $pattern, callable $callback, array|string $subject, int $limit = -1, &$count = null, int $flags = 0): array|string|null`
fn run_preg_replace_callback(native_context: &mut dyn NativeContext) -> NativeResult {
    let pattern_source = read_pattern_source(native_context, 0);
    let callback_value = native_context.read_argument(1);
    let subject_value = native_context.read_argument(2);
    let replace_limit = convert_limit(native_context.read_int_argument(3));
    let callback_flags = native_context.read_int_argument(5);
    let mut replace_count: i64 = 0;
    let replacement_source = ReplacementSource::Callback(&callback_value, callback_flags);
    let return_value = replace_callback_in_value(
        native_context,
        &pattern_source,
        &replacement_source,
        &subject_value,
        replace_limit,
        &mut replace_count,
    )?;
    if native_context.is_argument_passed(4) {
        native_context.write_reference_argument(4, PhpValue::Int(replace_count));
    }
    Ok(return_value)
}

/// `preg_replace_callback_array(array $pattern, array|string $subject, int $limit = -1, &$count = null, int $flags = 0): array|string|null`
fn run_preg_replace_callback_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let pattern_map = native_context.read_array_argument(0);
    let mut subject_value = native_context.read_argument(1);
    let replace_limit = convert_limit(native_context.read_int_argument(2));
    let callback_flags = native_context.read_int_argument(4);
    let mut replace_count: i64 = 0;
    for (pattern_key, callback_entry) in pattern_map.iterate_entry_items() {
        let ArrayKey::String(regex_text) = pattern_key else {
            return Err(NativeError::create_type_error(format!(
                "{}(): Argument #1 ($pattern) must contain only string patterns as keys",
                native_context.get_function_name()
            )));
        };
        let callback_value = callback_entry.resolve_reference();
        if !native_context.check_callable(&callback_value) {
            return Err(NativeError::create_type_error(format!(
                "{}(): Argument #1 ($pattern) must contain only valid callbacks",
                native_context.get_function_name()
            )));
        }
        let replacement_source = ReplacementSource::Callback(&callback_value, callback_flags);
        let pattern_source = PatternSource::Single(regex_text);
        subject_value = replace_callback_in_value(
            native_context,
            &pattern_source,
            &replacement_source,
            &subject_value,
            replace_limit,
            &mut replace_count,
        )?;
        if matches!(subject_value, PhpValue::Null) {
            return Ok(PhpValue::Null);
        }
    }
    if native_context.is_argument_passed(3) {
        native_context.write_reference_argument(3, PhpValue::Int(replace_count));
    }
    Ok(subject_value)
}

/// Adds one piece of a split: the text, or `[text, offset]`.
fn add_split_piece(
    result_array: &mut PhpArray,
    subject_bytes: &[u8],
    start_offset: usize,
    end_offset: usize,
    is_offset_capture: bool,
) {
    if is_offset_capture {
        add_offset_pair(
            result_array,
            subject_bytes,
            (start_offset, end_offset),
            None,
            false,
        );
    } else {
        add_array_item(
            result_array,
            make_string_value(&subject_bytes[start_offset..end_offset]),
        );
    }
}

/// `preg_split(string $pattern, string $subject, int $limit = -1, int $flags = 0): array|false`
fn run_preg_split(native_context: &mut dyn NativeContext) -> NativeResult {
    let regex_text = native_context.read_string_argument(0);
    let subject_text = native_context.read_string_argument(1);
    let mut split_limit = native_context.read_int_argument(2);
    let split_flags = native_context.read_int_argument(3);
    let Some(compiled_pattern) = compile_pattern(native_context, regex_text.get_byte_slice())
    else {
        return Ok(PhpValue::Bool(false));
    };
    let is_no_empty = split_flags & PREG_SPLIT_NO_EMPTY != 0;
    let is_delimiter_capture = split_flags & PREG_SPLIT_DELIM_CAPTURE != 0;
    let is_offset_capture = split_flags & PREG_SPLIT_OFFSET_CAPTURE != 0;
    let subject_bytes = subject_text.get_byte_slice();
    let subject_length = subject_bytes.len();
    let pair_count = compiled_pattern.capture_count as usize + 1;
    let mut result_array = PhpArray::create_empty();
    let mut last_match_offset = 0;
    write_error_code(native_context, PREG_NO_ERROR);
    if split_limit == 0 {
        split_limit = -1;
    }
    if split_limit == -1 || split_limit > 1 {
        let mut match_session = MatchSession::create(native_context, compiled_pattern.clone());
        let mut search_offset;
        let mut match_result =
            match_session.run_match(subject_bytes, 0, pick_first_options(&compiled_pattern));
        'search: loop {
            if match_result >= 0 {
                if match_result == 0 {
                    report_too_many_substrings(native_context);
                    match_result = pair_count as i32;
                }
                loop {
                    let offset_items = match_session.read_offset_items();
                    if offset_items[1] < offset_items[0] {
                        write_error_code(native_context, PREG_INTERNAL_ERROR);
                        break 'search;
                    }
                    if !is_no_empty || offset_items[0] != last_match_offset {
                        add_split_piece(
                            &mut result_array,
                            subject_bytes,
                            last_match_offset,
                            offset_items[0],
                            is_offset_capture,
                        );
                        if split_limit != -1 {
                            split_limit -= 1;
                        }
                    }
                    if is_delimiter_capture {
                        for group_index in 1..match_result as usize {
                            let (group_start, group_end) = (
                                offset_items[2 * group_index],
                                offset_items[2 * group_index + 1],
                            );
                            if !is_no_empty || group_start != group_end {
                                if group_start == UNSET_OFFSET {
                                    if is_offset_capture {
                                        add_offset_pair(
                                            &mut result_array,
                                            subject_bytes,
                                            (UNSET_OFFSET, UNSET_OFFSET),
                                            None,
                                            false,
                                        );
                                    } else {
                                        add_array_item(&mut result_array, make_string_value(b""));
                                    }
                                } else {
                                    add_split_piece(
                                        &mut result_array,
                                        subject_bytes,
                                        group_start,
                                        group_end,
                                        is_offset_capture,
                                    );
                                }
                            }
                        }
                    }
                    search_offset = offset_items[1];
                    last_match_offset = offset_items[1];
                    if search_offset == offset_items[0] {
                        if split_limit != -1 && split_limit <= 1 {
                            break 'search;
                        }
                        match_result = match_session.run_match(
                            subject_bytes,
                            search_offset,
                            RETRY_EMPTY_OPTIONS,
                        );
                        if match_result >= 0 {
                            continue;
                        } else if match_result == PCRE2_ERROR_NOMATCH {
                            if search_offset < subject_length {
                                search_offset += compiled_pattern
                                    .measure_unit_length(subject_bytes, search_offset);
                            } else {
                                break 'search;
                            }
                        } else {
                            write_error_code(native_context, convert_match_error(match_result));
                            break 'search;
                        }
                    }
                    break;
                }
            } else if match_result == PCRE2_ERROR_NOMATCH {
                break;
            } else {
                write_error_code(native_context, convert_match_error(match_result));
                break;
            }
            if split_limit != -1 && split_limit <= 1 {
                break;
            }
            match_result =
                match_session.run_match(subject_bytes, search_offset, PCRE2_NO_UTF_CHECK);
        }
        if read_error_code(native_context) != PREG_NO_ERROR {
            return Ok(PhpValue::Bool(false));
        }
    }
    if !is_no_empty || last_match_offset < subject_length {
        add_split_piece(
            &mut result_array,
            subject_bytes,
            last_match_offset,
            subject_length,
            is_offset_capture,
        );
    }
    Ok(PhpValue::Array(result_array))
}

/// `preg_quote(string $str, ?string $delimiter = null): string`
fn run_preg_quote(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let delimiter_byte = native_context
        .read_optional_string_argument(1)
        .map(|delimiter_text| {
            delimiter_text
                .get_byte_slice()
                .first()
                .copied()
                .unwrap_or(0)
        });
    let source_bytes = source_text.get_byte_slice();
    let mut quoted_bytes = Vec::with_capacity(source_bytes.len() * 2);
    for source_byte in source_bytes {
        match source_byte {
            b'.' | b'\\' | b'+' | b'*' | b'?' | b'[' | b'^' | b']' | b'$' | b'(' | b')' | b'{'
            | b'}' | b'=' | b'!' | b'>' | b'<' | b'|' | b':' | b'-' | b'#' => {
                quoted_bytes.push(b'\\');
                quoted_bytes.push(*source_byte);
            }
            0 => quoted_bytes.extend_from_slice(b"\\000"),
            other_byte => {
                if Some(*other_byte) == delimiter_byte {
                    quoted_bytes.push(b'\\');
                }
                quoted_bytes.push(*other_byte);
            }
        }
    }
    Ok(make_string_value(&quoted_bytes))
}

/// `preg_grep(string $pattern, array $array, int $flags = 0): array|false`
fn run_preg_grep(native_context: &mut dyn NativeContext) -> NativeResult {
    let regex_text = native_context.read_string_argument(0);
    let source_array = native_context.read_array_argument(1);
    let grep_flags = native_context.read_int_argument(2);
    let Some(compiled_pattern) = compile_pattern(native_context, regex_text.get_byte_slice())
    else {
        return Ok(PhpValue::Bool(false));
    };
    let is_inverted = grep_flags & PREG_GREP_INVERT != 0;
    let mut result_array = PhpArray::create_empty();
    write_error_code(native_context, PREG_NO_ERROR);
    let first_options = pick_first_options(&compiled_pattern);
    let mut match_session = MatchSession::create(native_context, compiled_pattern);
    for (entry_key, entry_value) in source_array.iterate_entry_items() {
        let entry_value = entry_value.resolve_reference();
        let subject_text = native_context.convert_to_string(&entry_value)?;
        let match_result = match_session.run_match(subject_text.get_byte_slice(), 0, first_options);
        if match_result >= 0 {
            if match_result == 0 {
                report_too_many_substrings(native_context);
            }
            if !is_inverted {
                result_array.set_value(entry_key, entry_value);
            }
        } else if match_result == PCRE2_ERROR_NOMATCH {
            if is_inverted {
                result_array.set_value(entry_key, entry_value);
            }
        } else {
            write_error_code(native_context, convert_match_error(match_result));
            break;
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `preg_last_error(): int`
fn run_preg_last_error(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_error_code(native_context)))
}

/// `preg_last_error_msg(): string`
fn run_preg_last_error_msg(native_context: &mut dyn NativeContext) -> NativeResult {
    let error_message = match read_error_code(native_context) {
        0 => "No error",
        1 => "Internal error",
        2 => "Backtrack limit exhausted",
        3 => "Recursion limit exhausted",
        4 => "Malformed UTF-8 characters, possibly incorrectly encoded",
        5 => "The offset did not correspond to the beginning of a valid UTF-8 code point",
        6 => "JIT stack limit exhausted",
        _ => "Unknown error",
    };
    Ok(PhpValue::from(error_message))
}
