//! mbstring's regular expressions, the `mb_ereg*()` functions, ported
//! from php-src's `ext/mbstring/php_mbregex.c` on Oniguruma (the bundled
//! `nphp_oniguruma_sys`): the pattern cache, the regex encoding (php-src's
//! `mbctype`, set by `mb_regex_encoding()` and the internal encoding
//! setting), the option letters and syntaxes, the search API's state
//! (`mb_ereg_search_init()` and friends) and the match limits of
//! `mbstring.regex_stack_limit` and `mbstring.regex_retry_limit`.

use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::rc::Rc;

use nphp_ext_api::ini_syntax::parse_quantity_with_error;
use nphp_ext_api::nphp_runtime::allocation_counter::{
    has_pending_limit_error, reserve_memory_room,
};
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult,
    PhpArray, PhpString, PhpValue, make_string_value,
};
use nphp_libmbfl_sys::{KnownEncoding, TextEncoding, check_text_encoding};
use nphp_oniguruma_sys::{
    CompiledRegex, MatchLimit, MatchRegion, ONIG_MISMATCH, ONIG_OPTION_EXTEND,
    ONIG_OPTION_FIND_LONGEST, ONIG_OPTION_FIND_NOT_EMPTY, ONIG_OPTION_IGNORECASE,
    ONIG_OPTION_MULTILINE, ONIG_OPTION_SINGLELINE, RegexEncoding, RegexSyntax, SubjectText,
    describe_error_code, get_library_version,
};

use crate::{
    INTERNAL_ENCODING_SETTING, OverriddenSetting, VALUE_ERROR_CLASS, make_c_text,
    make_message_text, read_default_charset, read_setting_text,
};

pub(crate) const REGEX_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("mb_regex_encoding", run_mb_regex_encoding),
    ("mb_ereg", run_mb_ereg),
    ("mb_eregi", run_mb_eregi),
    ("mb_ereg_replace", run_mb_ereg_replace),
    ("mb_eregi_replace", run_mb_eregi_replace),
    ("mb_ereg_replace_callback", run_mb_ereg_replace_callback),
    ("mb_split", run_mb_split),
    ("mb_ereg_match", run_mb_ereg_match),
    ("mb_ereg_search", run_mb_ereg_search),
    ("mb_ereg_search_pos", run_mb_ereg_search_pos),
    ("mb_ereg_search_regs", run_mb_ereg_search_regs),
    ("mb_ereg_search_init", run_mb_ereg_search_init),
    ("mb_ereg_search_getregs", run_mb_ereg_search_getregs),
    ("mb_ereg_search_getpos", run_mb_ereg_search_getpos),
    ("mb_ereg_search_setpos", run_mb_ereg_search_setpos),
    ("mb_regex_set_options", run_mb_regex_set_options),
];

/// The INI settings of the match limits.
pub(crate) const STACK_LIMIT_SETTING: &str = "mbstring.regex_stack_limit";
pub(crate) const RETRY_LIMIT_SETTING: &str = "mbstring.regex_retry_limit";

/// `MB_ONIGURUMA_VERSION`: the version of the Oniguruma nphp links, as
/// php-src's `MINIT` writes it.
pub(crate) fn add_regex_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    constant_items.push((
        "MB_ONIGURUMA_VERSION".to_string(),
        make_string_value(get_library_version().as_bytes()),
    ));
}

/// The regex state of the request (php-src's `zend_mb_regex_globals`).
#[derive(Default)]
pub(crate) struct RegexState {
    /// `MBREX(current_mbctype)` and `current_mbctype_mbfl_encoding`.
    current_charset: Option<RegexCharset>,
    /// The internal encoding setting (its write count and name) the
    /// current charset last followed: php-src's setting handler sets the
    /// regex encoding whenever the setting changes.
    setting_snapshot: Option<(u64, Vec<u8>)>,
    /// `MBREX(ht_rc)`: the compiled patterns, by pattern.
    pattern_cache_map: HashMap<Vec<u8>, Rc<CompiledRegex>>,
    /// `MBREX(search_str)`.
    search_subject: Option<Rc<SubjectText>>,
    /// `MBREX(search_pos)`.
    search_position: usize,
    /// `MBREX(search_re)`.
    search_regex: Option<Rc<CompiledRegex>>,
    /// `MBREX(search_regs)`.
    search_region: Option<MatchRegion>,
    /// `MBREX(regex_default_options)` and `regex_default_syntax`, once
    /// `mb_regex_set_options()` changed them.
    default_option: Option<RegexOption>,
}

/// php-src's `ONIG_OPTION_MULTILINE | ONIG_OPTION_SINGLELINE` and Ruby
/// syntax, the defaults of `_php_mb_regex_globals_ctor()`.
const DEFAULT_REGEX_OPTION: RegexOption = RegexOption {
    option_flags: ONIG_OPTION_MULTILINE | ONIG_OPTION_SINGLELINE,
    regex_syntax: RegexSyntax::RubySyntax,
};

/// php-src's `enc_name_map`: the names `mb_regex_encoding()` accepts for
/// each Oniguruma encoding, the first being the one it reports. KOI8 is
/// left out, as PHP leaves it out for the Oniguruma releases that lack it
/// (`PHP_ONIG_BAD_KOI8_ENTRY`).
const ENCODING_NAME_ITEMS: &[(&[&str], RegexEncoding)] = &[
    (
        &["EUC-JP", "EUCJP", "X-EUC-JP", "UJIS", "EUCJP", "EUCJP-WIN"],
        RegexEncoding::EucJp,
    ),
    (&["UTF-8", "UTF8"], RegexEncoding::Utf8),
    (&["UTF-16", "UTF-16BE"], RegexEncoding::Utf16Be),
    (&["UTF-16LE"], RegexEncoding::Utf16Le),
    (&["UCS-4", "UTF-32", "UTF-32BE"], RegexEncoding::Utf32Be),
    (&["UCS-4LE", "UTF-32LE"], RegexEncoding::Utf32Le),
    (
        &[
            "SJIS",
            "CP932",
            "MS932",
            "SHIFT_JIS",
            "SJIS-WIN",
            "WINDOWS-31J",
        ],
        RegexEncoding::ShiftJis,
    ),
    (
        &["BIG5", "BIG-5", "BIGFIVE", "CN-BIG5", "BIG-FIVE"],
        RegexEncoding::BigFive,
    ),
    (
        &["EUC-CN", "EUCCN", "EUC_CN", "GB-2312", "GB2312"],
        RegexEncoding::EucCn,
    ),
    (&["EUC-TW", "EUCTW", "EUC_TW"], RegexEncoding::EucTw),
    (&["EUC-KR", "EUCKR", "EUC_KR"], RegexEncoding::EucKr),
    (&["KOI8R", "KOI8-R", "KOI-8R"], RegexEncoding::Koi8R),
    (&["ISO-8859-1", "ISO8859-1"], RegexEncoding::Iso8859_1),
    (&["ISO-8859-2", "ISO8859-2"], RegexEncoding::Iso8859_2),
    (&["ISO-8859-3", "ISO8859-3"], RegexEncoding::Iso8859_3),
    (&["ISO-8859-4", "ISO8859-4"], RegexEncoding::Iso8859_4),
    (&["ISO-8859-5", "ISO8859-5"], RegexEncoding::Iso8859_5),
    (&["ISO-8859-6", "ISO8859-6"], RegexEncoding::Iso8859_6),
    (&["ISO-8859-7", "ISO8859-7"], RegexEncoding::Iso8859_7),
    (&["ISO-8859-8", "ISO8859-8"], RegexEncoding::Iso8859_8),
    (&["ISO-8859-9", "ISO8859-9"], RegexEncoding::Iso8859_9),
    (&["ISO-8859-10", "ISO8859-10"], RegexEncoding::Iso8859_10),
    (&["ISO-8859-11", "ISO8859-11"], RegexEncoding::Iso8859_11),
    (&["ISO-8859-13", "ISO8859-13"], RegexEncoding::Iso8859_13),
    (&["ISO-8859-14", "ISO8859-14"], RegexEncoding::Iso8859_14),
    (&["ISO-8859-15", "ISO8859-15"], RegexEncoding::Iso8859_15),
    (&["ISO-8859-16", "ISO8859-16"], RegexEncoding::Iso8859_16),
    (
        &["ASCII", "US-ASCII", "US_ASCII", "ISO646"],
        RegexEncoding::UsAscii,
    ),
];

/// The regex encoding: Oniguruma's, and libmbfl's for the checks.
#[derive(Clone, Copy)]
struct RegexCharset {
    regex_encoding: RegexEncoding,
    text_encoding: TextEncoding,
}

/// Option flags and a syntax.
#[derive(Clone, Copy)]
struct RegexOption {
    option_flags: u32,
    regex_syntax: RegexSyntax,
}

/// What `_php_mb_regex_init_options()` read from an option string: the
/// flags, the syntax (set even when a later letter is invalid), and the
/// letter it refused.
struct ParsedOption {
    option_flags: u32,
    regex_syntax: RegexSyntax,
    invalid_letter: Option<u8>,
}

/// What the `mb_ereg_search*()` functions return.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchMode {
    FoundFlag,
    PositionPair,
    GroupArray,
}

/// `mb_regex_encoding(?string $encoding = null): string|bool`
fn run_mb_regex_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let current_charset = find_regex_charset(native_context);
    let Some(encoding_name) = native_context.read_optional_string_argument(0) else {
        return Ok(make_string_value(
            find_charset_name(current_charset.regex_encoding).as_bytes(),
        ));
    };
    let name_bytes = make_c_text(encoding_name.get_byte_slice());
    let Some(new_charset) = resolve_regex_charset(&name_bytes) else {
        return Err(native_context.create_argument_error(
            VALUE_ERROR_CLASS,
            1,
            "encoding",
            &format!(
                "must be a valid encoding, \"{}\" given",
                make_message_text(&name_bytes)
            ),
        ));
    };
    get_regex_state(native_context).current_charset = Some(new_charset);
    Ok(PhpValue::Bool(true))
}

/// `mb_ereg(string $pattern, string $string, &$matches = null): bool`
fn run_mb_ereg(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_match(native_context, false)
}

/// `mb_eregi(string $pattern, string $string, &$matches = null): bool`
fn run_mb_eregi(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_match(native_context, true)
}

/// `mb_ereg_replace(string $pattern, string $replacement, string $string, ?string $options = null): string|false|null`
fn run_mb_ereg_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_replace(native_context, 0, false)
}

/// `mb_eregi_replace(string $pattern, string $replacement, string $string, ?string $options = null): string|false|null`
fn run_mb_eregi_replace(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_replace(native_context, ONIG_OPTION_IGNORECASE, false)
}

/// `mb_ereg_replace_callback(string $pattern, callable $callback, string $string, ?string $options = null): string|false|null`
fn run_mb_ereg_replace_callback(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_replace(native_context, 0, true)
}

/// `mb_split(string $pattern, string $string, int $limit = -1): array|false`
fn run_mb_split(native_context: &mut dyn NativeContext) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let subject_string = native_context.read_string_argument(1);
    // php-src keeps the limit in an unsigned long, so -1 means no limit.
    let mut remaining_count = (native_context.read_int_argument(2) as u64).saturating_sub(1);
    let current_charset = find_regex_charset(native_context);
    let subject_bytes = subject_string.get_byte_slice();
    if !check_text_encoding(subject_bytes, current_charset.text_encoding) {
        return Ok(PhpValue::Bool(false));
    }
    let default_option = find_default_option(native_context);
    let Some(compiled_regex) = compile_regex_pattern(
        native_context,
        pattern_text.get_byte_slice(),
        default_option,
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    let subject_text = SubjectText::create_subject(subject_bytes);
    let subject_length = subject_bytes.len();
    let mut piece_array = PhpArray::create_empty();
    let mut chunk_start = 0usize;
    let mut search_position = 0usize;
    let mut search_result = 0;
    let mut match_region = MatchRegion::create_region();
    while remaining_count != 0 && search_position < subject_length {
        let match_limit = find_search_limit(native_context);
        search_result = compiled_regex.search_text(
            &subject_text,
            search_position,
            match_limit,
            &mut match_region,
        );
        if search_result < 0 {
            break;
        }
        let (match_start, match_end) = read_group_offsets(&match_region, 0);
        if search_position < match_end {
            if match_start < subject_length && match_start >= chunk_start {
                push_array_value(
                    &mut piece_array,
                    make_string_value(&subject_bytes[chunk_start..match_start]),
                );
                remaining_count = remaining_count.wrapping_sub(1);
                if has_pending_limit_error() {
                    return Err(NativeError::create_limit_error());
                }
            } else {
                search_result = -2;
                break;
            }
            chunk_start = match_end;
            search_position = match_end;
        } else {
            search_position += 1;
        }
    }
    if search_result <= -2 {
        native_context.report_warning(&format!(
            "mbregex search failure in mbsplit(): {}",
            describe_error_code(search_result)
        ));
        return Ok(PhpValue::Bool(false));
    }
    let last_piece = subject_bytes.get(chunk_start..).unwrap_or_default();
    push_array_value(&mut piece_array, make_string_value(last_piece));
    Ok(PhpValue::Array(piece_array))
}

/// `mb_ereg_match(string $pattern, string $string, ?string $options = null): bool`
fn run_mb_ereg_match(native_context: &mut dyn NativeContext) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let subject_string = native_context.read_string_argument(1);
    let regex_option = match native_context.read_optional_string_argument(2) {
        Some(option_text) => {
            let parsed_option = parse_option_text(option_text.get_byte_slice());
            if let Some(invalid_letter) = parsed_option.invalid_letter {
                return Err(create_option_error(invalid_letter));
            }
            RegexOption {
                option_flags: parsed_option.option_flags,
                regex_syntax: parsed_option.regex_syntax,
            }
        }
        None => find_default_option(native_context),
    };
    let current_charset = find_regex_charset(native_context);
    if !check_text_encoding(
        subject_string.get_byte_slice(),
        current_charset.text_encoding,
    ) {
        return Ok(PhpValue::Bool(false));
    }
    let Some(compiled_regex) =
        compile_regex_pattern(native_context, pattern_text.get_byte_slice(), regex_option)
    else {
        return Ok(PhpValue::Bool(false));
    };
    // php-src's mb_ereg_match() sets only limits within (0, UINT_MAX).
    let match_limit = MatchLimit {
        stack_limit: read_limit_setting(native_context, STACK_LIMIT_SETTING)
            .filter(|stack_limit| *stack_limit > 0 && *stack_limit < u32::MAX),
        retry_limit: read_limit_setting(native_context, RETRY_LIMIT_SETTING)
            .filter(|retry_limit| *retry_limit > 0 && *retry_limit < u32::MAX),
    };
    let subject_text = SubjectText::create_subject(subject_string.get_byte_slice());
    Ok(PhpValue::Bool(
        compiled_regex.match_text(&subject_text, match_limit) >= 0,
    ))
}

/// `mb_ereg_search(?string $pattern = null, ?string $options = null): bool`
fn run_mb_ereg_search(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_search(native_context, SearchMode::FoundFlag)
}

/// `mb_ereg_search_pos(?string $pattern = null, ?string $options = null): array|false`
fn run_mb_ereg_search_pos(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_search(native_context, SearchMode::PositionPair)
}

/// `mb_ereg_search_regs(?string $pattern = null, ?string $options = null): array|false`
fn run_mb_ereg_search_regs(native_context: &mut dyn NativeContext) -> NativeResult {
    run_regex_search(native_context, SearchMode::GroupArray)
}

/// `mb_ereg_search_init(string $string, ?string $pattern = null, ?string $options = null): bool`
fn run_mb_ereg_search_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let subject_string = native_context.read_string_argument(0);
    let pattern_text = native_context.read_optional_string_argument(1);
    let option_text = native_context.read_optional_string_argument(2);
    if pattern_text
        .as_ref()
        .is_some_and(|pattern_text| pattern_text.is_empty())
    {
        return Err(native_context.create_argument_error(
            VALUE_ERROR_CLASS,
            2,
            "pattern",
            "must not be empty",
        ));
    }
    // php-src ignores the result of the option parsing here: an invalid
    // letter throws, yet the function carries on.
    let (regex_option, option_error) = read_search_option(native_context, option_text.as_ref());
    if let Some(pattern_text) = pattern_text {
        let compiled_regex =
            compile_regex_pattern(native_context, pattern_text.get_byte_slice(), regex_option);
        let is_compiled = compiled_regex.is_some();
        get_regex_state(native_context).search_regex = compiled_regex;
        if !is_compiled {
            return finish_with_error(option_error, PhpValue::Bool(false));
        }
    }
    let current_charset = find_regex_charset(native_context);
    let subject_bytes = subject_string.get_byte_slice();
    let is_valid = check_text_encoding(subject_bytes, current_charset.text_encoding);
    let regex_state = get_regex_state(native_context);
    regex_state.search_subject = Some(Rc::new(SubjectText::create_subject(subject_bytes)));
    regex_state.search_position = if is_valid { 0 } else { subject_bytes.len() };
    regex_state.search_region = None;
    finish_with_error(option_error, PhpValue::Bool(is_valid))
}

/// `mb_ereg_search_getregs(): array|false`
fn run_mb_ereg_search_getregs(native_context: &mut dyn NativeContext) -> NativeResult {
    let regex_state = get_regex_state(native_context);
    let (Some(match_region), Some(search_subject)) =
        (&regex_state.search_region, &regex_state.search_subject)
    else {
        return Ok(PhpValue::Bool(false));
    };
    let subject_bytes = search_subject.get_text_bytes();
    let mut group_array = make_group_array(match_region, subject_bytes, true);
    if let Some(search_regex) = &regex_state.search_regex {
        add_group_names(search_regex, match_region, subject_bytes, &mut group_array);
    }
    Ok(PhpValue::Array(group_array))
}

/// `mb_ereg_search_getpos(): int`
fn run_mb_ereg_search_getpos(native_context: &mut dyn NativeContext) -> NativeResult {
    let search_position = get_regex_state(native_context).search_position;
    Ok(PhpValue::Int(
        i64::try_from(search_position).unwrap_or(i64::MAX),
    ))
}

/// `mb_ereg_search_setpos(int $offset): bool`
fn run_mb_ereg_search_setpos(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut search_offset = native_context.read_int_argument(0);
    let subject_length = get_regex_state(native_context)
        .search_subject
        .as_ref()
        .map(|search_subject| search_subject.get_text_bytes().len() as i64);
    if search_offset < 0
        && let Some(subject_length) = subject_length
    {
        search_offset += subject_length;
    }
    if search_offset < 0
        || subject_length.is_some_and(|subject_length| search_offset > subject_length)
    {
        return Err(native_context.create_argument_error(
            VALUE_ERROR_CLASS,
            1,
            "offset",
            "is out of range",
        ));
    }
    get_regex_state(native_context).search_position =
        usize::try_from(search_offset).unwrap_or(usize::MAX);
    Ok(PhpValue::Bool(true))
}

/// `mb_regex_set_options(?string $options = null): string`: the options
/// before the change.
fn run_mb_regex_set_options(native_context: &mut dyn NativeContext) -> NativeResult {
    let previous_option = find_default_option(native_context);
    if let Some(option_text) = native_context.read_optional_string_argument(0) {
        let parsed_option = parse_option_text(option_text.get_byte_slice());
        if let Some(invalid_letter) = parsed_option.invalid_letter {
            return Err(create_option_error(invalid_letter));
        }
        get_regex_state(native_context).default_option = Some(RegexOption {
            option_flags: parsed_option.option_flags,
            regex_syntax: parsed_option.regex_syntax,
        });
    }
    Ok(make_string_value(
        describe_option_text(previous_option).as_bytes(),
    ))
}

/// php-src's `_php_mb_regex_ereg_exec()`.
fn run_regex_match(
    native_context: &mut dyn NativeContext,
    is_case_insensitive: bool,
) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let subject_string = native_context.read_string_argument(1);
    if pattern_text.is_empty() {
        return Err(native_context.create_argument_error(
            VALUE_ERROR_CLASS,
            1,
            "pattern",
            "must not be empty",
        ));
    }
    let has_match_array = native_context.is_argument_passed(2);
    if has_match_array {
        native_context.write_reference_argument(2, PhpValue::Array(PhpArray::create_empty()));
    }
    let current_charset = find_regex_charset(native_context);
    let subject_bytes = subject_string.get_byte_slice();
    if !check_text_encoding(subject_bytes, current_charset.text_encoding) {
        return Ok(PhpValue::Bool(false));
    }
    let mut regex_option = find_default_option(native_context);
    if is_case_insensitive {
        regex_option.option_flags |= ONIG_OPTION_IGNORECASE;
    }
    let Some(compiled_regex) =
        compile_regex_pattern(native_context, pattern_text.get_byte_slice(), regex_option)
    else {
        return Ok(PhpValue::Bool(false));
    };
    let subject_text = SubjectText::create_subject(subject_bytes);
    let mut match_region = MatchRegion::create_region();
    let match_limit = find_search_limit(native_context);
    if compiled_regex.search_text(&subject_text, 0, match_limit, &mut match_region) < 0 {
        return Ok(PhpValue::Bool(false));
    }
    if has_match_array {
        let mut group_array = make_group_array(&match_region, subject_bytes, false);
        add_group_names(
            &compiled_regex,
            &match_region,
            subject_bytes,
            &mut group_array,
        );
        native_context.write_reference_argument(2, PhpValue::Array(group_array));
    }
    Ok(PhpValue::Bool(true))
}

/// php-src's `_php_mb_regex_ereg_replace_exec()`.
fn run_regex_replace(
    native_context: &mut dyn NativeContext,
    base_flags: u32,
    is_callable: bool,
) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let replacement_value = native_context.read_argument(1);
    let subject_string = native_context.read_string_argument(2);
    let option_text = native_context.read_optional_string_argument(3);
    let current_charset = find_regex_charset(native_context);
    let subject_bytes = subject_string.get_byte_slice();
    if !check_text_encoding(subject_bytes, current_charset.text_encoding) {
        return Ok(PhpValue::Null);
    }
    let regex_option = match option_text {
        Some(option_text) => {
            let parsed_option = parse_option_text(option_text.get_byte_slice());
            if let Some(invalid_letter) = parsed_option.invalid_letter {
                return Err(create_option_error(invalid_letter));
            }
            RegexOption {
                option_flags: base_flags | parsed_option.option_flags,
                regex_syntax: parsed_option.regex_syntax,
            }
        }
        None => {
            let default_option = find_default_option(native_context);
            RegexOption {
                option_flags: base_flags | default_option.option_flags,
                regex_syntax: default_option.regex_syntax,
            }
        }
    };
    let Some(compiled_regex) =
        compile_regex_pattern(native_context, pattern_text.get_byte_slice(), regex_option)
    else {
        return Ok(PhpValue::Bool(false));
    };
    let replacement_text = if is_callable {
        PhpString::create_empty()
    } else {
        native_context.read_string_argument(1)
    };
    let subject_text = SubjectText::create_subject(subject_bytes);
    let subject_length = subject_bytes.len();
    let mut output_bytes = Vec::new();
    let mut piece_bytes = Vec::new();
    let mut search_position = 0usize;
    let mut match_region = MatchRegion::create_region();
    loop {
        let match_limit = find_search_limit(native_context);
        let search_result = compiled_regex.search_text(
            &subject_text,
            search_position,
            match_limit,
            &mut match_region,
        );
        if search_result <= -2 {
            native_context.report_warning(&format!(
                "mbregex search failure in php_mbereg_replace_exec(): {}",
                describe_error_code(search_result)
            ));
            return Ok(PhpValue::Bool(false));
        }
        if search_result < 0 {
            if let Some(rest_bytes) = subject_bytes.get(search_position..) {
                append_output_bytes(&mut output_bytes, rest_bytes)?;
            }
            break;
        }
        let (match_start, match_end) = read_group_offsets(&match_region, 0);
        if let Some(gap_bytes) = subject_bytes.get(search_position..match_start) {
            append_output_bytes(&mut output_bytes, gap_bytes)?;
        }
        if is_callable {
            let mut group_array = PhpArray::create_empty();
            for group_index in 0..match_region.count_groups() {
                let (group_start, group_end) = read_group_offsets(&match_region, group_index);
                let group_bytes = subject_bytes
                    .get(group_start..group_end)
                    .unwrap_or_default();
                push_array_value(&mut group_array, make_string_value(group_bytes));
            }
            add_group_names(
                &compiled_regex,
                &match_region,
                subject_bytes,
                &mut group_array,
            );
            let callback_result = native_context
                .call_value(&replacement_value, vec![PhpValue::Array(group_array)])?;
            let callback_text = native_context.convert_to_string(&callback_result)?;
            append_output_bytes(&mut output_bytes, callback_text.get_byte_slice())?;
        } else {
            piece_bytes.clear();
            substitute_replacement(
                &mut piece_bytes,
                subject_bytes,
                replacement_text.get_byte_slice(),
                &compiled_regex,
                &match_region,
                current_charset.text_encoding,
            );
            append_output_bytes(&mut output_bytes, &piece_bytes)?;
        }
        if search_position < match_end {
            search_position = match_end;
        } else {
            if search_position < subject_length {
                append_output_bytes(
                    &mut output_bytes,
                    &subject_bytes[search_position..=search_position],
                )?;
            }
            search_position += 1;
        }
    }
    Ok(make_string_value(&output_bytes))
}

/// php-src's `_php_mb_regex_ereg_search_exec()`.
fn run_regex_search(
    native_context: &mut dyn NativeContext,
    search_mode: SearchMode,
) -> NativeResult {
    let pattern_text = native_context.read_optional_string_argument(0);
    let option_text = native_context.read_optional_string_argument(1);
    // As in search_init(), an invalid option letter throws once the
    // function is done.
    let (regex_option, option_error) = read_search_option(native_context, option_text.as_ref());
    get_regex_state(native_context).search_region = None;
    if let Some(pattern_text) = pattern_text {
        let compiled_regex =
            compile_regex_pattern(native_context, pattern_text.get_byte_slice(), regex_option);
        let is_compiled = compiled_regex.is_some();
        get_regex_state(native_context).search_regex = compiled_regex;
        if !is_compiled {
            return finish_with_error(option_error, PhpValue::Bool(false));
        }
    }
    let regex_state = get_regex_state(native_context);
    let search_position = regex_state.search_position;
    let search_subject = regex_state.search_subject.clone();
    let Some(search_regex) = regex_state.search_regex.clone() else {
        return Err(NativeError::create_throw(
            "Error",
            "No pattern was provided",
        ));
    };
    let Some(search_subject) = search_subject else {
        return Err(NativeError::create_throw("Error", "No string was provided"));
    };
    let subject_bytes = search_subject.get_text_bytes();
    let mut match_region = MatchRegion::create_region();
    let match_limit = find_search_limit(native_context);
    let search_result = search_regex.search_text(
        &search_subject,
        search_position,
        match_limit,
        &mut match_region,
    );
    let search_value = if search_result == ONIG_MISMATCH {
        get_regex_state(native_context).search_position = subject_bytes.len();
        PhpValue::Bool(false)
    } else if search_result <= -2 {
        native_context.report_warning(&format!(
            "mbregex search failure in mbregex_search(): {}",
            describe_error_code(search_result)
        ));
        PhpValue::Bool(false)
    } else {
        let search_value = match search_mode {
            SearchMode::PositionPair => {
                let (match_start, match_end) = match_region.get_group_span(0);
                PhpValue::Array(PhpArray::create_list(vec![
                    PhpValue::Int(i64::from(match_start)),
                    PhpValue::Int(i64::from(match_end) - i64::from(match_start)),
                ]))
            }
            SearchMode::GroupArray => {
                let mut group_array = make_group_array(&match_region, subject_bytes, true);
                add_group_names(
                    &search_regex,
                    &match_region,
                    subject_bytes,
                    &mut group_array,
                );
                PhpValue::Array(group_array)
            }
            SearchMode::FoundFlag => PhpValue::Bool(true),
        };
        let (_, match_end) = read_group_offsets(&match_region, 0);
        get_regex_state(native_context).search_position = if search_position <= match_end {
            match_end
        } else {
            search_position + 1
        };
        search_value
    };
    if search_result >= 0 {
        get_regex_state(native_context).search_region = Some(match_region);
    }
    finish_with_error(option_error, search_value)
}

/// The options of a search function: the parsed string (and the error of
/// an invalid letter, which php-src throws but doesn't stop at: the flags
/// stay 0 and the syntax is what was read before it), or the defaults.
fn read_search_option(
    native_context: &mut dyn NativeContext,
    option_text: Option<&PhpString>,
) -> (RegexOption, Option<NativeError>) {
    let Some(option_text) = option_text else {
        return (find_default_option(native_context), None);
    };
    let parsed_option = parse_option_text(option_text.get_byte_slice());
    match parsed_option.invalid_letter {
        Some(invalid_letter) => (
            RegexOption {
                option_flags: 0,
                regex_syntax: parsed_option.regex_syntax,
            },
            Some(create_option_error(invalid_letter)),
        ),
        None => (
            RegexOption {
                option_flags: parsed_option.option_flags,
                regex_syntax: parsed_option.regex_syntax,
            },
            None,
        ),
    }
}

/// The function's value, or the error it left pending.
fn finish_with_error(pending_error: Option<NativeError>, return_value: PhpValue) -> NativeResult {
    match pending_error {
        Some(pending_error) => Err(pending_error),
        None => Ok(return_value),
    }
}

fn get_regex_state(native_context: &mut dyn NativeContext) -> &mut RegexState {
    native_context
        .get_extension_state()
        .get_state::<RegexState>()
}

/// `MBREX(regex_default_options)` and `regex_default_syntax`.
fn find_default_option(native_context: &mut dyn NativeContext) -> RegexOption {
    get_regex_state(native_context)
        .default_option
        .unwrap_or(DEFAULT_REGEX_OPTION)
}

/// The current regex encoding. php-src's internal encoding setting sets
/// it (`_php_mb_ini_mbstring_internal_encoding_set()` calls
/// `php_mb_regex_set_mbctype()`, which keeps the encoding when the name
/// isn't one of the regex names), and `mb_regex_encoding()` changes it.
fn find_regex_charset(native_context: &mut dyn NativeContext) -> RegexCharset {
    let setting_text = read_setting_text(native_context, INTERNAL_ENCODING_SETTING);
    let encoding_name = if setting_text.is_empty() {
        read_default_charset(native_context, "internal_encoding")
    } else {
        make_c_text(setting_text.get_byte_slice())
    };
    let setting_snapshot = (
        OverriddenSetting::InternalEncoding.read_write_count(),
        encoding_name,
    );
    let regex_state = get_regex_state(native_context);
    if regex_state.setting_snapshot.as_ref() != Some(&setting_snapshot) {
        if let Some(setting_charset) = resolve_regex_charset(&setting_snapshot.1) {
            regex_state.current_charset = Some(setting_charset);
        }
        regex_state.setting_snapshot = Some(setting_snapshot);
    }
    regex_state.current_charset.unwrap_or(RegexCharset {
        regex_encoding: RegexEncoding::Utf8,
        text_encoding: TextEncoding::get_known(KnownEncoding::Utf8),
    })
}

/// php-src's `php_mb_regex_set_mbctype()`: the encoding for a name both
/// Oniguruma's map and libmbfl know.
fn resolve_regex_charset(encoding_name: &[u8]) -> Option<RegexCharset> {
    if encoding_name.is_empty() {
        return None;
    }
    let regex_encoding = ENCODING_NAME_ITEMS
        .iter()
        .find(|(name_items, _)| {
            name_items
                .iter()
                .any(|name_item| name_item.as_bytes().eq_ignore_ascii_case(encoding_name))
        })
        .map(|(_, regex_encoding)| *regex_encoding)?;
    let text_encoding = TextEncoding::find_by_name(encoding_name)?;
    Some(RegexCharset {
        regex_encoding,
        text_encoding,
    })
}

/// php-src's `_php_mb_regex_mbctype2name()`: the first name of the
/// encoding's entry.
fn find_charset_name(regex_encoding: RegexEncoding) -> &'static str {
    ENCODING_NAME_ITEMS
        .iter()
        .find(|(_, entry_encoding)| *entry_encoding == regex_encoding)
        .map_or("", |(name_items, _)| name_items[0])
}

/// php-src's `php_mbregex_compile_pattern()`: the pattern from the cache,
/// or compiled (and cached), with php-src's warnings when it isn't valid.
fn compile_regex_pattern(
    native_context: &mut dyn NativeContext,
    pattern_bytes: &[u8],
    regex_option: RegexOption,
) -> Option<Rc<CompiledRegex>> {
    let current_charset = find_regex_charset(native_context);
    if !check_text_encoding(pattern_bytes, current_charset.text_encoding) {
        native_context.report_warning(&format!(
            "Pattern is not valid under {} encoding",
            find_charset_name(current_charset.regex_encoding)
        ));
        return None;
    }
    let cached_regex = get_regex_state(native_context)
        .pattern_cache_map
        .get(pattern_bytes)
        .cloned();
    if let Some(cached_regex) = &cached_regex
        && cached_regex.is_compiled_with(
            regex_option.option_flags,
            current_charset.regex_encoding,
            regex_option.regex_syntax,
        )
    {
        return Some(cached_regex.clone());
    }
    let compiled_regex = match CompiledRegex::compile_pattern(
        pattern_bytes,
        regex_option.option_flags,
        current_charset.regex_encoding,
        regex_option.regex_syntax,
    ) {
        Ok(compiled_regex) => Rc::new(compiled_regex),
        Err(error_message) => {
            native_context.report_warning(&format!("mbregex compile err: {error_message}"));
            return None;
        }
    };
    let regex_state = get_regex_state(native_context);
    // php-src frees the replaced pattern; when it was the search API's
    // (or there was neither, as php-src compares two null pointers), the
    // search pattern and its groups are dropped (bug #72399).
    let is_search_regex = match (&cached_regex, &regex_state.search_regex) {
        (None, None) => true,
        (Some(cached_regex), Some(search_regex)) => Rc::ptr_eq(cached_regex, search_regex),
        _ => false,
    };
    if is_search_regex {
        regex_state.search_regex = None;
        regex_state.search_region = None;
    }
    regex_state
        .pattern_cache_map
        .insert(pattern_bytes.to_vec(), compiled_regex.clone());
    Some(compiled_regex)
}

/// php-src's `_php_mb_regex_init_options()`.
fn parse_option_text(option_bytes: &[u8]) -> ParsedOption {
    let mut parsed_option = ParsedOption {
        option_flags: 0,
        regex_syntax: RegexSyntax::RubySyntax,
        invalid_letter: None,
    };
    for option_letter in option_bytes {
        match option_letter {
            b'i' => parsed_option.option_flags |= ONIG_OPTION_IGNORECASE,
            b'x' => parsed_option.option_flags |= ONIG_OPTION_EXTEND,
            b'm' => parsed_option.option_flags |= ONIG_OPTION_MULTILINE,
            b's' => parsed_option.option_flags |= ONIG_OPTION_SINGLELINE,
            b'p' => {
                parsed_option.option_flags |= ONIG_OPTION_MULTILINE | ONIG_OPTION_SINGLELINE;
            }
            b'l' => parsed_option.option_flags |= ONIG_OPTION_FIND_LONGEST,
            b'n' => parsed_option.option_flags |= ONIG_OPTION_FIND_NOT_EMPTY,
            b'j' => parsed_option.regex_syntax = RegexSyntax::JavaSyntax,
            b'u' => parsed_option.regex_syntax = RegexSyntax::GnuRegex,
            b'g' => parsed_option.regex_syntax = RegexSyntax::GrepSyntax,
            b'c' => parsed_option.regex_syntax = RegexSyntax::EmacsSyntax,
            b'r' => parsed_option.regex_syntax = RegexSyntax::RubySyntax,
            b'z' => parsed_option.regex_syntax = RegexSyntax::PerlSyntax,
            b'b' => parsed_option.regex_syntax = RegexSyntax::PosixBasic,
            b'd' => parsed_option.regex_syntax = RegexSyntax::PosixExtended,
            other_letter => {
                parsed_option.invalid_letter = Some(*other_letter);
                parsed_option.option_flags = 0;
                return parsed_option;
            }
        }
    }
    parsed_option
}

/// The `ValueError` of an unknown option letter.
fn create_option_error(invalid_letter: u8) -> NativeError {
    let letter_text = if invalid_letter.is_ascii() {
        char::from(invalid_letter).to_string()
    } else {
        String::from_utf8_lossy(&[invalid_letter]).into_owned()
    };
    NativeError::create_throw(
        VALUE_ERROR_CLASS,
        format!("Option \"{letter_text}\" is not supported"),
    )
}

/// php-src's `_php_mb_regex_get_option_string()`.
fn describe_option_text(regex_option: RegexOption) -> String {
    let option_flags = regex_option.option_flags;
    let mut option_text = String::new();
    if option_flags & ONIG_OPTION_IGNORECASE != 0 {
        option_text.push('i');
    }
    if option_flags & ONIG_OPTION_EXTEND != 0 {
        option_text.push('x');
    }
    let line_flags = ONIG_OPTION_MULTILINE | ONIG_OPTION_SINGLELINE;
    if option_flags & line_flags == line_flags {
        option_text.push('p');
    } else {
        if option_flags & ONIG_OPTION_MULTILINE != 0 {
            option_text.push('m');
        }
        if option_flags & ONIG_OPTION_SINGLELINE != 0 {
            option_text.push('s');
        }
    }
    if option_flags & ONIG_OPTION_FIND_LONGEST != 0 {
        option_text.push('l');
    }
    if option_flags & ONIG_OPTION_FIND_NOT_EMPTY != 0 {
        option_text.push('n');
    }
    option_text.push(match regex_option.regex_syntax {
        RegexSyntax::JavaSyntax => 'j',
        RegexSyntax::GnuRegex => 'u',
        RegexSyntax::GrepSyntax => 'g',
        RegexSyntax::EmacsSyntax => 'c',
        RegexSyntax::RubySyntax => 'r',
        RegexSyntax::PerlSyntax => 'z',
        RegexSyntax::PosixBasic => 'b',
        RegexSyntax::PosixExtended => 'd',
    });
    option_text
}

/// An INI limit as php-src's `OnUpdateLong` reads it; `None` when it
/// doesn't fit an unsigned int (`ZEND_LONG_UINT_OVFL()`), so Oniguruma's
/// default stays.
fn read_limit_setting(native_context: &mut dyn NativeContext, setting_name: &str) -> Option<u32> {
    let setting_text = read_setting_text(native_context, setting_name);
    let (limit_value, _) = parse_quantity_with_error(setting_text.get_byte_slice(), false);
    u32::try_from(limit_value).ok()
}

/// php-src's `_php_mb_onig_search()` limits.
fn find_search_limit(native_context: &mut dyn NativeContext) -> MatchLimit {
    MatchLimit {
        stack_limit: read_limit_setting(native_context, STACK_LIMIT_SETTING),
        retry_limit: read_limit_setting(native_context, RETRY_LIMIT_SETTING),
    }
}

/// A group's offsets as indexes: -1 (no match) becomes 0.
fn read_group_offsets(match_region: &MatchRegion, group_index: usize) -> (usize, usize) {
    let (group_start, group_end) = match_region.get_group_span(group_index);
    (
        usize::try_from(group_start).unwrap_or(0),
        usize::try_from(group_end).unwrap_or(0),
    )
}

/// Appends to the result of a replacement within `memory_limit`: when the
/// buffer would grow past it, the function stops with PHP's fatal error
/// (php-src's loop checks `ZEND_HAS_OOM()`).
fn append_output_bytes(output_bytes: &mut Vec<u8>, added_bytes: &[u8]) -> Result<(), NativeError> {
    let needed_length = output_bytes.len() + added_bytes.len();
    if needed_length > output_bytes.capacity() {
        let target_capacity = needed_length.max(output_bytes.capacity() * 2).max(64);
        if !reserve_memory_room(target_capacity) {
            return Err(NativeError::create_limit_error());
        }
        output_bytes.reserve_exact(target_capacity - output_bytes.len());
    }
    output_bytes.extend_from_slice(added_bytes);
    Ok(())
}

fn push_array_value(target_array: &mut PhpArray, new_value: PhpValue) {
    // An array built here never reaches PHP_INT_MAX keys.
    let _ = target_array.push_value(new_value);
}

/// The numbered groups: each group's text, or false when it didn't match
/// (or, unless `can_be_empty`, matched the empty string, as `mb_ereg()`
/// has it).
fn make_group_array(
    match_region: &MatchRegion,
    subject_bytes: &[u8],
    can_be_empty: bool,
) -> PhpArray {
    let mut group_array = PhpArray::create_empty();
    for group_index in 0..match_region.count_groups() {
        let (group_start, group_end) = match_region.get_group_span(group_index);
        let group_value =
            match find_group_bytes(group_start, group_end, subject_bytes, can_be_empty) {
                Some(group_bytes) => make_string_value(group_bytes),
                None => PhpValue::Bool(false),
            };
        group_array.set_value(ArrayKey::Int(group_index as i64), group_value);
    }
    group_array
}

/// php-src's `mb_regex_groups_iter()`: each named group's text, or false.
fn add_group_names(
    compiled_regex: &CompiledRegex,
    match_region: &MatchRegion,
    subject_bytes: &[u8],
    group_array: &mut PhpArray,
) {
    if compiled_regex.count_group_names() == 0 {
        return;
    }
    for group_name in compiled_regex.collect_group_names() {
        let group_number = compiled_regex.find_name_group(&group_name, match_region);
        let group_value = usize::try_from(group_number)
            .ok()
            .and_then(|group_index| {
                let (group_start, group_end) = match_region.get_group_span(group_index);
                find_group_bytes(group_start, group_end, subject_bytes, false)
            })
            .map_or(PhpValue::Bool(false), make_string_value);
        group_array.set_value(
            ArrayKey::create_from_string(PhpString::from(group_name.as_slice())),
            group_value,
        );
    }
}

/// The text of a group within the subject, `None` when it didn't match.
fn find_group_bytes(
    group_start: i32,
    group_end: i32,
    subject_bytes: &[u8],
    can_be_empty: bool,
) -> Option<&[u8]> {
    let group_start = usize::try_from(group_start).ok()?;
    let group_end = usize::try_from(group_end).ok()?;
    let is_matched = if can_be_empty {
        group_start <= group_end
    } else {
        group_start < group_end
    };
    if !is_matched || group_end > subject_bytes.len() {
        return None;
    }
    Some(&subject_bytes[group_start..group_end])
}

/// php-src's `mb_regex_substitute()`: the replacement with `\0`..`\9`,
/// `\k<name>`, `\k'name'` and `\k<number>` replaced by the groups.
fn substitute_replacement(
    output_bytes: &mut Vec<u8>,
    subject_bytes: &[u8],
    replacement_bytes: &[u8],
    compiled_regex: &CompiledRegex,
    match_region: &MatchRegion,
    text_encoding: TextEncoding,
) {
    let encoding_pointer = find_mbfl_encoding(text_encoding);
    let measure_char = |byte_index: usize| -> usize {
        measure_char_bytes(replacement_bytes, byte_index, encoding_pointer)
    };
    let replacement_end = replacement_bytes.len();
    let mut byte_index = 0usize;
    while byte_index < replacement_end {
        let char_length = measure_char(byte_index);
        if char_length != 1 || replacement_bytes[byte_index] != b'\\' {
            append_char_bytes(output_bytes, replacement_bytes, byte_index, char_length);
            byte_index += char_length;
            continue;
        }
        let escape_start = byte_index;
        byte_index += 1;
        let char_length = measure_char(byte_index);
        if char_length != 1 || byte_index == replacement_end {
            output_bytes.extend_from_slice(&replacement_bytes[escape_start..byte_index]);
            continue;
        }
        let group_number: i64 = match replacement_bytes[byte_index] {
            b'0' => {
                byte_index += 1;
                0
            }
            digit_byte @ b'1'..=b'9' => {
                byte_index += 1;
                if !compiled_regex.is_noname_capture_active() {
                    // Oniguruma refuses numbered references in a pattern
                    // with named groups; php-src keeps them as they are.
                    output_bytes.extend_from_slice(&replacement_bytes[escape_start..byte_index]);
                    continue;
                }
                i64::from(digit_byte - b'0')
            }
            b'k' => {
                byte_index += 1;
                let char_length = measure_char(byte_index);
                if char_length != 1
                    || byte_index == replacement_end
                    || (replacement_bytes[byte_index] != b'<'
                        && replacement_bytes[byte_index] != b'\'')
                {
                    byte_index = (byte_index + char_length).min(replacement_end);
                    output_bytes.extend_from_slice(&replacement_bytes[escape_start..byte_index]);
                    continue;
                }
                let name_delimiter = if replacement_bytes[byte_index] == b'<' {
                    b'>'
                } else {
                    b'\''
                };
                let name_start = byte_index + 1;
                let mut name_end = name_start;
                let mut is_maybe_number = true;
                while name_end < replacement_end {
                    let char_length = measure_char(name_end);
                    if char_length != 1 {
                        name_end += char_length;
                        is_maybe_number = false;
                        continue;
                    }
                    if replacement_bytes[name_end] == name_delimiter {
                        break;
                    }
                    if is_maybe_number && !replacement_bytes[name_end].is_ascii_digit() {
                        is_maybe_number = false;
                    }
                    name_end += 1;
                }
                if name_end - name_start < 1 || name_end >= replacement_end {
                    byte_index = (name_end + 1).min(replacement_end);
                    output_bytes.extend_from_slice(&replacement_bytes[escape_start..byte_index]);
                    continue;
                }
                byte_index = name_end + 1;
                let name_bytes = &replacement_bytes[name_start..name_end];
                if is_maybe_number {
                    if !compiled_regex.is_noname_capture_active() {
                        output_bytes
                            .extend_from_slice(&replacement_bytes[escape_start..byte_index]);
                        continue;
                    }
                    if name_bytes.len() == 1 {
                        i64::from(name_bytes[0] - b'0')
                    } else if name_bytes[0] == b'0' {
                        // "01" is no group number.
                        -1
                    } else {
                        parse_group_number(name_bytes)
                    }
                } else {
                    i64::from(compiled_regex.find_name_group(name_bytes, match_region))
                }
            }
            _ => {
                // A backslash before anything else stays, and the next
                // character is read on its own (`\\1` is `\` and `\1`).
                output_bytes.extend_from_slice(&replacement_bytes[escape_start..byte_index]);
                continue;
            }
        };
        let group_index = usize::try_from(group_number).ok();
        let Some(group_index) =
            group_index.filter(|group_index| *group_index < match_region.count_groups())
        else {
            output_bytes.extend_from_slice(&replacement_bytes[escape_start..byte_index]);
            continue;
        };
        let (group_start, group_end) = match_region.get_group_span(group_index);
        if let Some(group_bytes) = find_group_bytes(group_start, group_end, subject_bytes, false) {
            output_bytes.extend_from_slice(group_bytes);
        }
    }
}

/// C's `(int)strtoul(name, NULL, 10)` of a run of digits.
fn parse_group_number(digit_bytes: &[u8]) -> i64 {
    let mut parsed_number: u64 = 0;
    for digit_byte in digit_bytes {
        match parsed_number
            .checked_mul(10)
            .and_then(|scaled_number| scaled_number.checked_add(u64::from(digit_byte - b'0')))
        {
            Some(next_number) => parsed_number = next_number,
            None => {
                parsed_number = u64::MAX;
                break;
            }
        }
    }
    i64::from(parsed_number as i32)
}

/// A character's bytes of the replacement. php-src reads a character by
/// its first byte's length, so one cut short at the end also takes the
/// string's terminating NUL; nothing past that is read here.
fn append_char_bytes(
    output_bytes: &mut Vec<u8>,
    replacement_bytes: &[u8],
    byte_index: usize,
    char_length: usize,
) {
    let char_end = byte_index + char_length;
    let replacement_end = replacement_bytes.len();
    output_bytes.extend_from_slice(&replacement_bytes[byte_index..char_end.min(replacement_end)]);
    if char_end > replacement_end {
        output_bytes.push(0);
    }
}

/// libmbfl's encoding record, for `php_mb_mbchar_bytes()`.
fn find_mbfl_encoding(text_encoding: TextEncoding) -> *const c_void {
    let encoding_name = text_encoding.get_name();
    // SAFETY: the shim reads the name's bytes and returns a static table.
    unsafe { nphp_mb_find_encoding(encoding_name.as_ptr().cast(), encoding_name.len()) }
}

/// php-src's `php_mb_mbchar_bytes()` at `byte_index`, reading the
/// terminating NUL at the end of the text as C does.
fn measure_char_bytes(
    text_bytes: &[u8],
    byte_index: usize,
    encoding_pointer: *const c_void,
) -> usize {
    let lead_byte = text_bytes.get(byte_index).copied().unwrap_or(0);
    // SAFETY: the function reads the one byte given, and the encoding is
    // one of libmbfl's static tables (or null, which it accepts).
    let char_length =
        unsafe { php_mb_mbchar_bytes((&raw const lead_byte).cast(), encoding_pointer) };
    char_length.max(1)
}

// libmbfl's C functions (nphp_libmbfl_sys links them), for the length of
// a character, which its Rust API doesn't offer.
unsafe extern "C" {
    fn nphp_mb_find_encoding(encoding_name: *const c_char, name_length: usize) -> *const c_void;
    fn php_mb_mbchar_bytes(text_pointer: *const c_char, encoding_pointer: *const c_void) -> usize;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_option_text() {
        let parsed_option = parse_option_text(b"ixz");
        assert_eq!(
            parsed_option.option_flags,
            ONIG_OPTION_IGNORECASE | ONIG_OPTION_EXTEND
        );
        assert_eq!(parsed_option.regex_syntax, RegexSyntax::PerlSyntax);
        let invalid_option = parse_option_text(b"jq");
        assert_eq!(invalid_option.invalid_letter, Some(b'q'));
        assert_eq!(invalid_option.regex_syntax, RegexSyntax::JavaSyntax);
        assert_eq!(describe_option_text(DEFAULT_REGEX_OPTION), "pr");
    }

    #[test]
    fn test_resolve_regex_charset() {
        let regex_charset = resolve_regex_charset(b"eucjp-win").expect("a regex encoding");
        assert_eq!(regex_charset.regex_encoding, RegexEncoding::EucJp);
        assert_eq!(find_charset_name(regex_charset.regex_encoding), "EUC-JP");
        assert!(resolve_regex_charset(b"KOI8").is_none());
        assert!(resolve_regex_charset(b"").is_none());
        assert_eq!(parse_group_number(b"12"), 12);
    }
}
