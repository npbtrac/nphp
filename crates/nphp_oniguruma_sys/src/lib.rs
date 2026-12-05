//! Oniguruma 6.9.10, the regular expression library of PHP's
//! `mb_ereg*()` functions (php-src's `ext/mbstring/php_mbregex.c`),
//! built by `build.rs` and linked statically. PHP links the system's
//! Oniguruma; nphp bundles the release the reference PHP links, so
//! patterns compile and match, and errors read, exactly as there.
//!
//! The C functions are declared with their `oniguruma.h` names and types;
//! [`CompiledRegex`] and [`MatchRegion`] wrap a compiled pattern and a
//! match's group offsets so the extension never touches a C pointer. To
//! update Oniguruma, see `README.md`.

#![allow(non_camel_case_types, non_upper_case_globals)]

use std::ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void};
use std::sync::Once;

/// `ONIG_OPTION_*` (`oniguruma.h`).
pub const ONIG_OPTION_NONE: u32 = 0;
pub const ONIG_OPTION_IGNORECASE: u32 = 1;
pub const ONIG_OPTION_EXTEND: u32 = ONIG_OPTION_IGNORECASE << 1;
pub const ONIG_OPTION_MULTILINE: u32 = ONIG_OPTION_EXTEND << 1;
pub const ONIG_OPTION_SINGLELINE: u32 = ONIG_OPTION_MULTILINE << 1;
pub const ONIG_OPTION_FIND_LONGEST: u32 = ONIG_OPTION_SINGLELINE << 1;
pub const ONIG_OPTION_FIND_NOT_EMPTY: u32 = ONIG_OPTION_FIND_LONGEST << 1;

/// The result codes (`oniguruma.h`): a search that found nothing, and
/// success.
pub const ONIG_NORMAL: i32 = 0;
pub const ONIG_MISMATCH: i32 = -1;

/// An encoding of Oniguruma's (`ONIG_ENCODING_*`). KOI8 is left out, as
/// `libonig` doesn't build `koi8.c` (php-src's `PHP_ONIG_BAD_KOI8_ENTRY`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegexEncoding {
    EucJp,
    Utf8,
    Utf16Be,
    Utf16Le,
    Utf32Be,
    Utf32Le,
    ShiftJis,
    BigFive,
    EucCn,
    EucTw,
    EucKr,
    Koi8R,
    Iso8859_1,
    Iso8859_2,
    Iso8859_3,
    Iso8859_4,
    Iso8859_5,
    Iso8859_6,
    Iso8859_7,
    Iso8859_8,
    Iso8859_9,
    Iso8859_10,
    Iso8859_11,
    Iso8859_13,
    Iso8859_14,
    Iso8859_15,
    Iso8859_16,
    UsAscii,
}

/// A pattern syntax of Oniguruma's (`ONIG_SYNTAX_*`), those PHP's options
/// name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegexSyntax {
    JavaSyntax,
    GnuRegex,
    GrepSyntax,
    EmacsSyntax,
    RubySyntax,
    PerlSyntax,
    PosixBasic,
    PosixExtended,
}

/// The match limits of one search (`OnigMatchParam`); `None` keeps
/// Oniguruma's default.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MatchLimit {
    pub stack_limit: Option<u32>,
    pub retry_limit: Option<u32>,
}

/// A compiled pattern (`OnigRegex`), freed when dropped.
pub struct CompiledRegex {
    regex_pointer: *mut OnigRegexType,
}

/// A text to search, kept with NUL bytes after its end: Oniguruma reads
/// a character's bytes by its first byte's length, so a truncated
/// character at the end of a text that isn't valid in the encoding reads
/// those NUL bytes rather than past the buffer.
pub struct SubjectText {
    padded_bytes: Vec<u8>,
    text_length: usize,
}

/// The group offsets of a search (`OnigRegion`), freed when dropped.
pub struct MatchRegion {
    region_pointer: *mut OnigRegion,
}

/// Oniguruma's version, as `onig_version()` gives it ("6.9.10").
pub fn get_library_version() -> &'static str {
    // SAFETY: a static NUL-terminated string.
    unsafe { CStr::from_ptr(onig_version()) }
        .to_str()
        .unwrap_or("")
}

/// The message of an error code, as `onig_error_code_to_str()` writes it
/// without error details (the search errors php-src reports).
pub fn describe_error_code(error_code: i32) -> String {
    let mut message_buffer = [0u8; ONIG_MAX_ERROR_MESSAGE_LEN];
    // SAFETY: the buffer holds ONIG_MAX_ERROR_MESSAGE_LEN bytes, the most
    // Oniguruma writes; codes that need details aren't search errors and
    // read none but a null pointer.
    unsafe {
        onig_error_code_to_str(
            message_buffer.as_mut_ptr(),
            error_code,
            std::ptr::null::<OnigErrorInfo>(),
        );
    }
    read_message_buffer(&message_buffer)
}

impl CompiledRegex {
    /// `onig_new()`: the pattern compiled, or the message of
    /// `onig_error_code_to_str()` with the error details.
    pub fn compile_pattern(
        pattern_bytes: &[u8],
        option_flags: u32,
        regex_encoding: RegexEncoding,
        regex_syntax: RegexSyntax,
    ) -> Result<CompiledRegex, String> {
        initialize_library();
        let mut regex_pointer: *mut OnigRegexType = std::ptr::null_mut();
        let mut error_info = OnigErrorInfo {
            enc: std::ptr::null(),
            par: std::ptr::null_mut(),
            par_end: std::ptr::null_mut(),
        };
        let pattern_text = SubjectText::create_subject(pattern_bytes);
        let pattern_range = pattern_text.get_text_bytes().as_ptr_range();
        // SAFETY: the pattern is read between its two ends (and its
        // padding); the encoding and syntax are Oniguruma's static tables.
        let error_code = unsafe {
            onig_new(
                &mut regex_pointer,
                pattern_range.start,
                pattern_range.end,
                option_flags,
                find_encoding_pointer(regex_encoding),
                find_syntax_pointer(regex_syntax),
                &mut error_info,
            )
        };
        if error_code != ONIG_NORMAL {
            let mut message_buffer = [0u8; ONIG_MAX_ERROR_MESSAGE_LEN];
            // SAFETY: the buffer holds the most Oniguruma writes; the
            // details point into the pattern, still alive.
            unsafe {
                onig_error_code_to_str(
                    message_buffer.as_mut_ptr(),
                    error_code,
                    &error_info as *const OnigErrorInfo,
                );
            }
            return Err(read_message_buffer(&message_buffer));
        }
        if regex_pointer.is_null() {
            return Err(describe_error_code(ONIGERR_MEMORY));
        }
        Ok(CompiledRegex { regex_pointer })
    }

    /// Whether the pattern was compiled with these options, encoding and
    /// syntax (`onig_get_options()`, `onig_get_encoding()`,
    /// `onig_get_syntax()`), as php-src's cache asks.
    pub fn is_compiled_with(
        &self,
        option_flags: u32,
        regex_encoding: RegexEncoding,
        regex_syntax: RegexSyntax,
    ) -> bool {
        // SAFETY: a live compiled pattern.
        unsafe {
            onig_get_options(self.regex_pointer) == option_flags
                && std::ptr::eq(
                    onig_get_encoding(self.regex_pointer),
                    find_encoding_pointer(regex_encoding),
                )
                && std::ptr::eq(
                    onig_get_syntax(self.regex_pointer),
                    find_syntax_pointer(regex_syntax),
                )
        }
    }

    /// `onig_search_with_param()` from `start_offset` to the end of
    /// `subject_bytes`: the offset of the match, [`ONIG_MISMATCH`], or an
    /// error code (-2 and below). The groups go to `match_region`.
    pub fn search_text(
        &self,
        subject_text: &SubjectText,
        start_offset: usize,
        match_limit: MatchLimit,
        match_region: &mut MatchRegion,
    ) -> i32 {
        let subject_bytes = subject_text.get_text_bytes();
        if start_offset > subject_bytes.len() {
            // What Oniguruma answers for a start past the end.
            return ONIG_MISMATCH;
        }
        let subject_range = subject_bytes.as_ptr_range();
        let match_param = MatchParam::create_param(match_limit);
        // SAFETY: start and range lie within the subject; the region and
        // the match parameters are live.
        unsafe {
            onig_search_with_param(
                self.regex_pointer,
                subject_range.start,
                subject_range.end,
                subject_range.start.add(start_offset),
                subject_range.end,
                match_region.region_pointer,
                ONIG_OPTION_NONE,
                match_param.param_pointer,
            )
        }
    }

    /// `onig_match_with_param()` at the start of `subject_bytes`, without
    /// groups: the length of the match, [`ONIG_MISMATCH`] or an error code.
    pub fn match_text(&self, subject_text: &SubjectText, match_limit: MatchLimit) -> i32 {
        let subject_range = subject_text.get_text_bytes().as_ptr_range();
        let match_param = MatchParam::create_param(match_limit);
        // SAFETY: the subject lies between its ends; a null region is
        // allowed.
        unsafe {
            onig_match_with_param(
                self.regex_pointer,
                subject_range.start,
                subject_range.end,
                subject_range.start,
                std::ptr::null_mut(),
                ONIG_OPTION_NONE,
                match_param.param_pointer,
            )
        }
    }

    /// `onig_number_of_names()`.
    pub fn count_group_names(&self) -> usize {
        // SAFETY: a live compiled pattern.
        usize::try_from(unsafe { onig_number_of_names(self.regex_pointer) }).unwrap_or(0)
    }

    /// The group names in `onig_foreach_name()`'s order.
    pub fn collect_group_names(&self) -> Vec<Vec<u8>> {
        let mut name_items: Vec<Vec<u8>> = Vec::new();
        // SAFETY: the callback gets `name_items` back as its argument, and
        // only while `onig_foreach_name()` runs.
        unsafe {
            onig_foreach_name(
                self.regex_pointer,
                collect_name_item,
                (&mut name_items as *mut Vec<Vec<u8>>).cast(),
            );
        }
        name_items
    }

    /// `onig_name_to_backref_number()`: the group a name refers to (the
    /// last one that matched in `match_region`, for a name used twice), or
    /// a negative error code.
    pub fn find_name_group(&self, group_name: &[u8], match_region: &MatchRegion) -> i32 {
        let name_range = group_name.as_ptr_range();
        // SAFETY: the name lies between its ends; the region is live.
        unsafe {
            onig_name_to_backref_number(
                self.regex_pointer,
                name_range.start,
                name_range.end,
                match_region.region_pointer,
            )
        }
    }

    /// `onig_noname_group_capture_is_active()`: whether plain groups
    /// capture (they don't once the pattern names a group).
    pub fn is_noname_capture_active(&self) -> bool {
        // SAFETY: a live compiled pattern.
        unsafe { onig_noname_group_capture_is_active(self.regex_pointer) != 0 }
    }
}

impl Drop for CompiledRegex {
    fn drop(&mut self) {
        // SAFETY: the pattern is freed once, here.
        unsafe { onig_free(self.regex_pointer) }
    }
}

impl std::fmt::Debug for CompiledRegex {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CompiledRegex")
    }
}

impl SubjectText {
    pub fn create_subject(text_bytes: &[u8]) -> SubjectText {
        let mut padded_bytes = Vec::with_capacity(text_bytes.len() + SUBJECT_PADDING_LENGTH);
        padded_bytes.extend_from_slice(text_bytes);
        padded_bytes.resize(text_bytes.len() + SUBJECT_PADDING_LENGTH, 0);
        SubjectText {
            padded_bytes,
            text_length: text_bytes.len(),
        }
    }

    /// The text, without its padding.
    pub fn get_text_bytes(&self) -> &[u8] {
        &self.padded_bytes[..self.text_length]
    }
}

impl MatchRegion {
    /// `onig_region_new()`.
    pub fn create_region() -> MatchRegion {
        // SAFETY: allocates an empty region.
        let region_pointer = unsafe { onig_region_new() };
        assert!(!region_pointer.is_null(), "Oniguruma is out of memory");
        MatchRegion { region_pointer }
    }

    /// How many groups the last search filled in (`num_regs`), group 0
    /// (the whole match) included.
    pub fn count_groups(&self) -> usize {
        // SAFETY: a live region.
        usize::try_from(unsafe { (*self.region_pointer).num_regs }).unwrap_or(0)
    }

    /// The start and end offsets of a group (`beg[]`, `end[]`), -1 for a
    /// group that didn't match.
    pub fn get_group_span(&self, group_index: usize) -> (i32, i32) {
        if group_index >= self.count_groups() {
            return (-1, -1);
        }
        // SAFETY: the index is below `num_regs`, the size of both arrays.
        unsafe {
            let region_value = &*self.region_pointer;
            (
                *region_value.beg.add(group_index),
                *region_value.end.add(group_index),
            )
        }
    }
}

impl Default for MatchRegion {
    fn default() -> Self {
        Self::create_region()
    }
}

impl Drop for MatchRegion {
    fn drop(&mut self) {
        // SAFETY: the region is freed once, here, with its arrays.
        unsafe { onig_region_free(self.region_pointer, 1) }
    }
}

impl std::fmt::Debug for MatchRegion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MatchRegion")
    }
}

/// `ONIG_MAX_ERROR_MESSAGE_LEN`.
const ONIG_MAX_ERROR_MESSAGE_LEN: usize = 90;

/// The NUL bytes after a [`SubjectText`]: more than the longest
/// character of any encoding (4 bytes).
const SUBJECT_PADDING_LENGTH: usize = 8;

/// `ONIGERR_MEMORY`.
const ONIGERR_MEMORY: i32 = -5;

/// The match parameters of one search, freed when dropped.
struct MatchParam {
    param_pointer: *mut OnigMatchParam,
}

impl MatchParam {
    /// `onig_new_match_param()` with php-src's limits.
    fn create_param(match_limit: MatchLimit) -> MatchParam {
        // SAFETY: allocates and initializes the parameters.
        unsafe {
            let param_pointer = onig_new_match_param();
            assert!(!param_pointer.is_null(), "Oniguruma is out of memory");
            onig_initialize_match_param(param_pointer);
            if let Some(stack_limit) = match_limit.stack_limit {
                onig_set_match_stack_limit_size_of_match_param(param_pointer, stack_limit);
            }
            if let Some(retry_limit) = match_limit.retry_limit {
                onig_set_retry_limit_in_match_of_match_param(
                    param_pointer,
                    c_ulong::from(retry_limit),
                );
            }
            MatchParam { param_pointer }
        }
    }
}

impl Drop for MatchParam {
    fn drop(&mut self) {
        // SAFETY: the parameters are freed once, here.
        unsafe { onig_free_match_param(self.param_pointer) }
    }
}

/// `onig_init()` once for the process, as php-src's `MINIT` calls it.
fn initialize_library() {
    static LIBRARY_INIT: Once = Once::new();
    LIBRARY_INIT.call_once(|| {
        // SAFETY: initializes Oniguruma's tables, once.
        unsafe {
            onig_init();
        }
    });
}

/// The text of a message buffer up to its NUL.
fn read_message_buffer(message_buffer: &[u8]) -> String {
    let text_end = message_buffer
        .iter()
        .position(|message_byte| *message_byte == 0)
        .unwrap_or(message_buffer.len());
    String::from_utf8_lossy(&message_buffer[..text_end]).into_owned()
}

/// `onig_foreach_name()`'s callback: keeps the name.
unsafe extern "C" fn collect_name_item(
    name_start: *const u8,
    name_end: *const u8,
    _group_count: c_int,
    _group_numbers: *mut c_int,
    _regex_pointer: *mut OnigRegexType,
    name_list: *mut c_void,
) -> c_int {
    // SAFETY: the name lies between its ends, and the argument is the
    // vector `collect_group_names()` passed.
    unsafe {
        let name_length = usize::try_from(name_end.offset_from(name_start)).unwrap_or(0);
        let name_items = &mut *name_list.cast::<Vec<Vec<u8>>>();
        name_items.push(std::slice::from_raw_parts(name_start, name_length).to_vec());
    }
    0
}

fn find_encoding_pointer(regex_encoding: RegexEncoding) -> *const OnigEncodingType {
    match regex_encoding {
        RegexEncoding::EucJp => &raw const OnigEncodingEUC_JP,
        RegexEncoding::Utf8 => &raw const OnigEncodingUTF8,
        RegexEncoding::Utf16Be => &raw const OnigEncodingUTF16_BE,
        RegexEncoding::Utf16Le => &raw const OnigEncodingUTF16_LE,
        RegexEncoding::Utf32Be => &raw const OnigEncodingUTF32_BE,
        RegexEncoding::Utf32Le => &raw const OnigEncodingUTF32_LE,
        RegexEncoding::ShiftJis => &raw const OnigEncodingSJIS,
        RegexEncoding::BigFive => &raw const OnigEncodingBIG5,
        RegexEncoding::EucCn => &raw const OnigEncodingEUC_CN,
        RegexEncoding::EucTw => &raw const OnigEncodingEUC_TW,
        RegexEncoding::EucKr => &raw const OnigEncodingEUC_KR,
        RegexEncoding::Koi8R => &raw const OnigEncodingKOI8_R,
        RegexEncoding::Iso8859_1 => &raw const OnigEncodingISO_8859_1,
        RegexEncoding::Iso8859_2 => &raw const OnigEncodingISO_8859_2,
        RegexEncoding::Iso8859_3 => &raw const OnigEncodingISO_8859_3,
        RegexEncoding::Iso8859_4 => &raw const OnigEncodingISO_8859_4,
        RegexEncoding::Iso8859_5 => &raw const OnigEncodingISO_8859_5,
        RegexEncoding::Iso8859_6 => &raw const OnigEncodingISO_8859_6,
        RegexEncoding::Iso8859_7 => &raw const OnigEncodingISO_8859_7,
        RegexEncoding::Iso8859_8 => &raw const OnigEncodingISO_8859_8,
        RegexEncoding::Iso8859_9 => &raw const OnigEncodingISO_8859_9,
        RegexEncoding::Iso8859_10 => &raw const OnigEncodingISO_8859_10,
        RegexEncoding::Iso8859_11 => &raw const OnigEncodingISO_8859_11,
        RegexEncoding::Iso8859_13 => &raw const OnigEncodingISO_8859_13,
        RegexEncoding::Iso8859_14 => &raw const OnigEncodingISO_8859_14,
        RegexEncoding::Iso8859_15 => &raw const OnigEncodingISO_8859_15,
        RegexEncoding::Iso8859_16 => &raw const OnigEncodingISO_8859_16,
        RegexEncoding::UsAscii => &raw const OnigEncodingASCII,
    }
}

fn find_syntax_pointer(regex_syntax: RegexSyntax) -> *const OnigSyntaxType {
    match regex_syntax {
        RegexSyntax::JavaSyntax => &raw const OnigSyntaxJava,
        RegexSyntax::GnuRegex => &raw const OnigSyntaxGnuRegex,
        RegexSyntax::GrepSyntax => &raw const OnigSyntaxGrep,
        RegexSyntax::EmacsSyntax => &raw const OnigSyntaxEmacs,
        RegexSyntax::RubySyntax => &raw const OnigSyntaxRuby,
        RegexSyntax::PerlSyntax => &raw const OnigSyntaxPerl,
        RegexSyntax::PosixBasic => &raw const OnigSyntaxPosixBasic,
        RegexSyntax::PosixExtended => &raw const OnigSyntaxPosixExtended,
    }
}

/// `OnigEncodingType`, opaque.
#[repr(C)]
struct OnigEncodingType {
    _opaque_data: [u8; 0],
}

/// `OnigSyntaxType`, opaque.
#[repr(C)]
struct OnigSyntaxType {
    _opaque_data: [u8; 0],
}

/// `OnigRegexType` (`regex_t`), opaque.
#[repr(C)]
struct OnigRegexType {
    _opaque_data: [u8; 0],
}

/// `OnigMatchParam`, opaque.
#[repr(C)]
struct OnigMatchParam {
    _opaque_data: [u8; 0],
}

/// `OnigRegion` (`struct re_registers`).
#[repr(C)]
#[allow(dead_code)]
struct OnigRegion {
    allocated: c_int,
    num_regs: c_int,
    beg: *mut c_int,
    end: *mut c_int,
    history_root: *mut c_void,
}

/// `OnigErrorInfo`.
#[repr(C)]
#[allow(dead_code)]
struct OnigErrorInfo {
    enc: *const OnigEncodingType,
    par: *mut u8,
    par_end: *mut u8,
}

type OnigNameCallback = unsafe extern "C" fn(
    *const u8,
    *const u8,
    c_int,
    *mut c_int,
    *mut OnigRegexType,
    *mut c_void,
) -> c_int;

unsafe extern "C" {
    static OnigEncodingASCII: OnigEncodingType;
    static OnigEncodingISO_8859_1: OnigEncodingType;
    static OnigEncodingISO_8859_2: OnigEncodingType;
    static OnigEncodingISO_8859_3: OnigEncodingType;
    static OnigEncodingISO_8859_4: OnigEncodingType;
    static OnigEncodingISO_8859_5: OnigEncodingType;
    static OnigEncodingISO_8859_6: OnigEncodingType;
    static OnigEncodingISO_8859_7: OnigEncodingType;
    static OnigEncodingISO_8859_8: OnigEncodingType;
    static OnigEncodingISO_8859_9: OnigEncodingType;
    static OnigEncodingISO_8859_10: OnigEncodingType;
    static OnigEncodingISO_8859_11: OnigEncodingType;
    static OnigEncodingISO_8859_13: OnigEncodingType;
    static OnigEncodingISO_8859_14: OnigEncodingType;
    static OnigEncodingISO_8859_15: OnigEncodingType;
    static OnigEncodingISO_8859_16: OnigEncodingType;
    static OnigEncodingUTF8: OnigEncodingType;
    static OnigEncodingUTF16_BE: OnigEncodingType;
    static OnigEncodingUTF16_LE: OnigEncodingType;
    static OnigEncodingUTF32_BE: OnigEncodingType;
    static OnigEncodingUTF32_LE: OnigEncodingType;
    static OnigEncodingEUC_JP: OnigEncodingType;
    static OnigEncodingEUC_TW: OnigEncodingType;
    static OnigEncodingEUC_KR: OnigEncodingType;
    static OnigEncodingEUC_CN: OnigEncodingType;
    static OnigEncodingSJIS: OnigEncodingType;
    static OnigEncodingKOI8_R: OnigEncodingType;
    static OnigEncodingBIG5: OnigEncodingType;

    static OnigSyntaxPosixBasic: OnigSyntaxType;
    static OnigSyntaxPosixExtended: OnigSyntaxType;
    static OnigSyntaxEmacs: OnigSyntaxType;
    static OnigSyntaxGrep: OnigSyntaxType;
    static OnigSyntaxGnuRegex: OnigSyntaxType;
    static OnigSyntaxJava: OnigSyntaxType;
    static OnigSyntaxPerl: OnigSyntaxType;
    static OnigSyntaxRuby: OnigSyntaxType;

    fn onig_init() -> c_int;
    fn onig_version() -> *const c_char;
    fn onig_error_code_to_str(message_buffer: *mut u8, error_code: c_int, ...) -> c_int;
    fn onig_new(
        regex_pointer: *mut *mut OnigRegexType,
        pattern_start: *const u8,
        pattern_end: *const u8,
        option_flags: c_uint,
        regex_encoding: *const OnigEncodingType,
        regex_syntax: *const OnigSyntaxType,
        error_info: *mut OnigErrorInfo,
    ) -> c_int;
    fn onig_free(regex_pointer: *mut OnigRegexType);
    fn onig_get_options(regex_pointer: *mut OnigRegexType) -> c_uint;
    fn onig_get_encoding(regex_pointer: *mut OnigRegexType) -> *const OnigEncodingType;
    fn onig_get_syntax(regex_pointer: *mut OnigRegexType) -> *const OnigSyntaxType;
    fn onig_search_with_param(
        regex_pointer: *mut OnigRegexType,
        subject_start: *const u8,
        subject_end: *const u8,
        search_start: *const u8,
        search_range: *const u8,
        region_pointer: *mut OnigRegion,
        option_flags: c_uint,
        param_pointer: *mut OnigMatchParam,
    ) -> c_int;
    fn onig_match_with_param(
        regex_pointer: *mut OnigRegexType,
        subject_start: *const u8,
        subject_end: *const u8,
        match_start: *const u8,
        region_pointer: *mut OnigRegion,
        option_flags: c_uint,
        param_pointer: *mut OnigMatchParam,
    ) -> c_int;
    fn onig_region_new() -> *mut OnigRegion;
    fn onig_region_free(region_pointer: *mut OnigRegion, free_self: c_int);
    fn onig_number_of_names(regex_pointer: *mut OnigRegexType) -> c_int;
    fn onig_foreach_name(
        regex_pointer: *mut OnigRegexType,
        name_callback: OnigNameCallback,
        callback_argument: *mut c_void,
    ) -> c_int;
    fn onig_name_to_backref_number(
        regex_pointer: *mut OnigRegexType,
        name_start: *const u8,
        name_end: *const u8,
        region_pointer: *mut OnigRegion,
    ) -> c_int;
    fn onig_noname_group_capture_is_active(regex_pointer: *mut OnigRegexType) -> c_int;
    fn onig_new_match_param() -> *mut OnigMatchParam;
    fn onig_free_match_param(param_pointer: *mut OnigMatchParam);
    fn onig_initialize_match_param(param_pointer: *mut OnigMatchParam) -> c_int;
    fn onig_set_match_stack_limit_size_of_match_param(
        param_pointer: *mut OnigMatchParam,
        stack_limit: c_uint,
    ) -> c_int;
    fn onig_set_retry_limit_in_match_of_match_param(
        param_pointer: *mut OnigMatchParam,
        retry_limit: c_ulong,
    ) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compile_and_search() {
        assert_eq!(get_library_version(), "6.9.10");
        let compiled_regex = CompiledRegex::compile_pattern(
            "(?<word>b+)".as_bytes(),
            ONIG_OPTION_NONE,
            RegexEncoding::Utf8,
            RegexSyntax::RubySyntax,
        )
        .expect("a valid pattern");
        let mut match_region = MatchRegion::create_region();
        let subject_text = SubjectText::create_subject(b"abbc");
        let match_offset =
            compiled_regex.search_text(&subject_text, 0, MatchLimit::default(), &mut match_region);
        assert_eq!(match_offset, 1);
        assert_eq!(match_region.get_group_span(1), (1, 3));
        assert_eq!(compiled_regex.collect_group_names(), [b"word".to_vec()]);
        assert_eq!(compiled_regex.find_name_group(b"word", &match_region), 1);
        assert_eq!(
            compiled_regex.search_text(&subject_text, 5, MatchLimit::default(), &mut match_region),
            ONIG_MISMATCH
        );
    }

    #[test]
    fn test_compile_error() {
        let error_message = CompiledRegex::compile_pattern(
            b"a(",
            ONIG_OPTION_NONE,
            RegexEncoding::Utf8,
            RegexSyntax::RubySyntax,
        )
        .expect_err("an invalid pattern");
        assert_eq!(error_message, "end pattern with unmatched parenthesis");
    }
}
