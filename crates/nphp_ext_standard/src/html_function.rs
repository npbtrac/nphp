//! HTML functions: `htmlspecialchars()`, `html_entity_decode()`,
//! `htmlentities()`, `get_html_translation_table()`, `strip_tags()`
//! (php-src's `html.c` and `php_strip_tags_ex()`).

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpString, PhpValue,
    make_string_value,
};

use crate::html_table::{
    HTML4_DECODE_ITEMS, HTML4_ENCODE_ITEMS, HTML5_DECODE_ITEMS, HTML5_ENCODE_ITEMS,
};

const ENT_HTML_QUOTE_SINGLE: i64 = 1;
const ENT_HTML_QUOTE_DOUBLE: i64 = 2;
const ENT_IGNORE: i64 = 4;
const ENT_SUBSTITUTE: i64 = 8;
const ENT_DOCTYPE_MASK: i64 = 16 | 32;
const ENT_HTML401: i64 = 0;
const ENT_XML1: i64 = 16;
const ENT_XHTML: i64 = 32;
const ENT_HTML5: i64 = 16 | 32;

/// The longest entity name php-src's tables have.
const LONGEST_ENTITY_LENGTH: usize = 31;

/// The character sets the HTML functions read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HtmlCharset {
    Utf8,
    /// A single-byte set; ISO-8859-1's bytes are their code points.
    Latin1,
    /// Another single-byte set: only the five special characters are
    /// replaced.
    OtherSingleByte,
}

fn determine_charset(
    native_context: &mut dyn NativeContext,
    charset_value: Option<PhpString>,
) -> HtmlCharset {
    let Some(charset_text) = charset_value.filter(|charset_text| !charset_text.is_empty()) else {
        return HtmlCharset::Utf8;
    };
    let lower_name = charset_text.convert_to_lossy_text().to_ascii_lowercase();
    match lower_name.as_str() {
        "utf-8" | "utf8" => HtmlCharset::Utf8,
        "iso-8859-1" | "iso8859-1" | "latin1" => HtmlCharset::Latin1,
        "iso-8859-15" | "iso8859-15" | "iso-8859-5" | "iso8859-5" | "cp1252" | "windows-1252"
        | "1252" | "cp1251" | "windows-1251" | "win-1251" | "koi8-r" | "koi8-ru" | "koi8r"
        | "cp866" | "866" | "ibm866" | "macroman" => HtmlCharset::OtherSingleByte,
        _ => {
            native_context.report_warning(&format!(
                "Charset \"{}\" is not supported, assuming UTF-8",
                charset_text.convert_to_lossy_text()
            ));
            HtmlCharset::Utf8
        }
    }
}

fn check_utf8_lead(source_byte: u8) -> bool {
    source_byte < 0x80 || (0xC2..=0xF4).contains(&source_byte)
}

fn check_utf8_trail(source_byte: u8) -> bool {
    (0x80..=0xBF).contains(&source_byte)
}

/// The next character (code point) and its length, or the number of bytes
/// an invalid sequence covers, as php-src's `get_next_char()` reads UTF-8.
fn read_next_char(
    source_bytes: &[u8],
    start_index: usize,
    html_charset: HtmlCharset,
) -> Result<(u32, usize), usize> {
    let lead_byte = source_bytes[start_index];
    if html_charset != HtmlCharset::Utf8 || lead_byte < 0x80 {
        return Ok((u32::from(lead_byte), 1));
    }
    let available_count = source_bytes.len() - start_index;
    let read_byte = |byte_offset: usize| {
        source_bytes
            .get(start_index + byte_offset)
            .copied()
            .unwrap_or(0)
    };
    if lead_byte < 0xC2 {
        return Err(1);
    }
    if lead_byte < 0xE0 {
        if available_count < 2 || !check_utf8_trail(read_byte(1)) {
            return Err(if available_count < 2 || check_utf8_lead(read_byte(1)) {
                1
            } else {
                2
            });
        }
        return Ok((
            (u32::from(lead_byte & 0x1F) << 6) | u32::from(read_byte(1) & 0x3F),
            2,
        ));
    }
    if lead_byte < 0xF0 {
        if available_count < 3 || !check_utf8_trail(read_byte(1)) || !check_utf8_trail(read_byte(2))
        {
            return Err(if available_count < 2 || check_utf8_lead(read_byte(1)) {
                1
            } else if available_count < 3 || check_utf8_lead(read_byte(2)) {
                2
            } else {
                3
            });
        }
        let code_point = (u32::from(lead_byte & 0x0F) << 12)
            | (u32::from(read_byte(1) & 0x3F) << 6)
            | u32::from(read_byte(2) & 0x3F);
        if code_point < 0x800 || (0xD800..=0xDFFF).contains(&code_point) {
            return Err(3);
        }
        return Ok((code_point, 3));
    }
    if lead_byte < 0xF5 {
        if available_count < 4
            || !check_utf8_trail(read_byte(1))
            || !check_utf8_trail(read_byte(2))
            || !check_utf8_trail(read_byte(3))
        {
            return Err(if available_count < 2 || check_utf8_lead(read_byte(1)) {
                1
            } else if available_count < 3 || check_utf8_lead(read_byte(2)) {
                2
            } else if available_count < 4 || check_utf8_lead(read_byte(3)) {
                3
            } else {
                4
            });
        }
        let code_point = (u32::from(lead_byte & 0x07) << 18)
            | (u32::from(read_byte(1) & 0x3F) << 12)
            | (u32::from(read_byte(2) & 0x3F) << 6)
            | u32::from(read_byte(3) & 0x3F);
        if !(0x10000..=0x10FFFF).contains(&code_point) {
            return Err(4);
        }
        return Ok((code_point, 4));
    }
    Err(1)
}

/// A code point as bytes of the character set (`None` when it has no
/// byte there).
fn encode_code_point(code_point: u32, html_charset: HtmlCharset) -> Option<Vec<u8>> {
    match html_charset {
        HtmlCharset::Utf8 => {
            char::from_u32(code_point).map(|decoded_char| decoded_char.to_string().into_bytes())
        }
        HtmlCharset::Latin1 => (code_point < 0x100).then(|| vec![code_point as u8]),
        HtmlCharset::OtherSingleByte => (code_point < 0x80).then(|| vec![code_point as u8]),
    }
}

/// Whether a numeric entity's code point may be written out in this
/// document type (php-src's `unicode_cp_is_allowed()`).
fn check_code_point_allowed(code_point: u32, doctype_flag: i64) -> bool {
    match doctype_flag {
        ENT_HTML401 => {
            (0x20..=0x7E).contains(&code_point)
                || matches!(code_point, 0x09 | 0x0A | 0x0D)
                || (0xA0..=0xD7FF).contains(&code_point)
                || (0xE000..=0x10FFFF).contains(&code_point)
        }
        ENT_HTML5 => {
            (0x20..=0x7E).contains(&code_point)
                || ((0x09..=0x0D).contains(&code_point) && code_point != 0x0B)
                || (0xA0..=0xD7FF).contains(&code_point)
                || ((0xE000..=0x10FFFF).contains(&code_point)
                    && (code_point & 0xFFFF) < 0xFFFE
                    && !(0xFDD0..=0xFDEF).contains(&code_point))
        }
        _ => {
            (0x20..=0xD7FF).contains(&code_point)
                || matches!(code_point, 0x09 | 0x0A | 0x0D)
                || ((0xE000..=0x10FFFF).contains(&code_point)
                    && code_point != 0xFFFE
                    && code_point != 0xFFFF)
        }
    }
}

/// `&#123;` or `&#x7B;` starting after `&#`: the code point and the index
/// of the `;`.
fn read_numeric_entity(source_bytes: &[u8], digit_start: usize) -> Option<(u32, usize)> {
    let mut scan_index = digit_start;
    let is_hexadecimal = matches!(source_bytes.get(scan_index), Some(b'x' | b'X'));
    if is_hexadecimal {
        scan_index += 1;
    }
    let number_start = scan_index;
    let mut code_value: u64 = 0;
    while let Some(digit_byte) = source_bytes.get(scan_index) {
        let digit_value = if is_hexadecimal {
            (*digit_byte as char).to_digit(16)
        } else {
            (*digit_byte as char).to_digit(10)
        };
        let Some(digit_value) = digit_value else {
            break;
        };
        code_value = (code_value * if is_hexadecimal { 16 } else { 10 } + u64::from(digit_value))
            .min(u64::from(u32::MAX) + 1);
        scan_index += 1;
    }
    if scan_index == number_start
        || source_bytes.get(scan_index) != Some(&b';')
        || code_value > 0x10FFFF
    {
        return None;
    }
    Some((code_value as u32, scan_index))
}

/// A named entity's code points in the document type's table.
fn resolve_named_entity(
    entity_name: &[u8],
    doctype_flag: i64,
    decode_all: bool,
) -> Option<(u32, u32)> {
    let basic_point = match entity_name {
        b"amp" => Some(u32::from(b'&')),
        b"lt" => Some(u32::from(b'<')),
        b"gt" => Some(u32::from(b'>')),
        b"quot" => Some(u32::from(b'"')),
        b"apos" if doctype_flag != ENT_HTML401 => Some(u32::from(b'\'')),
        _ => None,
    };
    if !decode_all || doctype_flag == ENT_XML1 {
        return basic_point.map(|code_point| (code_point, 0));
    }
    let decode_items = if doctype_flag == ENT_HTML5 {
        HTML5_DECODE_ITEMS
    } else {
        HTML4_DECODE_ITEMS
    };
    let entity_text = std::str::from_utf8(entity_name).ok()?;
    match decode_items.binary_search_by(|(item_name, _, _)| item_name.cmp(&entity_text)) {
        Ok(found_index) => Some((decode_items[found_index].1, decode_items[found_index].2)),
        // XHTML uses the HTML 4.01 table, which lacks `&apos;`.
        Err(_) if doctype_flag == ENT_XHTML && entity_name == b"apos" => {
            Some((u32::from(b'\''), 0))
        }
        Err(_) => None,
    }
}

/// `html_entity_decode()` and `htmlspecialchars_decode()`.
fn decode_entities(
    source_bytes: &[u8],
    decode_all: bool,
    entity_flags: i64,
    html_charset: HtmlCharset,
) -> Vec<u8> {
    let doctype_flag = entity_flags & ENT_DOCTYPE_MASK;
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    let mut scan_index = 0;
    while scan_index < source_bytes.len() {
        let Some(ampersand_offset) = source_bytes[scan_index..]
            .iter()
            .position(|source_byte| *source_byte == b'&')
        else {
            result_bytes.extend_from_slice(&source_bytes[scan_index..]);
            break;
        };
        let ampersand_index = scan_index + ampersand_offset;
        result_bytes.extend_from_slice(&source_bytes[scan_index..ampersand_index]);
        scan_index = ampersand_index;
        if source_bytes.len() - scan_index < 4 {
            result_bytes.extend_from_slice(&source_bytes[scan_index..]);
            break;
        }
        let parsed_entity = if source_bytes[scan_index + 1] == b'#' {
            read_numeric_entity(source_bytes, scan_index + 2)
                .filter(|(code_point, _)| {
                    if !decode_all && !matches!(*code_point, 0x22 | 0x26 | 0x27 | 0x3C | 0x3E) {
                        return false;
                    }
                    check_code_point_allowed(*code_point, doctype_flag)
                        && !(doctype_flag == ENT_HTML5 && *code_point == 0x0D)
                })
                .map(|(code_point, semicolon_index)| (code_point, 0u32, semicolon_index))
        } else {
            let name_start = scan_index + 1;
            let search_end = (name_start + LONGEST_ENTITY_LENGTH + 1).min(source_bytes.len());
            source_bytes[name_start..search_end]
                .iter()
                .position(|source_byte| *source_byte == b';')
                .filter(|name_length| *name_length > 0)
                .and_then(|name_length| {
                    resolve_named_entity(
                        &source_bytes[name_start..name_start + name_length],
                        doctype_flag,
                        decode_all,
                    )
                    .map(|(first_point, second_point)| {
                        (first_point, second_point, name_start + name_length)
                    })
                })
        };
        let Some((code_point, second_point, semicolon_index)) = parsed_entity else {
            // Not an entity: the `&` stays.
            result_bytes.push(b'&');
            scan_index += 1;
            continue;
        };
        let is_blocked_quote = (code_point == u32::from(b'\'')
            && entity_flags & ENT_HTML_QUOTE_SINGLE == 0)
            || (code_point == u32::from(b'"') && entity_flags & ENT_HTML_QUOTE_DOUBLE == 0);
        let encoded_bytes = if is_blocked_quote {
            None
        } else {
            match (encode_code_point(code_point, html_charset), second_point) {
                (Some(first_bytes), 0) => Some(first_bytes),
                (Some(mut first_bytes), second_point) if html_charset == HtmlCharset::Utf8 => {
                    first_bytes
                        .extend(encode_code_point(second_point, html_charset).unwrap_or_default());
                    Some(first_bytes)
                }
                _ => None,
            }
        };
        match encoded_bytes {
            Some(encoded_bytes) => {
                result_bytes.extend_from_slice(&encoded_bytes);
                scan_index = semicolon_index + 1;
            }
            None => {
                // A complete entity that may not be decoded: copied as is.
                result_bytes.extend_from_slice(&source_bytes[scan_index..semicolon_index]);
                scan_index = semicolon_index;
            }
        }
    }
    result_bytes
}

/// Reads the arguments every HTML function shares: the string, the flags
/// and the character set (positions 0, 1 and 2).
fn read_html_arguments(
    native_context: &mut dyn NativeContext,
    has_charset: bool,
) -> (PhpString, i64, HtmlCharset) {
    let source_text = native_context.read_string_argument(0);
    let entity_flags = native_context.read_int_argument(1);
    let html_charset = if has_charset {
        let charset_value = native_context.read_optional_string_argument(2);
        determine_charset(native_context, charset_value)
    } else {
        HtmlCharset::Utf8
    };
    (source_text, entity_flags, html_charset)
}

pub fn run_html_entity_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let (source_text, entity_flags, html_charset) = read_html_arguments(native_context, true);
    Ok(make_string_value(&decode_entities(
        source_text.get_byte_slice(),
        true,
        entity_flags,
        html_charset,
    )))
}

pub fn run_htmlspecialchars_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    let (source_text, entity_flags, _) = read_html_arguments(native_context, false);
    Ok(make_string_value(&decode_entities(
        source_text.get_byte_slice(),
        false,
        entity_flags,
        HtmlCharset::Utf8,
    )))
}

/// The entity `htmlspecialchars()` writes for a special character.
fn find_basic_entity(code_point: u32, doctype_flag: i64) -> Option<&'static str> {
    Some(match code_point {
        0x26 => "amp",
        0x22 => "quot",
        0x27 if doctype_flag == ENT_HTML401 => "#039",
        0x27 => "apos",
        0x3C => "lt",
        0x3E => "gt",
        _ => return None,
    })
}

/// `htmlspecialchars()` and `htmlentities()`.
fn escape_entities(native_context: &mut dyn NativeContext, encode_all: bool) -> NativeResult {
    let (source_text, entity_flags, html_charset) = read_html_arguments(native_context, true);
    let double_encode = native_context.read_bool_argument(3);
    let doctype_flag = entity_flags & ENT_DOCTYPE_MASK;
    // XML has no named entities beyond the basic ones.
    let encode_all =
        encode_all && doctype_flag != ENT_XML1 && html_charset != HtmlCharset::OtherSingleByte;
    let source_bytes = source_text.get_byte_slice();
    let encode_items = if doctype_flag == ENT_HTML5 {
        HTML5_ENCODE_ITEMS
    } else {
        HTML4_ENCODE_ITEMS
    };
    let mut result_bytes = Vec::with_capacity(source_bytes.len() + source_bytes.len() / 8);
    let mut scan_index = 0;
    while scan_index < source_bytes.len() {
        let (code_point, char_length) = match read_next_char(source_bytes, scan_index, html_charset)
        {
            Ok(char_item) => char_item,
            Err(skip_length) => {
                if entity_flags & ENT_IGNORE != 0 {
                    scan_index += skip_length;
                    continue;
                }
                if entity_flags & ENT_SUBSTITUTE != 0 {
                    result_bytes.extend_from_slice(b"\xEF\xBF\xBD");
                    scan_index += skip_length;
                    continue;
                }
                return Ok(make_string_value(b""));
            }
        };
        let char_bytes = &source_bytes[scan_index..scan_index + char_length];
        if code_point == u32::from(b'&') {
            if !double_encode
                && let Some(entity_end) =
                    find_valid_entity_end(source_bytes, scan_index, doctype_flag)
            {
                result_bytes.extend_from_slice(&source_bytes[scan_index..=entity_end]);
                scan_index = entity_end + 1;
                continue;
            }
            result_bytes.extend_from_slice(b"&amp;");
            scan_index += 1;
            continue;
        }
        let is_passed_quote = (code_point == u32::from(b'\'')
            && entity_flags & ENT_HTML_QUOTE_SINGLE == 0)
            || (code_point == u32::from(b'"') && entity_flags & ENT_HTML_QUOTE_DOUBLE == 0);
        if is_passed_quote {
            result_bytes.extend_from_slice(char_bytes);
            scan_index += char_length;
            continue;
        }
        if encode_all && code_point < 0x80 && doctype_flag == ENT_HTML5 {
            let ascii_text = (code_point as u8 as char).to_string();
            // HTML 5 names some ASCII characters too (`&Tab;`, `&NewLine;`).
            if let Ok((next_point, next_length)) = if scan_index + char_length < source_bytes.len()
            {
                read_next_char(source_bytes, scan_index + char_length, html_charset)
            } else {
                Err(0)
            } {
                let pair_text = format!(
                    "{ascii_text}{}",
                    char::from_u32(next_point)
                        .map(String::from)
                        .unwrap_or_default()
                );
                if let Some(entity_name) = find_encode_name(encode_items, &pair_text) {
                    result_bytes.push(b'&');
                    result_bytes.extend_from_slice(entity_name.as_bytes());
                    result_bytes.push(b';');
                    scan_index += char_length + next_length;
                    continue;
                }
            }
            if let Some(entity_name) = find_encode_name(encode_items, &ascii_text) {
                result_bytes.push(b'&');
                result_bytes.extend_from_slice(entity_name.as_bytes());
                result_bytes.push(b';');
                scan_index += char_length;
                continue;
            }
        }
        if let Some(entity_name) = find_basic_entity(code_point, doctype_flag) {
            result_bytes.push(b'&');
            result_bytes.extend_from_slice(entity_name.as_bytes());
            result_bytes.push(b';');
            scan_index += char_length;
            continue;
        }
        if encode_all && code_point >= 0x80 {
            let utf8_text = match html_charset {
                HtmlCharset::Utf8 => String::from_utf8_lossy(char_bytes).into_owned(),
                _ => char::from_u32(code_point)
                    .map(String::from)
                    .unwrap_or_default(),
            };
            // A two-character entity (HTML 5) is tried first.
            if html_charset == HtmlCharset::Utf8
                && let Ok((next_point, next_length)) =
                    read_next_char(source_bytes, scan_index + char_length, html_charset)
                        .or(Err(()))
                        .and_then(|char_item| {
                            if scan_index + char_length < source_bytes.len() {
                                Ok(char_item)
                            } else {
                                Err(())
                            }
                        })
            {
                let pair_text = format!(
                    "{utf8_text}{}",
                    char::from_u32(next_point)
                        .map(String::from)
                        .unwrap_or_default()
                );
                if let Some(entity_name) = find_encode_name(encode_items, &pair_text) {
                    result_bytes.push(b'&');
                    result_bytes.extend_from_slice(entity_name.as_bytes());
                    result_bytes.push(b';');
                    scan_index += char_length + next_length;
                    continue;
                }
            }
            if let Some(entity_name) = find_encode_name(encode_items, &utf8_text) {
                result_bytes.push(b'&');
                result_bytes.extend_from_slice(entity_name.as_bytes());
                result_bytes.push(b';');
                scan_index += char_length;
                continue;
            }
        }
        result_bytes.extend_from_slice(char_bytes);
        scan_index += char_length;
    }
    Ok(make_string_value(&result_bytes))
}

fn find_encode_name(
    encode_items: &[(&str, &'static str)],
    char_text: &str,
) -> Option<&'static str> {
    encode_items
        .binary_search_by(|(item_text, _)| item_text.as_bytes().cmp(char_text.as_bytes()))
        .ok()
        .map(|found_index| encode_items[found_index].1)
}

/// With `$double_encode = false`: the index of the `;` of a valid entity
/// starting at `ampersand_index`.
fn find_valid_entity_end(
    source_bytes: &[u8],
    ampersand_index: usize,
    doctype_flag: i64,
) -> Option<usize> {
    if source_bytes.get(ampersand_index + 1) == Some(&b'#') {
        return read_numeric_entity(source_bytes, ampersand_index + 2)
            .map(|(_, semicolon_index)| semicolon_index);
    }
    let name_start = ampersand_index + 1;
    let mut scan_index = name_start;
    while source_bytes
        .get(scan_index)
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        scan_index += 1;
    }
    if scan_index == name_start || source_bytes.get(scan_index) != Some(&b';') {
        return None;
    }
    resolve_named_entity(&source_bytes[name_start..scan_index], doctype_flag, true)
        .map(|_| scan_index)
}

pub fn run_htmlspecialchars(native_context: &mut dyn NativeContext) -> NativeResult {
    escape_entities(native_context, false)
}

pub fn run_htmlentities(native_context: &mut dyn NativeContext) -> NativeResult {
    escape_entities(native_context, true)
}

/// `get_html_translation_table(int $table = HTML_SPECIALCHARS, int $flags = ENT_QUOTES | ENT_SUBSTITUTE | ENT_HTML401, string $encoding = "UTF-8"): array`
pub fn run_get_html_translation_table(native_context: &mut dyn NativeContext) -> NativeResult {
    let table_kind = native_context.read_int_argument(0);
    let entity_flags = native_context.read_int_argument(1);
    let doctype_flag = entity_flags & ENT_DOCTYPE_MASK;
    let mut translation_items: Vec<(Vec<u8>, String)> = Vec::new();
    for code_point in [0x22u32, 0x26, 0x27, 0x3C, 0x3E] {
        let is_quote_kept = match code_point {
            0x27 => entity_flags & ENT_HTML_QUOTE_SINGLE != 0,
            0x22 => entity_flags & ENT_HTML_QUOTE_DOUBLE != 0,
            _ => true,
        };
        if is_quote_kept && let Some(entity_name) = find_basic_entity(code_point, doctype_flag) {
            translation_items.push((vec![code_point as u8], format!("&{entity_name};")));
        }
    }
    // HTML_ENTITIES
    if table_kind == 1 && doctype_flag != ENT_XML1 {
        let encode_items = if doctype_flag == ENT_HTML5 {
            HTML5_ENCODE_ITEMS
        } else {
            HTML4_ENCODE_ITEMS
        };
        for (char_text, entity_name) in encode_items {
            translation_items.push((char_text.as_bytes().to_vec(), format!("&{entity_name};")));
        }
    }
    translation_items.sort_by(|left_item, right_item| {
        let left_point = String::from_utf8_lossy(&left_item.0)
            .chars()
            .next()
            .map_or(0, u32::from);
        let right_point = String::from_utf8_lossy(&right_item.0)
            .chars()
            .next()
            .map_or(0, u32::from);
        left_point
            .cmp(&right_point)
            .then_with(|| left_item.0.cmp(&right_item.0))
    });
    let mut result_array = PhpArray::create_empty();
    for (char_bytes, entity_text) in translation_items {
        result_array.set_value(
            ArrayKey::create_from_string(PhpString::from(char_bytes)),
            PhpValue::from(entity_text.as_str()),
        );
    }
    Ok(PhpValue::Array(result_array))
}

/// `strip_tags(string $string, array|string|null $allowed_tags = null): string`
pub fn run_strip_tags(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let allowed_value = native_context.read_argument(1);
    let allowed_bytes = match allowed_value {
        PhpValue::Null => None,
        PhpValue::Array(tag_array) => {
            let mut allowed_bytes = Vec::new();
            for (_, tag_value) in tag_array.iterate_entry_items() {
                let tag_text = native_context.convert_to_string(&tag_value.resolve_reference())?;
                allowed_bytes.push(b'<');
                allowed_bytes.extend_from_slice(tag_text.get_byte_slice());
                allowed_bytes.push(b'>');
            }
            Some(allowed_bytes)
        }
        other_value => Some(
            native_context
                .convert_to_string(&other_value)?
                .get_byte_slice()
                .to_vec(),
        ),
    };
    Ok(make_string_value(&strip_tag_bytes(
        source_text.get_byte_slice(),
        allowed_bytes.as_deref(),
    )))
}

/// php-src's `php_strip_tags_ex()` state machine: 0 plain text, 1 in a
/// tag, 2 in `<?php ... ?>`, 3 in `<!...>`, 4 in a comment.
pub fn strip_tag_bytes(source_bytes: &[u8], allowed_bytes: Option<&[u8]>) -> Vec<u8> {
    let allowed_lower = allowed_bytes.map(|allowed_bytes| allowed_bytes.to_ascii_lowercase());
    let mut result_bytes = Vec::with_capacity(source_bytes.len());
    let mut tag_bytes: Vec<u8> = Vec::new();
    let mut parse_state = 0u8;
    let mut nesting_depth = 0usize;
    let mut quote_byte = 0u8;
    let mut last_char = 0u8;
    let mut bracket_depth = 0i64;
    let mut is_xml = false;
    let read_byte = |byte_index: usize| source_bytes.get(byte_index).copied().unwrap_or(0);
    let mut scan_index = 0;
    while scan_index < source_bytes.len() {
        let current_byte = source_bytes[scan_index];
        match parse_state {
            0 => match current_byte {
                0 => {}
                b'<' if quote_byte == 0 => {
                    if read_byte(scan_index + 1).is_ascii_whitespace()
                        || read_byte(scan_index + 1) == 0x0b
                    {
                        result_bytes.push(current_byte);
                    } else {
                        last_char = b'<';
                        parse_state = 1;
                        if allowed_lower.is_some() {
                            tag_bytes.push(b'<');
                        }
                    }
                }
                b'<' => {}
                b'>' => {
                    if nesting_depth > 0 {
                        nesting_depth -= 1;
                    } else if quote_byte == 0 {
                        result_bytes.push(current_byte);
                    }
                }
                other_byte => result_bytes.push(other_byte),
            },
            1 => match current_byte {
                0 => {}
                b'<' => {
                    if quote_byte != 0 {
                    } else if read_byte(scan_index + 1).is_ascii_whitespace()
                        || read_byte(scan_index + 1) == 0x0b
                    {
                        if allowed_lower.is_some() {
                            tag_bytes.push(current_byte);
                        }
                    } else {
                        nesting_depth += 1;
                    }
                }
                b'>' => {
                    if nesting_depth > 0 {
                        nesting_depth -= 1;
                    } else if quote_byte != 0 {
                    } else {
                        last_char = b'>';
                        if is_xml && scan_index >= 1 && source_bytes[scan_index - 1] == b'-' {
                        } else {
                            quote_byte = 0;
                            parse_state = 0;
                            is_xml = false;
                            if let Some(allowed_lower) = &allowed_lower {
                                tag_bytes.push(b'>');
                                if find_allowed_tag(&tag_bytes, allowed_lower) {
                                    result_bytes.extend_from_slice(&tag_bytes);
                                }
                                tag_bytes.clear();
                            }
                        }
                    }
                }
                b'"' | b'\'' => {
                    if scan_index != 0 && (quote_byte == 0 || current_byte == quote_byte) {
                        quote_byte = if quote_byte != 0 { 0 } else { current_byte };
                    }
                    if allowed_lower.is_some() {
                        tag_bytes.push(current_byte);
                    }
                }
                b'!' if scan_index >= 1 && source_bytes[scan_index - 1] == b'<' => {
                    parse_state = 3;
                    last_char = current_byte;
                }
                b'?' if scan_index >= 1 && source_bytes[scan_index - 1] == b'<' => {
                    bracket_depth = 0;
                    parse_state = 2;
                }
                other_byte => {
                    if allowed_lower.is_some() {
                        tag_bytes.push(other_byte);
                    }
                }
            },
            2 => match current_byte {
                b'(' if last_char != b'"' && last_char != b'\'' => {
                    last_char = b'(';
                    bracket_depth += 1;
                }
                b')' if last_char != b'"' && last_char != b'\'' => {
                    last_char = b')';
                    bracket_depth -= 1;
                }
                b'>' => {
                    if nesting_depth > 0 {
                        nesting_depth -= 1;
                    } else if quote_byte != 0 {
                    } else if bracket_depth == 0
                        && scan_index >= 1
                        && last_char != b'"'
                        && source_bytes[scan_index - 1] == b'?'
                    {
                        quote_byte = 0;
                        parse_state = 0;
                        tag_bytes.clear();
                    }
                }
                b'"' | b'\'' => {
                    if scan_index >= 1 && source_bytes[scan_index - 1] != b'\\' {
                        if last_char == current_byte {
                            last_char = 0;
                        } else if last_char != b'\\' {
                            last_char = current_byte;
                        }
                        if scan_index != 0 && (quote_byte == 0 || current_byte == quote_byte) {
                            quote_byte = if quote_byte != 0 { 0 } else { current_byte };
                        }
                    }
                }
                b'l' | b'L'
                    if scan_index > 4
                        && matches!(source_bytes[scan_index - 1], b'm' | b'M')
                        && matches!(source_bytes[scan_index - 2], b'x' | b'X')
                        && source_bytes[scan_index - 3] == b'?'
                        && source_bytes[scan_index - 4] == b'<' =>
                {
                    parse_state = 1;
                    is_xml = true;
                }
                _ => {}
            },
            3 => match current_byte {
                b'>' => {
                    if nesting_depth > 0 {
                        nesting_depth -= 1;
                    } else if quote_byte == 0 {
                        parse_state = 0;
                        tag_bytes.clear();
                    }
                }
                b'"' | b'\'' => {
                    if scan_index != 0
                        && source_bytes[scan_index - 1] != b'\\'
                        && (quote_byte == 0 || current_byte == quote_byte)
                    {
                        quote_byte = if quote_byte != 0 { 0 } else { current_byte };
                    }
                }
                b'-' if scan_index >= 2
                    && source_bytes[scan_index - 1] == b'-'
                    && source_bytes[scan_index - 2] == b'!' =>
                {
                    parse_state = 4;
                }
                b'E' | b'e'
                    if scan_index > 6
                        && source_bytes[scan_index - 6..scan_index]
                            .eq_ignore_ascii_case(b"doctyp") =>
                {
                    parse_state = 1;
                }
                _ => {}
            },
            _ => {
                if current_byte == b'>'
                    && quote_byte == 0
                    && scan_index >= 2
                    && source_bytes[scan_index - 1] == b'-'
                    && source_bytes[scan_index - 2] == b'-'
                {
                    quote_byte = 0;
                    parse_state = 0;
                    tag_bytes.clear();
                }
            }
        }
        scan_index += 1;
    }
    result_bytes
}

/// php-src's `php_tag_find()`: `<a href="x">` and `</a>` both match `<a>`
/// in the allowed list.
fn find_allowed_tag(tag_bytes: &[u8], allowed_lower: &[u8]) -> bool {
    if tag_bytes.is_empty() {
        return false;
    }
    let mut normalized_bytes = Vec::with_capacity(tag_bytes.len());
    let mut has_started = false;
    for (byte_index, tag_byte) in tag_bytes.iter().enumerate() {
        let lower_byte = tag_byte.to_ascii_lowercase();
        match lower_byte {
            b'<' => normalized_bytes.push(lower_byte),
            b'>' => break,
            whitespace_byte if whitespace_byte.is_ascii_whitespace() || whitespace_byte == 0x0b => {
                if has_started {
                    break;
                }
            }
            other_byte => {
                has_started = true;
                let previous_byte = if byte_index > 0 {
                    tag_bytes[byte_index - 1]
                } else {
                    0
                };
                let next_byte = tag_bytes.get(byte_index + 1).copied().unwrap_or(0);
                if other_byte != b'/' || (previous_byte != b'<' && next_byte != b'>') {
                    normalized_bytes.push(other_byte);
                }
            }
        }
    }
    normalized_bytes.push(b'>');
    allowed_lower
        .windows(normalized_bytes.len())
        .any(|window_slice| window_slice == normalized_bytes.as_slice())
}
