//! libmbfl as PHP 8.5 bundles it: php-src's `ext/mbstring/libmbfl` (from
//! the `php-8.5.13` tag) with php-src's Unicode case mapping
//! (`php_unicode.c`, `unicode_data.h`), built by `build.rs` and linked
//! statically. Using PHP's own copy means text converts, measures and
//! changes case exactly as in the reference PHP.
//!
//! nphp reaches it through a small C API, `shim/nphp_mbstring_shim.c`,
//! which holds the text algorithms of php-src's `mbstring.c` (the parts
//! that never touch a PHP value). This crate wraps that API in safe
//! functions over byte slices; the extension (`nphp_ext_mbstring`) adds
//! the argument checks, errors and settings of the PHP functions. To
//! update libmbfl, replace `mbstring/` with the copy of the PHP version
//! the test environment image runs (`docker/Dockerfile`) and copy the
//! changed parts of `mbstring.c` into the shim again.

use std::ffi::{CStr, c_char, c_int, c_long, c_uint};

/// libmbfl's text encoding (`mbfl_encoding`), opaque.
#[repr(C)]
struct mbfl_encoding {
    _opaque_data: [u8; 0],
}

/// The shim's result string (php-src's `zend_string` layout), opaque.
#[repr(C)]
struct zend_string {
    _opaque_data: [u8; 0],
}

/// `MBFL_OUTPUTFILTER_ILLEGAL_MODE_*`: what replaces a character the
/// output encoding can't hold.
pub const ILLEGAL_MODE_NONE: u32 = 0;
pub const ILLEGAL_MODE_CHAR: u32 = 1;
pub const ILLEGAL_MODE_LONG: u32 = 2;
pub const ILLEGAL_MODE_ENTITY: u32 = 3;

/// `MBFL_ERROR_*`, the failures of [`find_text_position`].
pub const ERROR_NOT_FOUND: usize = usize::MAX;
pub const ERROR_ENCODING: usize = usize::MAX - 3;
pub const ERROR_OFFSET: usize = usize::MAX - 15;

/// `MBFL_SUBSTR_UNTIL_END`: a length that runs to the end of the text.
pub const UNTIL_END: usize = usize::MAX;

unsafe extern "C" {
    fn nphp_mb_set_substitution(illegal_mode: c_uint, substitute_char: u32);
    fn nphp_mb_take_illegal_count() -> usize;
    fn nphp_mb_read_string(
        string_pointer: *const zend_string,
        byte_length: *mut usize,
    ) -> *const c_char;
    fn nphp_mb_release_string(string_pointer: *mut zend_string);
    fn nphp_mb_find_encoding(
        name_pointer: *const c_char,
        name_length: usize,
    ) -> *const mbfl_encoding;
    fn nphp_mb_list_encodings() -> *const *const mbfl_encoding;
    fn nphp_mb_encoding_name(text_encoding: *const mbfl_encoding) -> *const c_char;
    fn nphp_mb_encoding_mime_name(text_encoding: *const mbfl_encoding) -> *const c_char;
    fn nphp_mb_encoding_alias_items(text_encoding: *const mbfl_encoding) -> *const *const c_char;
    fn nphp_mb_is_unsupported_encoding(text_encoding: *const mbfl_encoding) -> bool;
    fn nphp_mb_is_byte_encoding(text_encoding: *const mbfl_encoding) -> bool;
    fn nphp_mb_is_utf8_encoding(text_encoding: *const mbfl_encoding) -> bool;
    fn nphp_mb_get_known_encoding(known_index: c_int) -> *const mbfl_encoding;
    fn nphp_mb_find_language(name_pointer: *const c_char) -> c_int;
    fn nphp_mb_language_name(language_number: c_int) -> *const c_char;
    fn nphp_mb_language_detect_order(
        language_number: c_int,
        encoding_items: *mut *const mbfl_encoding,
        item_capacity: usize,
    ) -> usize;
    fn nphp_mb_language_mail_setting(
        language_number: c_int,
        charset_encoding: *mut *const mbfl_encoding,
        uses_base64: *mut bool,
    ) -> bool;
    fn nphp_mb_language_mail_names(
        language_number: c_int,
        charset_name: *mut *const c_char,
        header_name: *mut *const c_char,
        body_name: *mut *const c_char,
    ) -> bool;
    fn nphp_mb_strlen(
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
    ) -> usize;
    fn nphp_mb_strpos(
        haystack_bytes: *const c_char,
        haystack_length: usize,
        needle_bytes: *const c_char,
        needle_length: usize,
        text_encoding: *const mbfl_encoding,
        start_offset: isize,
        is_reverse: bool,
        ignore_case: bool,
    ) -> usize;
    fn nphp_mb_substr(
        byte_pointer: *const c_char,
        byte_length: usize,
        start_index: usize,
        item_count: usize,
        text_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
    fn nphp_mb_strcut(
        byte_pointer: *const c_char,
        byte_length: usize,
        start_index: usize,
        item_count: usize,
        text_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
    fn nphp_mb_substr_count(
        haystack_bytes: *const c_char,
        haystack_length: usize,
        needle_bytes: *const c_char,
        needle_length: usize,
        text_encoding: *const mbfl_encoding,
    ) -> c_long;
    fn nphp_mb_str_split(
        byte_pointer: *const c_char,
        byte_length: usize,
        split_length: usize,
        text_encoding: *const mbfl_encoding,
        item_count: *mut usize,
    ) -> *mut *mut zend_string;
    fn nphp_mb_free_string_list(string_items: *mut *mut zend_string, item_count: usize);
    fn nphp_mb_strwidth(
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
    ) -> usize;
    fn nphp_mb_strimwidth(
        byte_pointer: *const c_char,
        byte_length: usize,
        marker_bytes: *const c_char,
        marker_length: usize,
        text_encoding: *const mbfl_encoding,
        start_index: usize,
        maximum_width: usize,
    ) -> *mut zend_string;
    fn nphp_mb_convert(
        byte_pointer: *const c_char,
        byte_length: usize,
        to_encoding: *const mbfl_encoding,
        from_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
    fn nphp_mb_guess_encoding(
        string_items: *const *const u8,
        length_items: *const usize,
        string_count: usize,
        encoding_items: *const *const mbfl_encoding,
        encoding_count: c_uint,
        is_strict: bool,
        order_significant: bool,
    ) -> *const mbfl_encoding;
    fn nphp_mb_convert_case(
        case_mode: c_int,
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
    fn nphp_mb_check_encoding(
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
    ) -> bool;
    fn nphp_mb_ord(
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
    ) -> c_long;
    fn nphp_mb_chr(code_point: c_long, text_encoding: *const mbfl_encoding) -> *mut zend_string;
    fn nphp_mb_trim(
        byte_pointer: *const c_char,
        byte_length: usize,
        what_bytes: *const c_char,
        what_length: usize,
        trim_mode: c_int,
        text_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
    fn nphp_mb_parse_kana_flags(
        option_bytes: *const c_char,
        option_length: usize,
        kana_flags: *mut c_uint,
        message_pointer: *mut c_char,
        message_size: usize,
    ) -> c_int;
    fn nphp_mb_default_kana_flags() -> c_uint;
    fn nphp_mb_convert_kana(
        byte_pointer: *const c_char,
        byte_length: usize,
        kana_flags: c_uint,
        text_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
    fn nphp_mb_encode_numericentity(
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
        convert_map: *const u32,
        convmap_size: usize,
        uses_hex: bool,
    ) -> *mut zend_string;
    fn nphp_mb_decode_numericentity(
        byte_pointer: *const c_char,
        byte_length: usize,
        text_encoding: *const mbfl_encoding,
        convert_map: *const u32,
        convmap_size: usize,
    ) -> *mut zend_string;
    fn nphp_mb_encode_mimeheader(
        byte_pointer: *const c_char,
        byte_length: usize,
        in_encoding: *const mbfl_encoding,
        out_encoding: *const mbfl_encoding,
        uses_base64: bool,
        line_feed: *const c_char,
        linefeed_length: usize,
        indent_width: c_long,
    ) -> *mut zend_string;
    fn nphp_mb_decode_mimeheader(
        byte_pointer: *const c_char,
        byte_length: usize,
        out_encoding: *const mbfl_encoding,
    ) -> *mut zend_string;
}

/// A text encoding libmbfl knows. Encodings are static tables in
/// libmbfl, so a handle stays valid for the life of the process.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TextEncoding {
    encoding_pointer: *const mbfl_encoding,
}

// SAFETY: the pointer is to one of libmbfl's immutable static tables.
unsafe impl Send for TextEncoding {}
// SAFETY: as above; libmbfl never writes to its encoding tables.
unsafe impl Sync for TextEncoding {}

impl std::fmt::Debug for TextEncoding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.get_name())
    }
}

/// The encodings PHP's mbstring names in its own code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KnownEncoding {
    Pass,
    Utf8,
    QuotedPrintable,
    EightBit,
    WideChar,
    Base64,
    HtmlEntity,
    UuEncode,
}

impl TextEncoding {
    /// The encoding with this name, MIME name or alias, ignoring case
    /// (`mbfl_name2encoding_ex()`).
    pub fn find_by_name(encoding_name: &[u8]) -> Option<TextEncoding> {
        // SAFETY: the shim reads `encoding_name.len()` bytes.
        let encoding_pointer =
            unsafe { nphp_mb_find_encoding(encoding_name.as_ptr().cast(), encoding_name.len()) };
        make_encoding(encoding_pointer)
    }

    /// One of the encodings PHP names directly.
    pub fn get_known(known_encoding: KnownEncoding) -> TextEncoding {
        let encoding_index = match known_encoding {
            KnownEncoding::Pass => 0,
            KnownEncoding::Utf8 => 1,
            KnownEncoding::QuotedPrintable => 2,
            KnownEncoding::EightBit => 3,
            KnownEncoding::WideChar => 4,
            KnownEncoding::Base64 => 5,
            KnownEncoding::HtmlEntity => 6,
            KnownEncoding::UuEncode => 7,
        };
        // SAFETY: the index is one the shim knows.
        make_encoding(unsafe { nphp_mb_get_known_encoding(encoding_index) })
            .expect("libmbfl has its built-in encodings")
    }

    /// Every encoding `mb_list_encodings()` lists, in libmbfl's order.
    pub fn list_supported() -> Vec<TextEncoding> {
        let mut encoding_items = Vec::new();
        // SAFETY: libmbfl's list is static and ends with NULL.
        unsafe {
            let mut item_pointer = nphp_mb_list_encodings();
            while !(*item_pointer).is_null() {
                encoding_items.push(TextEncoding {
                    encoding_pointer: *item_pointer,
                });
                item_pointer = item_pointer.add(1);
            }
        }
        encoding_items
    }

    pub fn get_name(&self) -> &'static str {
        // SAFETY: the encoding's static name.
        read_static_text(unsafe { nphp_mb_encoding_name(self.encoding_pointer) }).unwrap_or("")
    }

    /// The MIME name, when the encoding has one.
    pub fn get_mime_name(&self) -> Option<&'static str> {
        // SAFETY: the encoding's static MIME name, or NULL.
        read_static_text(unsafe { nphp_mb_encoding_mime_name(self.encoding_pointer) })
            .filter(|mime_name| !mime_name.is_empty())
    }

    pub fn list_alias_names(&self) -> Vec<&'static str> {
        let mut alias_names = Vec::new();
        // SAFETY: a static NULL-terminated list, or NULL.
        unsafe {
            let mut item_pointer = nphp_mb_encoding_alias_items(self.encoding_pointer);
            if item_pointer.is_null() {
                return alias_names;
            }
            while !(*item_pointer).is_null() {
                if let Some(alias_name) = read_static_text(*item_pointer) {
                    alias_names.push(alias_name);
                }
                item_pointer = item_pointer.add(1);
            }
        }
        alias_names
    }

    /// The encodings `mb_ord()` and `mb_chr()` refuse.
    pub fn is_unsupported_for_code_point(&self) -> bool {
        // SAFETY: a valid encoding.
        unsafe { nphp_mb_is_unsupported_encoding(self.encoding_pointer) }
    }

    /// Base64, QPrint, HTML-ENTITIES, ...: byte encodings rather than
    /// text encodings, which detection never returns.
    pub fn is_byte_encoding(&self) -> bool {
        // SAFETY: a valid encoding.
        unsafe { nphp_mb_is_byte_encoding(self.encoding_pointer) }
    }

    /// UTF-8 or one of its mobile variants.
    pub fn is_utf8_family(&self) -> bool {
        // SAFETY: a valid encoding.
        unsafe { nphp_mb_is_utf8_encoding(self.encoding_pointer) }
    }
}

/// A language `mbstring.language` names (`mbfl_language`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextLanguage {
    language_number: c_int,
}

impl TextLanguage {
    pub fn find_by_name(language_name: &str) -> Option<TextLanguage> {
        let language_text = std::ffi::CString::new(language_name).ok()?;
        // SAFETY: a NUL-terminated name.
        let language_number = unsafe { nphp_mb_find_language(language_text.as_ptr()) };
        (language_number >= 0).then_some(TextLanguage { language_number })
    }

    pub fn get_name(&self) -> &'static str {
        // SAFETY: a language number libmbfl gave.
        read_static_text(unsafe { nphp_mb_language_name(self.language_number) }).unwrap_or("")
    }

    /// The language's default detect order.
    pub fn list_detect_order(&self) -> Vec<TextEncoding> {
        let mut pointer_items = [std::ptr::null(); 16];
        // SAFETY: the shim writes at most `pointer_items.len()` items.
        let item_count = unsafe {
            nphp_mb_language_detect_order(
                self.language_number,
                pointer_items.as_mut_ptr(),
                pointer_items.len(),
            )
        };
        pointer_items[..item_count.min(pointer_items.len())]
            .iter()
            .filter_map(|encoding_pointer| make_encoding(*encoding_pointer))
            .collect()
    }

    /// The charset of mail headers in this language, and whether they use
    /// Base64 (else Quoted-Printable).
    pub fn get_mail_setting(&self) -> Option<(TextEncoding, bool)> {
        let mut charset_pointer = std::ptr::null();
        let mut uses_base64 = true;
        // SAFETY: both outputs are valid.
        let has_language = unsafe {
            nphp_mb_language_mail_setting(
                self.language_number,
                &mut charset_pointer,
                &mut uses_base64,
            )
        };
        if !has_language {
            return None;
        }
        make_encoding(charset_pointer).map(|charset_encoding| (charset_encoding, uses_base64))
    }
}

/// The names of a language's mail settings, as `mb_get_info()` lists
/// them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MailNameSet {
    pub charset_name: &'static str,
    pub header_encoding_name: &'static str,
    pub body_encoding_name: &'static str,
}

impl TextLanguage {
    pub fn get_mail_name_set(&self) -> Option<MailNameSet> {
        let mut charset_pointer = std::ptr::null();
        let mut header_pointer = std::ptr::null();
        let mut body_pointer = std::ptr::null();
        // SAFETY: the outputs are valid; the names are static.
        let has_language = unsafe {
            nphp_mb_language_mail_names(
                self.language_number,
                &mut charset_pointer,
                &mut header_pointer,
                &mut body_pointer,
            )
        };
        if !has_language {
            return None;
        }
        Some(MailNameSet {
            charset_name: read_static_text(charset_pointer).unwrap_or(""),
            header_encoding_name: read_static_text(header_pointer).unwrap_or(""),
            body_encoding_name: read_static_text(body_pointer).unwrap_or(""),
        })
    }
}

/// How the conversions replace characters the output can't hold:
/// `mbstring.substitute_character` (`MBSTRG(current_filter_illegal_mode)`
/// and `current_filter_illegal_substchar`). It applies to the calls on
/// this thread until set again.
pub fn set_substitution(illegal_mode: u32, substitute_char: u32) {
    // SAFETY: sets the shim's thread-local settings.
    unsafe { nphp_mb_set_substitution(illegal_mode, substitute_char) }
}

/// The conversion errors counted since the last call (php-src's
/// `MBSTRG(illegalchars)`).
pub fn take_illegal_count() -> usize {
    // SAFETY: reads and resets the shim's thread-local counter.
    unsafe { nphp_mb_take_illegal_count() }
}

pub fn count_characters(text_bytes: &[u8], text_encoding: TextEncoding) -> usize {
    // SAFETY: the shim reads `text_bytes.len()` bytes.
    unsafe {
        nphp_mb_strlen(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
        )
    }
}

/// The character position of `needle_bytes` (`mb_find_strpos()`, or
/// `php_mb_stripos()` with `ignores_case`); an `ERROR_*` value when there
/// is none.
pub fn find_text_position(
    haystack_bytes: &[u8],
    needle_bytes: &[u8],
    text_encoding: TextEncoding,
    start_offset: isize,
    is_reverse: bool,
    ignores_case: bool,
) -> usize {
    // SAFETY: the shim reads both slices.
    unsafe {
        nphp_mb_strpos(
            haystack_bytes.as_ptr().cast(),
            haystack_bytes.len(),
            needle_bytes.as_ptr().cast(),
            needle_bytes.len(),
            text_encoding.encoding_pointer,
            start_offset,
            is_reverse,
            ignores_case,
        )
    }
}

/// `char_count` characters from character `start_index`
/// (`mb_get_substr()`); [`UNTIL_END`] for the rest.
pub fn extract_characters(
    text_bytes: &[u8],
    start_index: usize,
    char_count: usize,
    text_encoding: TextEncoding,
) -> Vec<u8> {
    // SAFETY: the shim reads `text_bytes` and returns a new string.
    take_string(unsafe {
        nphp_mb_substr(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            start_index,
            char_count,
            text_encoding.encoding_pointer,
        )
    })
}

/// `mb_strcut()` once the start and length are byte counts within the
/// text.
pub fn cut_bytes(
    text_bytes: &[u8],
    start_offset: usize,
    byte_count: usize,
    text_encoding: TextEncoding,
) -> Vec<u8> {
    // SAFETY: the shim reads `text_bytes` and returns a new string.
    take_string(unsafe {
        nphp_mb_strcut(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            start_offset,
            byte_count,
            text_encoding.encoding_pointer,
        )
    })
}

/// The non-overlapping occurrences of `needle_bytes`; `None` when the
/// needle holds no characters once decoded.
pub fn count_occurrences(
    haystack_bytes: &[u8],
    needle_bytes: &[u8],
    text_encoding: TextEncoding,
) -> Option<usize> {
    // SAFETY: the shim reads both slices.
    let occurrence_count = unsafe {
        nphp_mb_substr_count(
            haystack_bytes.as_ptr().cast(),
            haystack_bytes.len(),
            needle_bytes.as_ptr().cast(),
            needle_bytes.len(),
            text_encoding.encoding_pointer,
        )
    };
    usize::try_from(occurrence_count).ok()
}

/// `mb_str_split()` of a non-empty text into chunks of `split_length`
/// characters.
pub fn split_characters(
    text_bytes: &[u8],
    split_length: usize,
    text_encoding: TextEncoding,
) -> Vec<Vec<u8>> {
    let mut item_count = 0;
    // SAFETY: the shim reads `text_bytes` and returns `item_count` new
    // strings, which are copied and then freed.
    unsafe {
        let string_items = nphp_mb_str_split(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            split_length,
            text_encoding.encoding_pointer,
            &mut item_count,
        );
        if string_items.is_null() {
            return Vec::new();
        }
        let chunk_items = (0..item_count)
            .map(|item_index| copy_string(*string_items.add(item_index)))
            .collect();
        nphp_mb_free_string_list(string_items, item_count);
        chunk_items
    }
}

/// The terminal width (`mb_get_strwidth()`): 2 for East Asian wide
/// characters, else 1.
pub fn measure_width(text_bytes: &[u8], text_encoding: TextEncoding) -> usize {
    // SAFETY: the shim reads `text_bytes`.
    unsafe {
        nphp_mb_strwidth(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
        )
    }
}

/// `mb_trim_string()`, the work of `mb_strimwidth()`.
pub fn trim_to_width(
    text_bytes: &[u8],
    marker_bytes: &[u8],
    text_encoding: TextEncoding,
    start_index: usize,
    maximum_width: usize,
) -> Vec<u8> {
    // SAFETY: the shim reads both slices and returns a new string.
    take_string(unsafe {
        nphp_mb_strimwidth(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            marker_bytes.as_ptr().cast(),
            marker_bytes.len(),
            text_encoding.encoding_pointer,
            start_index,
            maximum_width,
        )
    })
}

/// `php_mb_convert_encoding_ex()`: the errors add to
/// [`take_illegal_count`].
pub fn convert_text(
    text_bytes: &[u8],
    to_encoding: TextEncoding,
    from_encoding: TextEncoding,
) -> Vec<u8> {
    // SAFETY: the shim reads `text_bytes` and returns a new string.
    take_string(unsafe {
        nphp_mb_convert(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            to_encoding.encoding_pointer,
            from_encoding.encoding_pointer,
        )
    })
}

/// `mb_guess_encoding_for_strings()`: the candidate the texts fit best.
pub fn guess_encoding(
    text_items: &[&[u8]],
    candidate_items: &[TextEncoding],
    is_strict: bool,
    is_order_significant: bool,
) -> Option<TextEncoding> {
    let pointer_items: Vec<*const u8> = text_items
        .iter()
        .map(|text_bytes| text_bytes.as_ptr())
        .collect();
    let length_items: Vec<usize> = text_items
        .iter()
        .map(|text_bytes| text_bytes.len())
        .collect();
    let encoding_items: Vec<*const mbfl_encoding> = candidate_items
        .iter()
        .map(|text_encoding| text_encoding.encoding_pointer)
        .collect();
    // SAFETY: the lists are as long as their counts say.
    make_encoding(unsafe {
        nphp_mb_guess_encoding(
            pointer_items.as_ptr(),
            length_items.as_ptr(),
            text_items.len(),
            encoding_items.as_ptr(),
            c_uint::try_from(encoding_items.len()).unwrap_or(c_uint::MAX),
            is_strict,
            is_order_significant,
        )
    })
}

/// `php_unicode_convert_case()` with one of the `MB_CASE_*` modes.
pub fn convert_case(case_mode: i32, text_bytes: &[u8], text_encoding: TextEncoding) -> Vec<u8> {
    // SAFETY: the shim reads `text_bytes` and returns a new string.
    take_string(unsafe {
        nphp_mb_convert_case(
            case_mode,
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
        )
    })
}

/// `php_mb_check_encoding()`.
pub fn check_text_encoding(text_bytes: &[u8], text_encoding: TextEncoding) -> bool {
    // SAFETY: the shim reads `text_bytes`.
    unsafe {
        nphp_mb_check_encoding(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
        )
    }
}

/// The code point of the first character, `None` when it is invalid.
pub fn read_code_point(text_bytes: &[u8], text_encoding: TextEncoding) -> Option<u32> {
    // SAFETY: the shim reads `text_bytes`.
    let code_point = unsafe {
        nphp_mb_ord(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
        )
    };
    u32::try_from(code_point).ok()
}

/// The character for `code_point`, `None` when the encoding can't hold it.
pub fn make_character(code_point: i64, text_encoding: TextEncoding) -> Option<Vec<u8>> {
    let code_point = c_long::try_from(code_point).ok()?;
    // SAFETY: the shim returns a new string or NULL.
    let string_pointer = unsafe { nphp_mb_chr(code_point, text_encoding.encoding_pointer) };
    (!string_pointer.is_null()).then(|| take_string(string_pointer))
}

/// `mb_trim()` (`trim_mode` 3), `mb_ltrim()` (1) and `mb_rtrim()` (2);
/// `None` for the default characters.
pub fn trim_characters(
    text_bytes: &[u8],
    character_bytes: Option<&[u8]>,
    trim_mode: i32,
    text_encoding: TextEncoding,
) -> Vec<u8> {
    let (what_pointer, what_length) = match character_bytes {
        Some(character_bytes) => (character_bytes.as_ptr().cast(), character_bytes.len()),
        None => (std::ptr::null(), 0),
    };
    // SAFETY: the shim reads both slices (or none for NULL).
    take_string(unsafe {
        nphp_mb_trim(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            what_pointer,
            what_length,
            trim_mode,
            text_encoding.encoding_pointer,
        )
    })
}

/// The flags of an `mb_convert_kana()` option string, or the message of
/// its argument error.
pub fn parse_kana_flags(option_bytes: &[u8]) -> Result<u32, String> {
    let mut kana_flags = 0;
    let mut message_buffer = [0 as c_char; 96];
    // SAFETY: the shim reads `option_bytes` and writes a NUL-terminated
    // message within the buffer.
    let parse_status = unsafe {
        nphp_mb_parse_kana_flags(
            option_bytes.as_ptr().cast(),
            option_bytes.len(),
            &mut kana_flags,
            message_buffer.as_mut_ptr(),
            message_buffer.len(),
        )
    };
    if parse_status == 0 {
        return Ok(kana_flags);
    }
    // SAFETY: the shim wrote a NUL-terminated message.
    let message_text = unsafe { CStr::from_ptr(message_buffer.as_ptr()) };
    Err(message_text.to_string_lossy().into_owned())
}

/// The flags of `mb_convert_kana()` without an option string ("KV").
pub fn get_default_kana_flags() -> u32 {
    // SAFETY: returns a constant.
    unsafe { nphp_mb_default_kana_flags() }
}

pub fn convert_kana(text_bytes: &[u8], kana_flags: u32, text_encoding: TextEncoding) -> Vec<u8> {
    // SAFETY: the shim reads `text_bytes` and returns a new string.
    take_string(unsafe {
        nphp_mb_convert_kana(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            kana_flags,
            text_encoding.encoding_pointer,
        )
    })
}

/// `html_numeric_entity_encode()`; `convert_map` has groups of four.
pub fn encode_numeric_entity_text(
    text_bytes: &[u8],
    text_encoding: TextEncoding,
    convert_map: &[u32],
    uses_hex: bool,
) -> Vec<u8> {
    // SAFETY: the shim reads both slices and returns a new string.
    take_string(unsafe {
        nphp_mb_encode_numericentity(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
            convert_map.as_ptr(),
            convert_map.len(),
            uses_hex,
        )
    })
}

/// `html_numeric_entity_decode()`; `convert_map` has groups of four.
pub fn decode_numeric_entity_text(
    text_bytes: &[u8],
    text_encoding: TextEncoding,
    convert_map: &[u32],
) -> Vec<u8> {
    // SAFETY: the shim reads both slices and returns a new string.
    take_string(unsafe {
        nphp_mb_decode_numericentity(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            text_encoding.encoding_pointer,
            convert_map.as_ptr(),
            convert_map.len(),
        )
    })
}

/// `mb_mime_header_encode()`.
pub fn encode_mime_header(
    text_bytes: &[u8],
    in_encoding: TextEncoding,
    out_encoding: TextEncoding,
    uses_base64: bool,
    line_feed: &[u8],
    indent_width: i64,
) -> Vec<u8> {
    // SAFETY: the shim reads the slices and returns a new string.
    take_string(unsafe {
        nphp_mb_encode_mimeheader(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            in_encoding.encoding_pointer,
            out_encoding.encoding_pointer,
            uses_base64,
            line_feed.as_ptr().cast(),
            line_feed.len(),
            c_long::try_from(indent_width).unwrap_or(c_long::MAX),
        )
    })
}

/// `mb_mime_header_decode()`.
pub fn decode_mime_header(text_bytes: &[u8], out_encoding: TextEncoding) -> Vec<u8> {
    // SAFETY: the shim reads `text_bytes` and returns a new string.
    take_string(unsafe {
        nphp_mb_decode_mimeheader(
            text_bytes.as_ptr().cast(),
            text_bytes.len(),
            out_encoding.encoding_pointer,
        )
    })
}

fn make_encoding(encoding_pointer: *const mbfl_encoding) -> Option<TextEncoding> {
    (!encoding_pointer.is_null()).then_some(TextEncoding { encoding_pointer })
}

fn read_static_text(text_pointer: *const c_char) -> Option<&'static str> {
    if text_pointer.is_null() {
        return None;
    }
    // SAFETY: libmbfl's names are static NUL-terminated ASCII.
    unsafe { CStr::from_ptr(text_pointer) }.to_str().ok()
}

/// The bytes of a shim string, which stays owned by the caller.
///
/// # Safety
///
/// `string_pointer` must be a live string from the shim.
unsafe fn copy_string(string_pointer: *const zend_string) -> Vec<u8> {
    let mut string_length = 0;
    // SAFETY: the caller passes a live string; its bytes are valid for
    // its length.
    unsafe {
        let byte_pointer = nphp_mb_read_string(string_pointer, &mut string_length);
        std::slice::from_raw_parts(byte_pointer.cast::<u8>(), string_length).to_vec()
    }
}

/// The bytes of a new shim string, which is then freed.
fn take_string(string_pointer: *mut zend_string) -> Vec<u8> {
    if string_pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: the shim returned a new string, read once and then freed.
    unsafe {
        let string_bytes = copy_string(string_pointer);
        nphp_mb_release_string(string_pointer);
        string_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utf8_text_functions() {
        let utf8_encoding = TextEncoding::get_known(KnownEncoding::Utf8);
        set_substitution(ILLEGAL_MODE_CHAR, u32::from(b'?'));
        assert_eq!(count_characters("héllo".as_bytes(), utf8_encoding), 5);
        assert_eq!(
            extract_characters("héllo".as_bytes(), 1, 2, utf8_encoding),
            "él".as_bytes()
        );
        assert_eq!(
            convert_case(0, "straße".as_bytes(), utf8_encoding),
            "STRASSE".as_bytes()
        );
        assert_eq!(measure_width("日本".as_bytes(), utf8_encoding), 4);
        assert_eq!(
            find_text_position("aéb".as_bytes(), b"b", utf8_encoding, 0, false, false),
            2
        );
    }

    #[test]
    fn test_encoding_lookup_and_conversion() {
        let latin_encoding = TextEncoding::find_by_name(b"latin1").expect("ISO-8859-1 alias");
        assert_eq!(latin_encoding.get_name(), "ISO-8859-1");
        let utf8_encoding = TextEncoding::find_by_name(b"utf8").expect("UTF-8 alias");
        assert_eq!(
            convert_text(b"\xe9", utf8_encoding, latin_encoding),
            "é".as_bytes()
        );
        assert!(TextEncoding::list_supported().len() > 50);
        assert!(TextEncoding::find_by_name(b"no-such-encoding").is_none());
    }
}
