//! PHP's `mbstring` extension, ported from php-src's
//! `ext/mbstring/mbstring.c` on libmbfl, the text encoding library PHP
//! bundles (`nphp_libmbfl_sys`). Conversion, case mapping, widths and
//! encoding detection are libmbfl's and php-src's own C code, so they
//! give PHP's results; this crate has the argument checks, errors and
//! settings of the PHP functions.
//!
//! `text_function` has the functions that measure, search, cut and
//! change text (`mb_strlen()`, `mb_strpos()`, `mb_substr()`, ...);
//! `encoding_function` the ones about encodings and settings
//! (`mb_convert_encoding()`, `mb_detect_encoding()`,
//! `mb_internal_encoding()`, ...); `mb_regex` the `mb_ereg*()`
//! functions, on Oniguruma (`nphp_oniguruma_sys`), behind the `mbregex`
//! feature as php-src's behind `--enable-mbregex`.
//!
//! Not here yet: `mb_send_mail()`, `mb_parse_str()` and
//! `mb_output_handler()`.

mod encoding_function;
#[cfg(feature = "mbregex")]
mod mb_regex;
mod text_function;

use std::cell::Cell;

use nphp_ext_api::{
    ConstantAdder, DeprecationTiming, ExtensionModule, IniDeprecation, IniEntry, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, PhpArray, PhpReference, PhpString, PhpValue,
    check_stack_limit, describe_stack_error,
};
use nphp_libmbfl_sys::{
    ILLEGAL_MODE_CHAR, ILLEGAL_MODE_ENTITY, ILLEGAL_MODE_LONG, ILLEGAL_MODE_NONE, KnownEncoding,
    TextEncoding, TextLanguage, set_substitution,
};

/// The `mbstring` extension.
pub static MBSTRING_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "mbstring",
    extension_version: "8.5.13",
    stub_source: include_str!("mbstring.stub.php"),
    function_items: &MBSTRING_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: MBSTRING_CONSTANT_ADDER,
    ini_items: MBSTRING_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

pub(crate) const VALUE_ERROR_CLASS: &str = "ValueError";

pub(crate) const LANGUAGE_SETTING: &str = "mbstring.language";
pub(crate) const DETECT_ORDER_SETTING: &str = "mbstring.detect_order";
pub(crate) const HTTP_INPUT_SETTING: &str = "mbstring.http_input";
pub(crate) const HTTP_OUTPUT_SETTING: &str = "mbstring.http_output";
pub(crate) const INTERNAL_ENCODING_SETTING: &str = "mbstring.internal_encoding";
pub(crate) const SUBSTITUTE_SETTING: &str = "mbstring.substitute_character";
pub(crate) const STRICT_DETECTION_SETTING: &str = "mbstring.strict_detection";

/// The constants that depend on the build (the stub has the others):
/// `MB_ONIGURUMA_VERSION`, with mbregex.
#[cfg(feature = "mbregex")]
const MBSTRING_CONSTANT_ADDER: Option<ConstantAdder> = Some(mb_regex::add_regex_constants);
#[cfg(not(feature = "mbregex"))]
const MBSTRING_CONSTANT_ADDER: Option<ConstantAdder> = None;

/// php-src's `PHP_INI_BEGIN()` list for mbstring.
const MBSTRING_INI_ITEMS: &[IniEntry] = &[
    // The limits of mbregex (php-src's `php_mbregex.c`), which the engine
    // checks as quantities.
    #[cfg(feature = "mbregex")]
    IniEntry {
        setting_name: mb_regex::RETRY_LIMIT_SETTING,
        default_value: "1000000",
        check_value: None,
        setting_deprecation: None,
    },
    #[cfg(feature = "mbregex")]
    IniEntry {
        setting_name: mb_regex::STACK_LIMIT_SETTING,
        default_value: "100000",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: LANGUAGE_SETTING,
        default_value: "neutral",
        check_value: Some(check_language_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: DETECT_ORDER_SETTING,
        default_value: "",
        check_value: Some(check_detect_order_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: HTTP_INPUT_SETTING,
        default_value: "",
        check_value: Some(check_http_input_setting),
        setting_deprecation: Some(IniDeprecation {
            deprecation_text: "Use of mbstring.http_input is deprecated",
            deprecation_timing: DeprecationTiming::BeforeCheck,
        }),
    },
    IniEntry {
        setting_name: HTTP_OUTPUT_SETTING,
        default_value: "",
        check_value: Some(check_http_output_setting),
        setting_deprecation: Some(IniDeprecation {
            deprecation_text: "Use of mbstring.http_output is deprecated",
            deprecation_timing: DeprecationTiming::BeforeCheck,
        }),
    },
    IniEntry {
        setting_name: INTERNAL_ENCODING_SETTING,
        default_value: "",
        check_value: Some(check_internal_encoding_setting),
        setting_deprecation: Some(IniDeprecation {
            deprecation_text: "Use of mbstring.internal_encoding is deprecated",
            deprecation_timing: DeprecationTiming::BeforeCheck,
        }),
    },
    IniEntry {
        setting_name: SUBSTITUTE_SETTING,
        default_value: "",
        check_value: Some(check_substitute_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "mbstring.encoding_translation",
        default_value: "0",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "mbstring.http_output_conv_mimetypes",
        default_value: "^(text/|application/xhtml\\+xml)",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: STRICT_DETECTION_SETTING,
        default_value: "0",
        check_value: None,
        setting_deprecation: None,
    },
];

/// php-src's `OnUpdate_mbstring_language`: an unknown language fails
/// without a message.
fn check_language_setting(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    OverriddenSetting::Language.count_write();
    match TextLanguage::find_by_name(&String::from_utf8_lossy(&make_c_text(
        new_value.get_byte_slice(),
    ))) {
        Some(_) => Ok(()),
        None => Err(String::new()),
    }
}

/// php-src's `OnUpdate_mbstring_detect_order`.
fn check_detect_order_setting(
    new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    if new_value.is_empty() {
        return Ok(());
    }
    match parse_encoding_text(new_value.get_byte_slice(), &[]) {
        Ok(encoding_items) if !encoding_items.is_empty() => Ok(()),
        Ok(_) => Err(String::new()),
        Err(invalid_name) => Err(format!(
            "INI setting contains invalid encoding \"{}\"",
            String::from_utf8_lossy(&invalid_name)
        )),
    }
}

/// php-src's `OnUpdate_mbstring_http_input`: "pass" or a list.
fn check_http_input_setting(
    new_value: &PhpString,
    current_value: &PhpString,
) -> Result<(), String> {
    if new_value.get_byte_slice() == b"pass" {
        return Ok(());
    }
    check_detect_order_setting(new_value, current_value)
}

/// php-src's `_php_mb_ini_mbstring_internal_encoding_set()` warns about an
/// unknown name (and uses UTF-8).
fn check_internal_encoding_setting(
    new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    OverriddenSetting::InternalEncoding.count_write();
    let name_bytes = make_c_text(new_value.get_byte_slice());
    if name_bytes.is_empty() || TextEncoding::find_by_name(&name_bytes).is_some() {
        return Ok(());
    }
    Err(format!(
        "Unknown encoding \"{}\" in ini setting",
        make_message_text(&name_bytes)
    ))
}

/// `mbstring.http_output`: any value, which replaces `mb_http_output()`'s.
fn check_http_output_setting(
    _new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    OverriddenSetting::HttpOutput.count_write();
    Ok(())
}

/// `mbstring.substitute_character`: any value, which replaces
/// `mb_substitute_character()`'s.
fn check_substitute_setting(
    _new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    OverriddenSetting::SubstitutionSetting.count_write();
    Ok(())
}

const FUNCTION_PART_ITEMS: &[&[(&str, NativeHandler)]] = &[
    text_function::TEXT_FUNCTION_ITEMS,
    encoding_function::ENCODING_FUNCTION_ITEMS,
    #[cfg(feature = "mbregex")]
    mb_regex::REGEX_FUNCTION_ITEMS,
];

const MBSTRING_FUNCTION_ITEMS: [(&str, NativeHandler); count_part_items(FUNCTION_PART_ITEMS)] =
    join_part_items(FUNCTION_PART_ITEMS);

/// How many items the parts hold together.
const fn count_part_items<ItemType>(part_items: &[&[ItemType]]) -> usize {
    let mut item_count = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        item_count += part_items[part_index].len();
        part_index += 1;
    }
    item_count
}

/// The parts' items in one array, so each module keeps its own list.
const fn join_part_items<ItemType: Copy, const ITEM_COUNT: usize>(
    part_items: &[&[ItemType]],
) -> [ItemType; ITEM_COUNT] {
    let mut joined_items = [part_items[0][0]; ITEM_COUNT];
    let mut joined_index = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        let mut item_index = 0;
        while item_index < part_items[part_index].len() {
            joined_items[joined_index] = part_items[part_index][item_index];
            joined_index += 1;
            item_index += 1;
        }
        part_index += 1;
    }
    joined_items
}

/// What replaces a character the output encoding can't hold
/// (`MBSTRG(current_filter_illegal_mode)` and `..._substchar`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct SubstitutionSetting {
    pub(crate) illegal_mode: u32,
    pub(crate) substitute_char: u32,
}

/// The settings a function can override during the request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OverriddenSetting {
    Language,
    InternalEncoding,
    HttpOutput,
    SubstitutionSetting,
}

thread_local! {
    /// How many times each overridable setting was set (`-d` or
    /// `ini_set()`), counted by its INI check.
    static SETTING_WRITE_COUNTS: Cell<[u64; 4]> = const { Cell::new([0; 4]) };
}

impl OverriddenSetting {
    fn count_write(self) {
        SETTING_WRITE_COUNTS.with(|write_counts| {
            let mut count_items = write_counts.get();
            count_items[self as usize] += 1;
            write_counts.set(count_items);
        });
    }

    fn read_write_count(self) -> u64 {
        SETTING_WRITE_COUNTS.with(|write_counts| write_counts.get()[self as usize])
    }
}

/// A value a function set during the request. Setting the INI setting
/// afterwards (even to the same text) wins again, as in php-src, where
/// the setting's handler sets the current value too.
#[derive(Clone)]
pub(crate) struct OverrideValue<ValueType> {
    current_value: ValueType,
    setting_write_count: u64,
}

impl<ValueType: Copy> OverrideValue<ValueType> {
    pub(crate) fn create_value(
        current_value: ValueType,
        overridden_setting: OverriddenSetting,
    ) -> Self {
        OverrideValue {
            current_value,
            setting_write_count: overridden_setting.read_write_count(),
        }
    }

    /// The value, unless the setting was set since.
    fn read_current_value(
        override_value: &Option<Self>,
        overridden_setting: OverriddenSetting,
    ) -> Option<ValueType> {
        override_value
            .as_ref()
            .filter(|override_value| {
                override_value.setting_write_count == overridden_setting.read_write_count()
            })
            .map(|override_value| override_value.current_value)
    }
}

/// The extension's per-request data (php-src's `MBSTRG()` globals).
#[derive(Default)]
pub(crate) struct MbState {
    /// `mb_internal_encoding()`'s encoding.
    pub(crate) internal_encoding: Option<OverrideValue<TextEncoding>>,
    /// `mb_http_output()`'s encoding.
    pub(crate) http_output_encoding: Option<OverrideValue<TextEncoding>>,
    /// The language after a failed `mb_language()`: php-src's handler
    /// sets neutral before it fails.
    pub(crate) current_language: Option<OverrideValue<TextLanguage>>,
    /// `mb_substitute_character()`'s setting.
    pub(crate) current_substitution: Option<OverrideValue<SubstitutionSetting>>,
    /// The current detect order (`MBSTRG(current_detect_order_list)`),
    /// made from the settings on first use, as php-src makes it when the
    /// request starts.
    pub(crate) detect_order: Option<Vec<TextEncoding>>,
    /// php-src's `MBSTRG(last_used_encoding_name)` cache: a deprecated
    /// encoding warns only when its name changes.
    pub(crate) last_used_encoding: Option<(Vec<u8>, TextEncoding)>,
    /// The array `mb_list_encodings()` returned
    /// (`MBSTRG(all_encodings_list)`), by storage.
    pub(crate) encoding_list_id: Option<usize>,
    /// The conversion errors of the request (`MBSTRG(illegalchars)`).
    pub(crate) illegal_char_count: usize,
}

/// php-src's `mb_check_stack_limit()`: an `Error` when nested arrays
/// use up the stack.
pub(crate) fn check_nesting_depth(native_context: &dyn NativeContext) -> Result<(), NativeError> {
    match check_stack_limit(native_context) {
        Some(maximum_size) => Err(NativeError::create_throw(
            "Error",
            describe_stack_error(maximum_size),
        )),
        None => Ok(()),
    }
}

/// The references whose arrays are being visited, so an array that holds
/// itself through a reference is found (php-src's
/// `GC_PROTECT_RECURSION()`).
#[derive(Default)]
pub(crate) struct VisitedReferenceSet {
    reference_items: Vec<PhpReference>,
}

impl VisitedReferenceSet {
    /// Whether `entry_value` is a reference already being visited.
    pub(crate) fn is_visiting(&self, entry_value: &PhpValue) -> bool {
        matches!(entry_value, PhpValue::Reference(entry_reference)
            if self.reference_items.iter().any(|visited_reference| visited_reference.is_same_reference(entry_reference)))
    }

    /// Marks `entry_value` (when a reference) as being visited.
    pub(crate) fn enter_value(&mut self, entry_value: &PhpValue) {
        if let PhpValue::Reference(entry_reference) = entry_value {
            self.reference_items.push(entry_reference.clone());
        }
    }

    pub(crate) fn leave_value(&mut self, entry_value: &PhpValue) {
        if entry_value.is_reference() {
            self.reference_items.pop();
        }
    }
}

/// A string up to its first NUL byte, as php-src's C string calls read
/// it.
pub(crate) fn make_c_text(text_bytes: &[u8]) -> Vec<u8> {
    match text_bytes.iter().position(|text_byte| *text_byte == 0) {
        Some(nul_position) => text_bytes[..nul_position].to_vec(),
        None => text_bytes.to_vec(),
    }
}

/// The text of a name in a message (`%s`).
pub(crate) fn make_message_text(text_bytes: &[u8]) -> String {
    String::from_utf8_lossy(&make_c_text(text_bytes)).into_owned()
}

/// An INI setting, empty when unset.
pub(crate) fn read_setting_text(
    native_context: &dyn NativeContext,
    setting_name: &str,
) -> PhpString {
    native_context
        .read_ini_value(setting_name)
        .unwrap_or_else(PhpString::create_empty)
}

/// php-src's `php_get_internal_encoding()`, `php_get_input_encoding()` and
/// `php_get_output_encoding()`: the setting (`internal_encoding`, ...),
/// else `default_charset`, else UTF-8.
pub(crate) fn read_default_charset(
    native_context: &dyn NativeContext,
    setting_name: &str,
) -> Vec<u8> {
    for charset_setting in [setting_name, "default_charset"] {
        let charset_text = read_setting_text(native_context, charset_setting);
        if !charset_text.is_empty() {
            return charset_text.get_byte_slice().to_vec();
        }
    }
    b"UTF-8".to_vec()
}

/// php-src's `_php_mb_ini_mbstring_internal_encoding_set()`: an unknown
/// name falls back to UTF-8.
fn resolve_setting_encoding(
    native_context: &dyn NativeContext,
    setting_text: &PhpString,
) -> TextEncoding {
    let encoding_name = if setting_text.is_empty() {
        read_default_charset(native_context, "internal_encoding")
    } else {
        make_c_text(setting_text.get_byte_slice())
    };
    TextEncoding::find_by_name(&encoding_name)
        .unwrap_or_else(|| TextEncoding::get_known(KnownEncoding::Utf8))
}

/// `MBSTRG(current_internal_encoding)`.
pub(crate) fn find_internal_encoding(native_context: &mut dyn NativeContext) -> TextEncoding {
    let mb_state = native_context.get_extension_state().get_state::<MbState>();
    if let Some(text_encoding) = OverrideValue::read_current_value(
        &mb_state.internal_encoding,
        OverriddenSetting::InternalEncoding,
    ) {
        return text_encoding;
    }
    let setting_text = read_setting_text(native_context, INTERNAL_ENCODING_SETTING);
    resolve_setting_encoding(native_context, &setting_text)
}

/// `MBSTRG(current_http_output_encoding)`.
pub(crate) fn find_http_output_encoding(native_context: &mut dyn NativeContext) -> TextEncoding {
    let mb_state = native_context.get_extension_state().get_state::<MbState>();
    if let Some(text_encoding) = OverrideValue::read_current_value(
        &mb_state.http_output_encoding,
        OverriddenSetting::HttpOutput,
    ) {
        return text_encoding;
    }
    let setting_text = read_setting_text(native_context, HTTP_OUTPUT_SETTING);
    let encoding_name = if setting_text.is_empty() {
        read_default_charset(native_context, "output_encoding")
    } else {
        make_c_text(setting_text.get_byte_slice())
    };
    find_encoding_or_pass(&encoding_name)
        .unwrap_or_else(|| TextEncoding::get_known(KnownEncoding::Pass))
}

/// php-src's `php_mb_get_encoding_or_pass()`.
pub(crate) fn find_encoding_or_pass(encoding_name: &[u8]) -> Option<TextEncoding> {
    if encoding_name == b"pass" {
        return Some(TextEncoding::get_known(KnownEncoding::Pass));
    }
    TextEncoding::find_by_name(encoding_name)
}

/// php-src's `OnUpdate_mbstring_substitute_character`.
fn parse_substitution_setting(setting_text: &[u8]) -> SubstitutionSetting {
    let mut current_substitution = SubstitutionSetting {
        illegal_mode: ILLEGAL_MODE_CHAR,
        substitute_char: u32::from(b'?'),
    };
    if setting_text.eq_ignore_ascii_case(b"none") {
        current_substitution.illegal_mode = ILLEGAL_MODE_NONE;
    } else if setting_text.eq_ignore_ascii_case(b"long") {
        current_substitution.illegal_mode = ILLEGAL_MODE_LONG;
    } else if setting_text.eq_ignore_ascii_case(b"entity") {
        current_substitution.illegal_mode = ILLEGAL_MODE_ENTITY;
    } else if let Some(code_value) = parse_c_integer(setting_text) {
        // php-src stores strtol()'s result in an int.
        current_substitution.substitute_char = code_value as i32 as u32;
    }
    current_substitution
}

/// C's `strtol(text, &end, 0)` when it reads the whole text: leading
/// spaces, a sign, and a `0x` or `0` prefix for hex or octal.
fn parse_c_integer(setting_text: &[u8]) -> Option<i64> {
    let text_value = std::str::from_utf8(setting_text).ok()?;
    let trimmed_text = text_value.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let (is_negative, digit_text) = match trimmed_text.as_bytes().first() {
        Some(b'-') => (true, &trimmed_text[1..]),
        Some(b'+') => (false, &trimmed_text[1..]),
        _ => (false, trimmed_text),
    };
    let (radix_value, number_text) = if let Some(hex_text) = digit_text
        .strip_prefix("0x")
        .or_else(|| digit_text.strip_prefix("0X"))
    {
        (16, hex_text)
    } else if digit_text.len() > 1 && digit_text.starts_with('0') {
        (8, &digit_text[1..])
    } else {
        (10, digit_text)
    };
    if number_text.is_empty() {
        return None;
    }
    let magnitude_value = i64::from_str_radix(number_text, radix_value).ok()?;
    Some(if is_negative {
        -magnitude_value
    } else {
        magnitude_value
    })
}

/// The current substitution (`MBSTRG(current_filter_illegal_*)`).
pub(crate) fn find_substitution(native_context: &mut dyn NativeContext) -> SubstitutionSetting {
    let mb_state = native_context.get_extension_state().get_state::<MbState>();
    if let Some(current_substitution) = OverrideValue::read_current_value(
        &mb_state.current_substitution,
        OverriddenSetting::SubstitutionSetting,
    ) {
        return current_substitution;
    }
    let setting_text = read_setting_text(native_context, SUBSTITUTE_SETTING);
    parse_substitution_setting(setting_text.get_byte_slice())
}

/// Gives libmbfl the current substitution before a conversion.
pub(crate) fn apply_substitution(native_context: &mut dyn NativeContext) {
    let current_substitution = find_substitution(native_context);
    set_substitution(
        current_substitution.illegal_mode,
        current_substitution.substitute_char,
    );
}

/// `MBSTRG(language)`: neutral when the setting names no language.
pub(crate) fn find_language(native_context: &mut dyn NativeContext) -> TextLanguage {
    let mb_state = native_context.get_extension_state().get_state::<MbState>();
    if let Some(current_language) =
        OverrideValue::read_current_value(&mb_state.current_language, OverriddenSetting::Language)
    {
        return current_language;
    }
    let setting_text = read_setting_text(native_context, LANGUAGE_SETTING);
    TextLanguage::find_by_name(&String::from_utf8_lossy(&make_c_text(
        setting_text.get_byte_slice(),
    )))
    .or_else(|| TextLanguage::find_by_name("neutral"))
    .expect("libmbfl knows the neutral language")
}

/// `MBSTRG(default_detect_order_list)`: the language's list, which "auto"
/// stands for.
pub(crate) fn find_default_detect_order(
    native_context: &mut dyn NativeContext,
) -> Vec<TextEncoding> {
    find_language(native_context).list_detect_order()
}

/// `MBSTRG(current_detect_order_list)`.
pub(crate) fn find_detect_order(native_context: &mut dyn NativeContext) -> Vec<TextEncoding> {
    if let Some(detect_order) = &native_context
        .get_extension_state()
        .get_state::<MbState>()
        .detect_order
    {
        return detect_order.clone();
    }
    let default_order = find_default_detect_order(native_context);
    let setting_text = read_setting_text(native_context, DETECT_ORDER_SETTING);
    let detect_order = match parse_encoding_text(setting_text.get_byte_slice(), &default_order) {
        Ok(encoding_items) if !encoding_items.is_empty() => encoding_items,
        _ => default_order,
    };
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .detect_order = Some(detect_order.clone());
    detect_order
}

/// `mbstring.strict_detection`.
pub(crate) fn is_strict_detection(native_context: &dyn NativeContext) -> bool {
    let setting_text = read_setting_text(native_context, STRICT_DETECTION_SETTING);
    let setting_bytes = setting_text.get_byte_slice();
    setting_bytes.eq_ignore_ascii_case(b"on")
        || setting_bytes.eq_ignore_ascii_case(b"yes")
        || setting_bytes.eq_ignore_ascii_case(b"true")
        || std::str::from_utf8(setting_bytes)
            .ok()
            .and_then(|setting_value| setting_value.trim().parse::<i64>().ok())
            .is_some_and(|setting_number| setting_number != 0)
}

/// php-src's `php_mb_parse_encoding_list()`: names separated by commas,
/// optionally in double quotes, with "auto" for the default detect
/// order; the invalid name on failure.
pub(crate) fn parse_encoding_text(
    list_text: &[u8],
    default_order: &[TextEncoding],
) -> Result<Vec<TextEncoding>, Vec<u8>> {
    if list_text.is_empty() {
        return Ok(Vec::new());
    }
    let list_text =
        if list_text.len() > 2 && list_text[0] == b'"' && list_text[list_text.len() - 1] == b'"' {
            &list_text[1..list_text.len() - 1]
        } else {
            list_text
        };
    let mut encoding_items = Vec::new();
    let mut has_auto = false;
    for name_part in list_text.split(|list_byte| *list_byte == b',') {
        let name_part = trim_blank(name_part);
        if name_part.eq_ignore_ascii_case(b"auto") {
            if !has_auto {
                has_auto = true;
                encoding_items.extend_from_slice(default_order);
            }
            continue;
        }
        match TextEncoding::find_by_name(name_part) {
            Some(text_encoding) => encoding_items.push(text_encoding),
            None => return Err(name_part.to_vec()),
        }
    }
    Ok(encoding_items)
}

/// Spaces and tabs trimmed from both ends, as php-src's list parser trims.
fn trim_blank(name_part: &[u8]) -> &[u8] {
    let is_blank = |name_byte: &u8| *name_byte == b' ' || *name_byte == b'\t';
    let start_index = name_part
        .iter()
        .position(|name_byte| !is_blank(name_byte))
        .unwrap_or(name_part.len());
    let end_index = name_part
        .iter()
        .rposition(|name_byte| !is_blank(name_byte))
        .map_or(start_index, |last_index| last_index + 1);
    &name_part[start_index..end_index.max(start_index)]
}

/// php-src's `php_mb_parse_encoding_array()`: each value converted to a
/// string, "auto" for the default detect order.
pub(crate) fn parse_encoding_array(
    native_context: &mut dyn NativeContext,
    name_array: &PhpArray,
    argument_number: usize,
    parameter_name: &str,
) -> Result<Vec<TextEncoding>, NativeError> {
    let default_order = find_default_detect_order(native_context);
    let mut encoding_items = Vec::new();
    let mut has_auto = false;
    for (_, name_value) in name_array.iterate_entry_items() {
        let name_text = native_context.convert_to_string(name_value)?;
        let name_bytes = make_c_text(name_text.get_byte_slice());
        if name_bytes.eq_ignore_ascii_case(b"auto") {
            if !has_auto {
                has_auto = true;
                encoding_items.extend_from_slice(&default_order);
            }
            continue;
        }
        match TextEncoding::find_by_name(&name_bytes) {
            Some(text_encoding) => encoding_items.push(text_encoding),
            None => {
                return Err(native_context.create_argument_error(
                    VALUE_ERROR_CLASS,
                    argument_number,
                    parameter_name,
                    &format!(
                        "contains invalid encoding \"{}\"",
                        make_message_text(&name_bytes)
                    ),
                ));
            }
        }
    }
    Ok(encoding_items)
}

/// An encoding list argument (`array|string`), parsed like php-src:
/// with `php_mb_parse_encoding_array()` or `php_mb_parse_encoding_list()`.
/// Also says whether it was the array `mb_list_encodings()` returned.
pub(crate) fn read_encoding_list_argument(
    native_context: &mut dyn NativeContext,
    list_value: &PhpValue,
    argument_number: usize,
    parameter_name: &str,
) -> Result<(Vec<TextEncoding>, bool), NativeError> {
    match list_value {
        PhpValue::Array(name_array) => {
            let is_full_list = native_context
                .get_extension_state()
                .get_state::<MbState>()
                .encoding_list_id
                .is_some_and(|storage_id| name_array.is_copy_of(storage_id));
            let encoding_items =
                parse_encoding_array(native_context, name_array, argument_number, parameter_name)?;
            Ok((encoding_items, is_full_list))
        }
        other_value => {
            let list_text = native_context.convert_to_string(other_value)?;
            let default_order = find_default_detect_order(native_context);
            match parse_encoding_text(list_text.get_byte_slice(), &default_order) {
                Ok(encoding_items) => Ok((encoding_items, false)),
                Err(invalid_name) => Err(native_context.create_argument_error(
                    VALUE_ERROR_CLASS,
                    argument_number,
                    parameter_name,
                    &format!(
                        "contains invalid encoding \"{}\"",
                        String::from_utf8_lossy(&invalid_name)
                    ),
                )),
            }
        }
    }
}

/// php-src's `php_mb_get_encoding()`: the named encoding (a `ValueError`
/// when unknown, a deprecation for the byte encodings), or the internal
/// encoding for null. It also gives libmbfl the current substitution, as
/// every function that takes an encoding converts with it.
pub(crate) fn resolve_encoding_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<TextEncoding, NativeError> {
    apply_substitution(native_context);
    let Some(encoding_name) = native_context.read_optional_string_argument(parameter_index) else {
        return Ok(find_internal_encoding(native_context));
    };
    let name_bytes = make_c_text(encoding_name.get_byte_slice());
    if let Some((last_name, last_encoding)) = &native_context
        .get_extension_state()
        .get_state::<MbState>()
        .last_used_encoding
        && last_name.eq_ignore_ascii_case(&name_bytes)
    {
        return Ok(*last_encoding);
    }
    let Some(text_encoding) = TextEncoding::find_by_name(&name_bytes) else {
        return Err(native_context.create_argument_error(
            VALUE_ERROR_CLASS,
            parameter_index + 1,
            parameter_name,
            &format!(
                "must be a valid encoding, \"{}\" given",
                make_message_text(&name_bytes)
            ),
        ));
    };
    report_byte_encoding_deprecation(native_context, text_encoding);
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .last_used_encoding = Some((name_bytes, text_encoding));
    Ok(text_encoding)
}

/// php-src deprecates using mbstring for Base64, QPrint, HTML entities and
/// Uuencode.
fn report_byte_encoding_deprecation(
    native_context: &mut dyn NativeContext,
    text_encoding: TextEncoding,
) {
    let deprecation_message = if text_encoding == TextEncoding::get_known(KnownEncoding::Base64) {
        "Handling Base64 via mbstring is deprecated; use base64_encode/base64_decode instead"
    } else if text_encoding == TextEncoding::get_known(KnownEncoding::QuotedPrintable) {
        "Handling QPrint via mbstring is deprecated; use quoted_printable_encode/quoted_printable_decode instead"
    } else if text_encoding == TextEncoding::get_known(KnownEncoding::HtmlEntity) {
        "Handling HTML entities via mbstring is deprecated; use htmlspecialchars, htmlentities, or mb_encode_numericentity/mb_decode_numericentity instead"
    } else if text_encoding == TextEncoding::get_known(KnownEncoding::UuEncode) {
        "Handling Uuencode via mbstring is deprecated; use convert_uuencode/convert_uudecode instead"
    } else {
        return;
    };
    native_context.report_deprecation(deprecation_message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_substitution_setting() {
        assert_eq!(
            parse_substitution_setting(b"NONE").illegal_mode,
            ILLEGAL_MODE_NONE
        );
        assert_eq!(
            parse_substitution_setting(b"0x3013").substitute_char,
            0x3013
        );
        assert_eq!(parse_substitution_setting(b"012").substitute_char, 0o12);
        assert_eq!(
            parse_substitution_setting(b"abc").substitute_char,
            u32::from(b'?')
        );
    }

    #[test]
    fn test_parse_encoding_text() {
        let encoding_items = parse_encoding_text(b"\"ASCII, utf8 \"", &[]).expect("valid names");
        let name_items: Vec<&str> = encoding_items.iter().map(TextEncoding::get_name).collect();
        assert_eq!(name_items, ["ASCII", "UTF-8"]);
        assert_eq!(parse_encoding_text(b"UTF-8,bad", &[]), Err(b"bad".to_vec()));
    }
}
