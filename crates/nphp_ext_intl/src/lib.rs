//! PHP's `intl` extension, ported from php-src's `ext/intl` (PHP 8.5.13)
//! on the bundled ICU 79.1 (`nphp_icu_sys`):
//!
//! - the error state (`intl_get_error_code()`, ...) and the `intl.*`
//!   settings (`intl_error`);
//! - `Locale`'s default locale (`locale_function`);
//! - `Normalizer` (`normalizer_function`);
//! - `NumberFormatter` (`number_formatter`);
//! - `Collator` (`collator`);
//! - `IntlDateFormatter` (`date_formatter`);
//! - `Transliterator` (`transliterator`);
//! - `Spoofchecker` (`spoofchecker`);
//! - `idn_to_ascii()` and `idn_to_utf8()` (`idn_function`);
//! - the `grapheme_*()` functions (`grapheme_function`).
//!
//! The classes php-src has beyond these (`IntlCalendar`, `IntlTimeZone`,
//! `MessageFormatter`, `IntlBreakIterator`, `IntlChar`,
//! `ResourceBundle`, `UConverter`, `IntlListFormatter`,
//! `IntlDatePatternGenerator`) are not declared yet.

mod collator;
mod date_formatter;
mod grapheme_function;
mod icu_text;
mod idn_function;
mod intl_error;
mod intl_object;
mod locale_function;
mod normalizer_function;
mod number_formatter;
mod spoofchecker;
mod transliterator;

use nphp_ext_api::{
    ExtensionModule, IniEntry, NativeClass, NativeHandler, PhpValue, make_string_value,
};

/// The `intl` extension.
pub static INTL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "intl",
    extension_version: "8.5.13",
    stub_source: include_str!("intl.stub.php"),
    function_items: INTL_FUNCTION_ITEMS,
    method_items: INTL_METHOD_ITEMS,
    class_items: INTL_CLASS_ITEMS,
    constant_items: Some(add_intl_constants),
    ini_items: INTL_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const INTL_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "intl.default_locale",
        default_value: "",
        check_value: Some(locale_function::check_default_locale),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "intl.error_level",
        default_value: "0",
        check_value: Some(locale_function::check_error_level),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "intl.use_exceptions",
        default_value: "0",
        check_value: None,
        setting_deprecation: None,
    },
];

const INTL_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "NumberFormatter",
        create_payload: Some(number_formatter::create_number_formatter_payload),
    },
    NativeClass {
        class_name: "Collator",
        create_payload: Some(collator::create_collator_payload),
    },
    NativeClass {
        class_name: "IntlDateFormatter",
        create_payload: Some(date_formatter::create_date_formatter_payload),
    },
    NativeClass {
        class_name: "Transliterator",
        create_payload: Some(transliterator::create_transliterator_payload),
    },
    NativeClass {
        class_name: "Spoofchecker",
        create_payload: Some(spoofchecker::create_spoofchecker_payload),
    },
];

const INTL_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("intl_get_error_code", intl_error::run_intl_get_error_code),
    (
        "intl_get_error_message",
        intl_error::run_intl_get_error_message,
    ),
    ("intl_is_failure", intl_error::run_intl_is_failure),
    ("intl_error_name", intl_error::run_intl_error_name),
    (
        "locale_get_default",
        locale_function::run_locale_get_default,
    ),
    (
        "locale_set_default",
        locale_function::run_locale_set_default,
    ),
    (
        "normalizer_normalize",
        normalizer_function::run_normalizer_normalize,
    ),
    (
        "normalizer_is_normalized",
        normalizer_function::run_normalizer_is_normalized,
    ),
    (
        "normalizer_get_raw_decomposition",
        normalizer_function::run_normalizer_get_raw_decomposition,
    ),
    ("numfmt_create", number_formatter::run_numfmt_create),
    ("numfmt_format", number_formatter::run_numfmt_format),
    ("numfmt_parse", number_formatter::run_numfmt_parse),
    (
        "numfmt_format_currency",
        number_formatter::run_numfmt_format_currency,
    ),
    (
        "numfmt_parse_currency",
        number_formatter::run_numfmt_parse_currency,
    ),
    (
        "numfmt_set_attribute",
        number_formatter::run_numfmt_set_attribute,
    ),
    (
        "numfmt_get_attribute",
        number_formatter::run_numfmt_get_attribute,
    ),
    (
        "numfmt_set_text_attribute",
        number_formatter::run_numfmt_set_text_attribute,
    ),
    (
        "numfmt_get_text_attribute",
        number_formatter::run_numfmt_get_text_attribute,
    ),
    ("numfmt_set_symbol", number_formatter::run_numfmt_set_symbol),
    ("numfmt_get_symbol", number_formatter::run_numfmt_get_symbol),
    (
        "numfmt_set_pattern",
        number_formatter::run_numfmt_set_pattern,
    ),
    (
        "numfmt_get_pattern",
        number_formatter::run_numfmt_get_pattern,
    ),
    ("numfmt_get_locale", number_formatter::run_numfmt_get_locale),
    (
        "numfmt_get_error_code",
        number_formatter::run_numfmt_get_error_code,
    ),
    (
        "numfmt_get_error_message",
        number_formatter::run_numfmt_get_error_message,
    ),
    ("collator_create", collator::run_collator_create),
    ("collator_compare", collator::run_collator_compare),
    (
        "collator_get_attribute",
        collator::run_collator_get_attribute,
    ),
    (
        "collator_set_attribute",
        collator::run_collator_set_attribute,
    ),
    ("collator_get_strength", collator::run_collator_get_strength),
    ("collator_set_strength", collator::run_collator_set_strength),
    ("collator_sort", collator::run_collator_sort),
    (
        "collator_sort_with_sort_keys",
        collator::run_collator_sort_with_sort_keys,
    ),
    ("collator_asort", collator::run_collator_asort),
    ("collator_get_locale", collator::run_collator_get_locale),
    (
        "collator_get_error_code",
        collator::run_collator_get_error_code,
    ),
    (
        "collator_get_error_message",
        collator::run_collator_get_error_message,
    ),
    ("collator_get_sort_key", collator::run_collator_get_sort_key),
    ("datefmt_create", date_formatter::run_datefmt_create),
    (
        "datefmt_get_datetype",
        date_formatter::run_datefmt_get_datetype,
    ),
    (
        "datefmt_get_timetype",
        date_formatter::run_datefmt_get_timetype,
    ),
    (
        "datefmt_get_calendar",
        date_formatter::run_datefmt_get_calendar,
    ),
    (
        "datefmt_set_calendar",
        date_formatter::run_datefmt_set_calendar,
    ),
    (
        "datefmt_get_timezone_id",
        date_formatter::run_datefmt_get_timezone_id,
    ),
    (
        "datefmt_set_timezone",
        date_formatter::run_datefmt_set_timezone,
    ),
    (
        "datefmt_set_pattern",
        date_formatter::run_datefmt_set_pattern,
    ),
    (
        "datefmt_get_pattern",
        date_formatter::run_datefmt_get_pattern,
    ),
    ("datefmt_get_locale", date_formatter::run_datefmt_get_locale),
    (
        "datefmt_set_lenient",
        date_formatter::run_datefmt_set_lenient,
    ),
    ("datefmt_is_lenient", date_formatter::run_datefmt_is_lenient),
    ("datefmt_format", date_formatter::run_datefmt_format),
    (
        "datefmt_format_object",
        date_formatter::run_datefmt_format_object,
    ),
    ("datefmt_parse", date_formatter::run_datefmt_parse),
    ("datefmt_localtime", date_formatter::run_datefmt_localtime),
    (
        "datefmt_get_error_code",
        date_formatter::run_datefmt_get_error_code,
    ),
    (
        "datefmt_get_error_message",
        date_formatter::run_datefmt_get_error_message,
    ),
    (
        "transliterator_create",
        transliterator::run_transliterator_create,
    ),
    (
        "transliterator_create_from_rules",
        transliterator::run_transliterator_create_from_rules,
    ),
    (
        "transliterator_list_ids",
        transliterator::run_transliterator_list_ids,
    ),
    (
        "transliterator_create_inverse",
        transliterator::run_transliterator_create_inverse,
    ),
    (
        "transliterator_transliterate",
        transliterator::run_transliterator_transliterate,
    ),
    (
        "transliterator_get_error_code",
        transliterator::run_transliterator_get_error_code,
    ),
    (
        "transliterator_get_error_message",
        transliterator::run_transliterator_get_error_message,
    ),
    ("idn_to_ascii", idn_function::run_idn_to_ascii),
    ("idn_to_utf8", idn_function::run_idn_to_utf8),
    ("grapheme_strlen", grapheme_function::run_grapheme_strlen),
    ("grapheme_strpos", grapheme_function::run_grapheme_strpos),
    ("grapheme_stripos", grapheme_function::run_grapheme_stripos),
    ("grapheme_strrpos", grapheme_function::run_grapheme_strrpos),
    (
        "grapheme_strripos",
        grapheme_function::run_grapheme_strripos,
    ),
    ("grapheme_substr", grapheme_function::run_grapheme_substr),
    ("grapheme_strstr", grapheme_function::run_grapheme_strstr),
    ("grapheme_stristr", grapheme_function::run_grapheme_stristr),
    (
        "grapheme_str_split",
        grapheme_function::run_grapheme_str_split,
    ),
    (
        "grapheme_levenshtein",
        grapheme_function::run_grapheme_levenshtein,
    ),
    ("grapheme_extract", grapheme_function::run_grapheme_extract),
];

const INTL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "Locale",
        "getDefault",
        locale_function::run_locale_get_default,
    ),
    (
        "Locale",
        "setDefault",
        locale_function::run_locale_set_default,
    ),
    (
        "Normalizer",
        "normalize",
        normalizer_function::run_normalizer_normalize,
    ),
    (
        "Normalizer",
        "isNormalized",
        normalizer_function::run_normalizer_is_normalized,
    ),
    (
        "Normalizer",
        "getRawDecomposition",
        normalizer_function::run_normalizer_get_raw_decomposition,
    ),
    (
        "NumberFormatter",
        "__construct",
        number_formatter::run_number_formatter_construct,
    ),
    (
        "NumberFormatter",
        "create",
        number_formatter::run_numfmt_create,
    ),
    (
        "NumberFormatter",
        "format",
        number_formatter::run_numfmt_format,
    ),
    (
        "NumberFormatter",
        "parse",
        number_formatter::run_numfmt_parse,
    ),
    (
        "NumberFormatter",
        "formatCurrency",
        number_formatter::run_numfmt_format_currency,
    ),
    (
        "NumberFormatter",
        "parseCurrency",
        number_formatter::run_numfmt_parse_currency,
    ),
    (
        "NumberFormatter",
        "setAttribute",
        number_formatter::run_numfmt_set_attribute,
    ),
    (
        "NumberFormatter",
        "getAttribute",
        number_formatter::run_numfmt_get_attribute,
    ),
    (
        "NumberFormatter",
        "setTextAttribute",
        number_formatter::run_numfmt_set_text_attribute,
    ),
    (
        "NumberFormatter",
        "getTextAttribute",
        number_formatter::run_numfmt_get_text_attribute,
    ),
    (
        "NumberFormatter",
        "setSymbol",
        number_formatter::run_numfmt_set_symbol,
    ),
    (
        "NumberFormatter",
        "getSymbol",
        number_formatter::run_numfmt_get_symbol,
    ),
    (
        "NumberFormatter",
        "setPattern",
        number_formatter::run_numfmt_set_pattern,
    ),
    (
        "NumberFormatter",
        "getPattern",
        number_formatter::run_numfmt_get_pattern,
    ),
    (
        "NumberFormatter",
        "getLocale",
        number_formatter::run_numfmt_get_locale,
    ),
    (
        "NumberFormatter",
        "getErrorCode",
        number_formatter::run_numfmt_get_error_code,
    ),
    (
        "NumberFormatter",
        "getErrorMessage",
        number_formatter::run_numfmt_get_error_message,
    ),
    ("Collator", "__construct", collator::run_collator_construct),
    ("Collator", "create", collator::run_collator_create),
    ("Collator", "compare", collator::run_collator_compare),
    ("Collator", "sort", collator::run_collator_sort),
    (
        "Collator",
        "sortWithSortKeys",
        collator::run_collator_sort_with_sort_keys,
    ),
    ("Collator", "asort", collator::run_collator_asort),
    (
        "Collator",
        "getAttribute",
        collator::run_collator_get_attribute,
    ),
    (
        "Collator",
        "setAttribute",
        collator::run_collator_set_attribute,
    ),
    (
        "Collator",
        "getStrength",
        collator::run_collator_get_strength,
    ),
    (
        "Collator",
        "setStrength",
        collator::run_collator_set_strength,
    ),
    ("Collator", "getLocale", collator::run_collator_get_locale),
    (
        "Collator",
        "getErrorCode",
        collator::run_collator_get_error_code,
    ),
    (
        "Collator",
        "getErrorMessage",
        collator::run_collator_get_error_message,
    ),
    (
        "Collator",
        "getSortKey",
        collator::run_collator_get_sort_key,
    ),
    (
        "IntlDateFormatter",
        "__construct",
        date_formatter::run_date_formatter_construct,
    ),
    (
        "IntlDateFormatter",
        "create",
        date_formatter::run_datefmt_create,
    ),
    (
        "IntlDateFormatter",
        "getDateType",
        date_formatter::run_datefmt_get_datetype,
    ),
    (
        "IntlDateFormatter",
        "getTimeType",
        date_formatter::run_datefmt_get_timetype,
    ),
    (
        "IntlDateFormatter",
        "getCalendar",
        date_formatter::run_datefmt_get_calendar,
    ),
    (
        "IntlDateFormatter",
        "setCalendar",
        date_formatter::run_datefmt_set_calendar,
    ),
    (
        "IntlDateFormatter",
        "getTimeZoneId",
        date_formatter::run_datefmt_get_timezone_id,
    ),
    (
        "IntlDateFormatter",
        "setTimeZone",
        date_formatter::run_datefmt_set_timezone,
    ),
    (
        "IntlDateFormatter",
        "setPattern",
        date_formatter::run_datefmt_set_pattern,
    ),
    (
        "IntlDateFormatter",
        "getPattern",
        date_formatter::run_datefmt_get_pattern,
    ),
    (
        "IntlDateFormatter",
        "getLocale",
        date_formatter::run_datefmt_get_locale,
    ),
    (
        "IntlDateFormatter",
        "setLenient",
        date_formatter::run_datefmt_set_lenient,
    ),
    (
        "IntlDateFormatter",
        "isLenient",
        date_formatter::run_datefmt_is_lenient,
    ),
    (
        "IntlDateFormatter",
        "format",
        date_formatter::run_datefmt_format,
    ),
    (
        "IntlDateFormatter",
        "formatObject",
        date_formatter::run_datefmt_format_object,
    ),
    (
        "IntlDateFormatter",
        "parse",
        date_formatter::run_datefmt_parse,
    ),
    (
        "IntlDateFormatter",
        "parseToCalendar",
        date_formatter::run_datefmt_parse_to_calendar,
    ),
    (
        "IntlDateFormatter",
        "localtime",
        date_formatter::run_datefmt_localtime,
    ),
    (
        "IntlDateFormatter",
        "getErrorCode",
        date_formatter::run_datefmt_get_error_code,
    ),
    (
        "IntlDateFormatter",
        "getErrorMessage",
        date_formatter::run_datefmt_get_error_message,
    ),
    (
        "Transliterator",
        "__construct",
        transliterator::run_transliterator_construct,
    ),
    (
        "Transliterator",
        "create",
        transliterator::run_transliterator_create,
    ),
    (
        "Transliterator",
        "createFromRules",
        transliterator::run_transliterator_create_from_rules,
    ),
    (
        "Transliterator",
        "createInverse",
        transliterator::run_transliterator_create_inverse,
    ),
    (
        "Transliterator",
        "listIDs",
        transliterator::run_transliterator_list_ids,
    ),
    (
        "Transliterator",
        "transliterate",
        transliterator::run_transliterator_transliterate,
    ),
    (
        "Transliterator",
        "getErrorCode",
        transliterator::run_transliterator_get_error_code,
    ),
    (
        "Transliterator",
        "getErrorMessage",
        transliterator::run_transliterator_get_error_message,
    ),
    (
        "Spoofchecker",
        "__construct",
        spoofchecker::run_spoofchecker_construct,
    ),
    (
        "Spoofchecker",
        "isSuspicious",
        spoofchecker::run_spoofchecker_is_suspicious,
    ),
    (
        "Spoofchecker",
        "areConfusable",
        spoofchecker::run_spoofchecker_are_confusable,
    ),
    (
        "Spoofchecker",
        "setAllowedLocales",
        spoofchecker::run_spoofchecker_set_allowed_locales,
    ),
    (
        "Spoofchecker",
        "setChecks",
        spoofchecker::run_spoofchecker_set_checks,
    ),
    (
        "Spoofchecker",
        "setRestrictionLevel",
        spoofchecker::run_spoofchecker_set_restriction_level,
    ),
    (
        "Spoofchecker",
        "setAllowedChars",
        spoofchecker::run_spoofchecker_set_allowed_chars,
    ),
];

/// `INTL_ICU_VERSION` and `INTL_ICU_DATA_VERSION`, the bundled ICU's.
fn add_intl_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    constant_items.push((
        "INTL_ICU_VERSION".to_string(),
        make_string_value(nphp_icu_sys::ICU_VERSION_TEXT.as_bytes()),
    ));
    constant_items.push((
        "INTL_ICU_DATA_VERSION".to_string(),
        make_string_value(nphp_icu_sys::ICU_DATA_VERSION_TEXT.as_bytes()),
    ));
}
