//! Bindings to the vendored ICU4C 79.1 (`icu-79.1/`), built statically by
//! `build.rs`, with its full data compiled into the binary.
//!
//! Call [`load_icu_data`] before any other ICU function: it hands ICU the
//! data file `icu-79.1/data/icudt79l.dat` (little-endian; every target nphp
//! builds for is little-endian).

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void};
use std::sync::Once;

pub type UChar = u16;
pub type UChar32 = i32;
pub type UBool = i8;
pub type UErrorCode = c_int;

pub const U_ZERO_ERROR: UErrorCode = 0;
pub const U_BUFFER_OVERFLOW_ERROR: UErrorCode = 15;
pub const U_STRING_NOT_TERMINATED_WARNING: UErrorCode = -124;

/// `U_ICU_VERSION`.
pub const ICU_VERSION_TEXT: &str = "79.1";
/// The data version of `icudt79l.dat` (`U_ICU_DATA_VERSION`).
pub const ICU_DATA_VERSION_TEXT: &str = "79.1";
/// The Unicode version ICU 79 implements (`U_UNICODE_VERSION`).
pub const UNICODE_VERSION_TEXT: &str = "18.0";

/// Whether `error_code` is a failure (`U_FAILURE`); warnings are negative.
pub fn is_icu_failure(error_code: UErrorCode) -> bool {
    error_code > U_ZERO_ERROR
}

/// ICU's data must stay put and be 16-byte aligned.
#[repr(C, align(16))]
struct AlignedDataBlob<const BLOB_LENGTH: usize>([u8; BLOB_LENGTH]);

const ICU_DATA_LENGTH: usize = include_bytes!("../icu-79.1/data/icudt79l.dat").len();
static ICU_DATA_BLOB: AlignedDataBlob<ICU_DATA_LENGTH> =
    AlignedDataBlob(*include_bytes!("../icu-79.1/data/icudt79l.dat"));
static ICU_DATA_LOAD: Once = Once::new();

/// Hands ICU its data, once per process. Safe to call from every entry
/// point.
pub fn load_icu_data() {
    ICU_DATA_LOAD.call_once(|| {
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the blob is a static, aligned, valid ICU common data file.
        unsafe {
            udata_setCommonData(ICU_DATA_BLOB.0.as_ptr().cast(), &mut error_code);
        }
    });
}

/// `U_PARSE_CONTEXT_LEN`.
pub const U_PARSE_CONTEXT_LEN: usize = 16;

/// `UParseError`: where a pattern or rule failed to parse.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct UParseError {
    pub line: i32,
    pub offset: i32,
    pub preContext: [UChar; U_PARSE_CONTEXT_LEN],
    pub postContext: [UChar; U_PARSE_CONTEXT_LEN],
}

/// `UIDNAInfo`: the result details of a UTS #46 conversion.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UIDNAInfo {
    pub size: i16,
    pub isTransitionalDifferent: UBool,
    pub reservedB3: UBool,
    pub errors: u32,
    pub reservedI2: i32,
    pub reservedI3: i32,
}

impl Default for UIDNAInfo {
    fn default() -> Self {
        UIDNAInfo {
            size: std::mem::size_of::<UIDNAInfo>() as i16,
            isTransitionalDifferent: 0,
            reservedB3: 0,
            errors: 0,
            reservedI2: 0,
            reservedI3: 0,
        }
    }
}

/// An opaque ICU service object (`UNormalizer2`, `UNumberFormat`, ...).
#[repr(C)]
pub struct UOpaqueObject {
    _private_field: [u8; 0],
}

pub type UNormalizer2 = UOpaqueObject;
pub type UNumberFormat = UOpaqueObject;
pub type UCollator = UOpaqueObject;
pub type UDateFormat = UOpaqueObject;
pub type UCalendar = UOpaqueObject;
pub type UTransliterator = UOpaqueObject;
pub type UIDNA = UOpaqueObject;
pub type UBreakIterator = UOpaqueObject;
pub type UEnumeration = UOpaqueObject;
pub type UStringSearch = UOpaqueObject;
pub type UText = UOpaqueObject;
pub type USpoofChecker = UOpaqueObject;
pub type USpoofCheckResult = UOpaqueObject;
pub type USet = UOpaqueObject;
/// `UDate`: milliseconds since 1970 (UTC).
pub type UDate = f64;

/// `UBRK_DONE` and `USEARCH_DONE`.
pub const UBRK_DONE: i32 = -1;
pub const USEARCH_DONE: i32 = -1;
/// `UBRK_CHARACTER`.
pub const UBRK_CHARACTER: c_int = 0;

unsafe extern "C" {
    pub fn udata_setCommonData(data_pointer: *const c_void, error_code: *mut UErrorCode);
    pub fn u_errorName(error_code: UErrorCode) -> *const c_char;

    // uloc.h
    pub fn uloc_getDefault() -> *const c_char;
    pub fn uloc_setDefault(locale_id: *const c_char, error_code: *mut UErrorCode);
    pub fn uloc_canonicalize(
        locale_id: *const c_char,
        name_buffer: *mut c_char,
        name_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_getName(
        locale_id: *const c_char,
        name_buffer: *mut c_char,
        name_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_getLanguage(
        locale_id: *const c_char,
        name_buffer: *mut c_char,
        name_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_getScript(
        locale_id: *const c_char,
        name_buffer: *mut c_char,
        name_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_getCountry(
        locale_id: *const c_char,
        name_buffer: *mut c_char,
        name_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_getVariant(
        locale_id: *const c_char,
        name_buffer: *mut c_char,
        name_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_forLanguageTag(
        language_tag: *const c_char,
        locale_buffer: *mut c_char,
        locale_capacity: i32,
        parsed_length: *mut i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_toLanguageTag(
        locale_id: *const c_char,
        tag_buffer: *mut c_char,
        tag_capacity: i32,
        is_strict: UBool,
        error_code: *mut UErrorCode,
    ) -> i32;

    // uenum.h
    pub fn uenum_close(enumeration_pointer: *mut UEnumeration);
    pub fn uenum_count(enumeration_pointer: *mut UEnumeration, error_code: *mut UErrorCode) -> i32;
    pub fn uenum_next(
        enumeration_pointer: *mut UEnumeration,
        result_length: *mut i32,
        error_code: *mut UErrorCode,
    ) -> *const c_char;
    pub fn uenum_unext(
        enumeration_pointer: *mut UEnumeration,
        result_length: *mut i32,
        error_code: *mut UErrorCode,
    ) -> *const UChar;

    // unorm2.h
    pub fn unorm2_getNFCInstance(error_code: *mut UErrorCode) -> *const UNormalizer2;
    pub fn unorm2_getNFDInstance(error_code: *mut UErrorCode) -> *const UNormalizer2;
    pub fn unorm2_getNFKCInstance(error_code: *mut UErrorCode) -> *const UNormalizer2;
    pub fn unorm2_getNFKDInstance(error_code: *mut UErrorCode) -> *const UNormalizer2;
    pub fn unorm2_getNFKCCasefoldInstance(error_code: *mut UErrorCode) -> *const UNormalizer2;
    pub fn unorm2_normalize(
        normalizer_pointer: *const UNormalizer2,
        source_text: *const UChar,
        source_length: i32,
        dest_buffer: *mut UChar,
        dest_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unorm2_isNormalized(
        normalizer_pointer: *const UNormalizer2,
        source_text: *const UChar,
        source_length: i32,
        error_code: *mut UErrorCode,
    ) -> UBool;
    pub fn unorm2_getRawDecomposition(
        normalizer_pointer: *const UNormalizer2,
        code_point: UChar32,
        dest_buffer: *mut UChar,
        dest_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uloc_getISO3Language(locale_id: *const c_char) -> *const c_char;

    // unum.h
    pub fn unum_open(
        format_style: c_int,
        pattern_text: *const UChar,
        pattern_length: i32,
        locale_id: *const c_char,
        parse_error: *mut UParseError,
        error_code: *mut UErrorCode,
    ) -> *mut UNumberFormat;
    pub fn unum_close(number_format: *mut UNumberFormat);
    pub fn unum_clone(
        number_format: *const UNumberFormat,
        error_code: *mut UErrorCode,
    ) -> *mut UNumberFormat;
    pub fn unum_format(
        number_format: *const UNumberFormat,
        number_value: i32,
        result_buffer: *mut UChar,
        result_capacity: i32,
        field_position: *mut c_void,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_formatInt64(
        number_format: *const UNumberFormat,
        number_value: i64,
        result_buffer: *mut UChar,
        result_capacity: i32,
        field_position: *mut c_void,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_formatDouble(
        number_format: *const UNumberFormat,
        number_value: f64,
        result_buffer: *mut UChar,
        result_capacity: i32,
        field_position: *mut c_void,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_formatDoubleCurrency(
        number_format: *const UNumberFormat,
        number_value: f64,
        currency_code: *mut UChar,
        result_buffer: *mut UChar,
        result_capacity: i32,
        field_position: *mut c_void,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_parse(
        number_format: *const UNumberFormat,
        source_text: *const UChar,
        source_length: i32,
        parse_position: *mut i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_parseInt64(
        number_format: *const UNumberFormat,
        source_text: *const UChar,
        source_length: i32,
        parse_position: *mut i32,
        error_code: *mut UErrorCode,
    ) -> i64;
    pub fn unum_parseDouble(
        number_format: *const UNumberFormat,
        source_text: *const UChar,
        source_length: i32,
        parse_position: *mut i32,
        error_code: *mut UErrorCode,
    ) -> f64;
    pub fn unum_parseDoubleCurrency(
        number_format: *const UNumberFormat,
        source_text: *const UChar,
        source_length: i32,
        parse_position: *mut i32,
        currency_buffer: *mut UChar,
        error_code: *mut UErrorCode,
    ) -> f64;
    pub fn unum_getAttribute(number_format: *const UNumberFormat, attribute_kind: c_int) -> i32;
    pub fn unum_setAttribute(
        number_format: *mut UNumberFormat,
        attribute_kind: c_int,
        new_value: i32,
    );
    pub fn unum_getDoubleAttribute(
        number_format: *const UNumberFormat,
        attribute_kind: c_int,
    ) -> f64;
    pub fn unum_setDoubleAttribute(
        number_format: *mut UNumberFormat,
        attribute_kind: c_int,
        new_value: f64,
    );
    pub fn unum_getTextAttribute(
        number_format: *const UNumberFormat,
        attribute_kind: c_int,
        result_buffer: *mut UChar,
        result_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_setTextAttribute(
        number_format: *mut UNumberFormat,
        attribute_kind: c_int,
        new_value: *const UChar,
        value_length: i32,
        error_code: *mut UErrorCode,
    );
    pub fn unum_getSymbol(
        number_format: *const UNumberFormat,
        symbol_kind: c_int,
        result_buffer: *mut UChar,
        result_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_setSymbol(
        number_format: *mut UNumberFormat,
        symbol_kind: c_int,
        new_value: *const UChar,
        value_length: i32,
        error_code: *mut UErrorCode,
    );
    pub fn unum_toPattern(
        number_format: *const UNumberFormat,
        is_localized: UBool,
        result_buffer: *mut UChar,
        result_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn unum_applyPattern(
        number_format: *mut UNumberFormat,
        is_localized: UBool,
        pattern_text: *const UChar,
        pattern_length: i32,
        parse_error: *mut UParseError,
        error_code: *mut UErrorCode,
    );
    pub fn unum_getLocaleByType(
        number_format: *const UNumberFormat,
        locale_kind: c_int,
        error_code: *mut UErrorCode,
    ) -> *const c_char;
    // uchar.h
    pub fn u_isspace(code_point: UChar32) -> UBool;

    // ucol.h
    pub fn ucol_open(locale_id: *const c_char, error_code: *mut UErrorCode) -> *mut UCollator;
    pub fn ucol_close(collator_pointer: *mut UCollator);
    pub fn ucol_strcoll(
        collator_pointer: *const UCollator,
        source_text: *const UChar,
        source_length: i32,
        target_text: *const UChar,
        target_length: i32,
    ) -> c_int;
    pub fn ucol_getAttribute(
        collator_pointer: *const UCollator,
        attribute_kind: c_int,
        error_code: *mut UErrorCode,
    ) -> c_int;
    pub fn ucol_setAttribute(
        collator_pointer: *mut UCollator,
        attribute_kind: c_int,
        attribute_value: c_int,
        error_code: *mut UErrorCode,
    );
    pub fn ucol_getStrength(collator_pointer: *const UCollator) -> c_int;
    pub fn ucol_setStrength(collator_pointer: *mut UCollator, collation_strength: c_int);
    pub fn ucol_getSortKey(
        collator_pointer: *const UCollator,
        source_text: *const UChar,
        source_length: i32,
        result_buffer: *mut u8,
        result_capacity: i32,
    ) -> i32;
    pub fn ucol_getLocaleByType(
        collator_pointer: *const UCollator,
        locale_kind: c_int,
        error_code: *mut UErrorCode,
    ) -> *const c_char;
    // udat.h
    pub fn udat_open(
        time_style: c_int,
        date_style: c_int,
        locale_id: *const c_char,
        zone_id: *const UChar,
        zone_id_length: i32,
        pattern_text: *const UChar,
        pattern_length: i32,
        error_code: *mut UErrorCode,
    ) -> *mut UDateFormat;
    pub fn udat_close(date_format: *mut UDateFormat);
    pub fn udat_clone(
        date_format: *const UDateFormat,
        error_code: *mut UErrorCode,
    ) -> *mut UDateFormat;
    pub fn udat_format(
        date_format: *const UDateFormat,
        date_value: UDate,
        result_buffer: *mut UChar,
        result_capacity: i32,
        field_position: *mut c_void,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn udat_parse(
        date_format: *const UDateFormat,
        source_text: *const UChar,
        source_length: i32,
        parse_position: *mut i32,
        error_code: *mut UErrorCode,
    ) -> UDate;
    pub fn udat_parseCalendar(
        date_format: *const UDateFormat,
        calendar_pointer: *mut UCalendar,
        source_text: *const UChar,
        source_length: i32,
        parse_position: *mut i32,
        error_code: *mut UErrorCode,
    );
    pub fn udat_toPattern(
        date_format: *const UDateFormat,
        is_localized: UBool,
        result_buffer: *mut UChar,
        result_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn udat_applyPattern(
        date_format: *mut UDateFormat,
        is_localized: UBool,
        pattern_text: *const UChar,
        pattern_length: i32,
    );
    pub fn udat_getLocaleByType(
        date_format: *const UDateFormat,
        locale_kind: c_int,
        error_code: *mut UErrorCode,
    ) -> *const c_char;
    pub fn udat_setLenient(date_format: *mut UDateFormat, is_lenient: UBool);
    pub fn udat_isLenient(date_format: *const UDateFormat) -> UBool;
    pub fn udat_getCalendar(date_format: *const UDateFormat) -> *const UCalendar;
    pub fn udat_setCalendar(date_format: *mut UDateFormat, calendar_pointer: *const UCalendar);

    // ucal.h
    pub fn ucal_open(
        zone_id: *const UChar,
        zone_id_length: i32,
        locale_id: *const c_char,
        calendar_type: c_int,
        error_code: *mut UErrorCode,
    ) -> *mut UCalendar;
    pub fn ucal_close(calendar_pointer: *mut UCalendar);
    pub fn ucal_clone(
        calendar_pointer: *const UCalendar,
        error_code: *mut UErrorCode,
    ) -> *mut UCalendar;
    pub fn ucal_setDateTime(
        calendar_pointer: *mut UCalendar,
        year_value: i32,
        month_value: i32,
        day_value: i32,
        hour_value: i32,
        minute_value: i32,
        second_value: i32,
        error_code: *mut UErrorCode,
    );
    pub fn ucal_getMillis(calendar_pointer: *const UCalendar, error_code: *mut UErrorCode)
    -> UDate;
    pub fn ucal_get(
        calendar_pointer: *const UCalendar,
        field_kind: c_int,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn ucal_inDaylightTime(
        calendar_pointer: *const UCalendar,
        error_code: *mut UErrorCode,
    ) -> UBool;
    pub fn ucal_getTimeZoneID(
        calendar_pointer: *const UCalendar,
        result_buffer: *mut UChar,
        result_capacity: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn ucal_setTimeZone(
        calendar_pointer: *mut UCalendar,
        zone_id: *const UChar,
        zone_id_length: i32,
        error_code: *mut UErrorCode,
    );
    pub fn ucal_getCanonicalTimeZoneID(
        zone_id: *const UChar,
        zone_id_length: i32,
        result_buffer: *mut UChar,
        result_capacity: i32,
        is_system_id: *mut UBool,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn utrans_openU(
        transliterator_id: *const UChar,
        id_length: i32,
        trans_direction: c_int,
        rule_items: *const UChar,
        rule_length: i32,
        parse_error: *mut UParseError,
        error_code: *mut UErrorCode,
    ) -> *mut UTransliterator;
    pub fn utrans_openInverse(
        transliterator_pointer: *const UTransliterator,
        error_code: *mut UErrorCode,
    ) -> *mut UTransliterator;
    pub fn utrans_clone(
        transliterator_pointer: *const UTransliterator,
        error_code: *mut UErrorCode,
    ) -> *mut UTransliterator;
    pub fn utrans_close(transliterator_pointer: *mut UTransliterator);
    pub fn utrans_getUnicodeID(
        transliterator_pointer: *const UTransliterator,
        result_length: *mut i32,
    ) -> *const UChar;
    pub fn utrans_openIDs(error_code: *mut UErrorCode) -> *mut UEnumeration;
    pub fn utrans_transUChars(
        transliterator_pointer: *const UTransliterator,
        text_items: *mut UChar,
        text_length: *mut i32,
        text_capacity: i32,
        start_index: i32,
        limit_index: *mut i32,
        error_code: *mut UErrorCode,
    );
    pub fn uidna_openUTS46(idna_options: u32, error_code: *mut UErrorCode) -> *mut UIDNA;
    pub fn uidna_close(idna_pointer: *mut UIDNA);
    pub fn uidna_nameToASCII_UTF8(
        idna_pointer: *const UIDNA,
        domain_name: *const c_char,
        name_length: i32,
        result_buffer: *mut c_char,
        result_capacity: i32,
        idna_info: *mut UIDNAInfo,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uidna_nameToUnicodeUTF8(
        idna_pointer: *const UIDNA,
        domain_name: *const c_char,
        name_length: i32,
        result_buffer: *mut c_char,
        result_capacity: i32,
        idna_info: *mut UIDNAInfo,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn ubrk_open(
        break_kind: c_int,
        locale_name: *const c_char,
        text_items: *const UChar,
        text_length: i32,
        error_code: *mut UErrorCode,
    ) -> *mut UBreakIterator;
    pub fn ubrk_clone(
        break_iterator: *const UBreakIterator,
        error_code: *mut UErrorCode,
    ) -> *mut UBreakIterator;
    pub fn ubrk_close(break_iterator: *mut UBreakIterator);
    pub fn ubrk_setText(
        break_iterator: *mut UBreakIterator,
        text_items: *const UChar,
        text_length: i32,
        error_code: *mut UErrorCode,
    );
    pub fn ubrk_setUText(
        break_iterator: *mut UBreakIterator,
        unicode_text: *mut UText,
        error_code: *mut UErrorCode,
    );
    pub fn ubrk_current(break_iterator: *const UBreakIterator) -> i32;
    pub fn ubrk_next(break_iterator: *mut UBreakIterator) -> i32;
    pub fn ubrk_previous(break_iterator: *mut UBreakIterator) -> i32;
    pub fn ubrk_first(break_iterator: *mut UBreakIterator) -> i32;
    pub fn ubrk_last(break_iterator: *mut UBreakIterator) -> i32;
    pub fn ubrk_following(break_iterator: *mut UBreakIterator, text_offset: i32) -> i32;
    pub fn ubrk_isBoundary(break_iterator: *mut UBreakIterator, text_offset: i32) -> UBool;
    pub fn utext_openUTF8(
        unicode_text: *mut UText,
        text_bytes: *const c_char,
        text_length: i64,
        error_code: *mut UErrorCode,
    ) -> *mut UText;
    pub fn utext_close(unicode_text: *mut UText) -> *mut UText;
    pub fn usearch_open(
        pattern_items: *const UChar,
        pattern_length: i32,
        text_items: *const UChar,
        text_length: i32,
        locale_name: *const c_char,
        break_iterator: *mut UBreakIterator,
        error_code: *mut UErrorCode,
    ) -> *mut UStringSearch;
    pub fn usearch_close(string_search: *mut UStringSearch);
    pub fn usearch_getCollator(string_search: *const UStringSearch) -> *mut UCollator;
    pub fn usearch_reset(string_search: *mut UStringSearch);
    pub fn usearch_setOffset(
        string_search: *mut UStringSearch,
        search_position: i32,
        error_code: *mut UErrorCode,
    );
    pub fn usearch_next(string_search: *mut UStringSearch, error_code: *mut UErrorCode) -> i32;
    pub fn usearch_last(string_search: *mut UStringSearch, error_code: *mut UErrorCode) -> i32;
    pub fn u_countChar32(text_items: *const UChar, text_length: i32) -> i32;
    // uspoof.h
    pub fn uspoof_open(error_code: *mut UErrorCode) -> *mut USpoofChecker;
    pub fn uspoof_clone(
        spoof_checker: *const USpoofChecker,
        error_code: *mut UErrorCode,
    ) -> *mut USpoofChecker;
    pub fn uspoof_close(spoof_checker: *mut USpoofChecker);
    pub fn uspoof_setChecks(
        spoof_checker: *mut USpoofChecker,
        check_flags: i32,
        error_code: *mut UErrorCode,
    );
    pub fn uspoof_setRestrictionLevel(spoof_checker: *mut USpoofChecker, restriction_level: c_int);
    pub fn uspoof_setAllowedLocales(
        spoof_checker: *mut USpoofChecker,
        locale_list: *const c_char,
        error_code: *mut UErrorCode,
    );
    pub fn uspoof_setAllowedChars(
        spoof_checker: *mut USpoofChecker,
        char_set: *const USet,
        error_code: *mut UErrorCode,
    );
    pub fn uspoof_check2UTF8(
        spoof_checker: *const USpoofChecker,
        id_bytes: *const c_char,
        id_length: i32,
        check_result: *mut USpoofCheckResult,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uspoof_areConfusableUTF8(
        spoof_checker: *const USpoofChecker,
        first_bytes: *const c_char,
        first_length: i32,
        second_bytes: *const c_char,
        second_length: i32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uspoof_openCheckResult(error_code: *mut UErrorCode) -> *mut USpoofCheckResult;
    pub fn uspoof_closeCheckResult(check_result: *mut USpoofCheckResult);
    pub fn uspoof_getCheckResultChecks(
        check_result: *const USpoofCheckResult,
        error_code: *mut UErrorCode,
    ) -> i32;

    // uset.h
    pub fn uset_openEmpty() -> *mut USet;
    pub fn uset_close(char_set: *mut USet);
    pub fn uset_applyPattern(
        char_set: *mut USet,
        pattern_items: *const UChar,
        pattern_length: i32,
        pattern_options: u32,
        error_code: *mut UErrorCode,
    ) -> i32;
    pub fn uset_compact(char_set: *mut USet);
}
