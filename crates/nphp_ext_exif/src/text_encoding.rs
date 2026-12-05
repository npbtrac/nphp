//! The text conversions exif asks of mbstring through php-src's
//! `zend_multibyte` hooks: `zend_multibyte_fetch_encoding()` is
//! `mbfl_name2encoding()`, `zend_multibyte_encoding_converter()` is
//! `php_mb_zend_encoding_converter()` (libmbfl's `mb_fast_convert()` with
//! mbstring's current substitution), and the INI checks use
//! `php_mb_parse_encoding_list()`.

use nphp_ext_api::{NativeContext, PhpValue};
use nphp_libmbfl_sys::{
    ILLEGAL_MODE_CHAR, ILLEGAL_MODE_ENTITY, ILLEGAL_MODE_LONG, ILLEGAL_MODE_NONE, KnownEncoding,
    TextEncoding, convert_text, set_substitution, take_illegal_count,
};

use crate::cut_at_nul;

/// The first name of an encoding list that mbstring doesn't know
/// (`php_mb_parse_encoding_list()`: comma-separated, trimmed of spaces and
/// tabs, optionally in double quotes, `auto` allowed), or `None`.
pub(crate) fn find_invalid_list_encoding(list_bytes: &[u8]) -> Option<Vec<u8>> {
    if list_bytes.is_empty() {
        return None;
    }
    let list_bytes = if list_bytes.len() > 2
        && list_bytes.first() == Some(&b'"')
        && list_bytes.last() == Some(&b'"')
    {
        &list_bytes[1..list_bytes.len() - 1]
    } else {
        list_bytes
    };
    for name_part in list_bytes.split(|list_byte| *list_byte == b',') {
        let is_blank_byte = |name_byte: &u8| *name_byte == b' ' || *name_byte == b'\t';
        let start_index = name_part
            .iter()
            .position(|name_byte| !is_blank_byte(name_byte))
            .unwrap_or(name_part.len());
        let end_index = name_part
            .iter()
            .rposition(|name_byte| !is_blank_byte(name_byte))
            .map_or(start_index, |last_index| last_index + 1)
            .max(start_index);
        let encoding_name = &name_part[start_index..end_index];
        if encoding_name.eq_ignore_ascii_case(b"auto") {
            continue;
        }
        if TextEncoding::find_by_name(encoding_name).is_none() {
            return Some(encoding_name.to_vec());
        }
    }
    None
}

/// `zend_multibyte_fetch_encoding()`: the encoding of a name read as a C
/// string, or `None` (an empty name too).
fn fetch_text_encoding(encoding_name: &[u8]) -> Option<TextEncoding> {
    let encoding_name = cut_at_nul(encoding_name);
    if encoding_name.is_empty() {
        return None;
    }
    TextEncoding::find_by_name(encoding_name)
}

/// Whether mbstring is loaded: without it php-src's `zend_multibyte`
/// hooks find no encoding and convert nothing.
fn is_mbstring_loaded(native_context: &mut dyn NativeContext) -> bool {
    native_context.check_callable(&PhpValue::String("mb_substitute_character".into()))
}

/// Gives libmbfl mbstring's current substitution
/// (`MBSTRG(current_filter_illegal_mode)` and `..._substchar`).
fn apply_current_substitution(native_context: &mut dyn NativeContext) {
    let substitute_value = native_context
        .call_value(
            &PhpValue::String("mb_substitute_character".into()),
            Vec::new(),
        )
        .unwrap_or(PhpValue::Null);
    let (illegal_mode, substitute_char) = match substitute_value {
        PhpValue::String(mode_text) => match mode_text.get_byte_slice() {
            b"none" => (ILLEGAL_MODE_NONE, u32::from(b'?')),
            b"long" => (ILLEGAL_MODE_LONG, u32::from(b'?')),
            b"entity" => (ILLEGAL_MODE_ENTITY, u32::from(b'?')),
            _ => (ILLEGAL_MODE_CHAR, u32::from(b'?')),
        },
        PhpValue::Int(code_point) => (ILLEGAL_MODE_CHAR, code_point as u32),
        _ => (ILLEGAL_MODE_CHAR, u32::from(b'?')),
    };
    set_substitution(illegal_mode, substitute_char);
}

/// `zend_multibyte_encoding_converter()` from `from_name` to `to_name`:
/// `None` when either name is unknown (php-src then copies the bytes).
/// mbstring's converter doesn't count the invalid characters in
/// `mb_get_info()`'s `illegal_chars`, so neither does this.
pub(crate) fn convert_with_names(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    to_name: &[u8],
    from_name: &[u8],
) -> Option<Vec<u8>> {
    let to_encoding = fetch_text_encoding(to_name)?;
    let from_encoding = fetch_text_encoding(from_name)?;
    if !is_mbstring_loaded(native_context) {
        return None;
    }
    apply_current_substitution(native_context);
    let pending_count = take_illegal_count();
    let converted_bytes = convert_text(source_bytes, to_encoding, from_encoding);
    take_illegal_count();
    restore_illegal_count(pending_count);
    Some(converted_bytes)
}

/// Puts back the invalid characters mbstring hasn't collected yet: one
/// conversion error per invalid UTF-8 byte.
fn restore_illegal_count(pending_count: usize) {
    if pending_count == 0 {
        return;
    }
    let Some(target_encoding) = TextEncoding::find_by_name(b"UTF-16LE") else {
        return;
    };
    let invalid_bytes = vec![0xFFu8; pending_count];
    convert_text(
        &invalid_bytes,
        target_encoding,
        TextEncoding::get_known(KnownEncoding::Utf8),
    );
}
