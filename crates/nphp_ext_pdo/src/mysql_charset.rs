//! The character sets mysqlnd knows (php-src's `mysqlnd_charset.c`): their
//! numbers and names, and the escaping of strings for SQL, which keeps a
//! valid multibyte character whole so its trailing bytes are never taken
//! for a quote or a backslash.

/// How a character set's multibyte characters are recognised (php-src's
/// `mb_valid` and `mb_charlen` functions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharsetKind {
    SingleByte,
    Big5,
    Cp932,
    Eucjpms,
    Euckr,
    Gb18030,
    Gb2312,
    Gbk,
    Sjis,
    Ucs2,
    Ujis,
    Utf16,
    Utf32,
    Utf8Mb3,
    Utf8Mb4,
}

/// A character set (php-src's `MYSQLND_CHARSET`).
#[derive(Debug, Clone, Copy)]
pub struct CharsetEntry {
    pub charset_number: u32,
    pub charset_kind: CharsetKind,
}

/// The utf8mb4 collation mysqlnd falls back to (`MYSQLND_UTF8_MB4_DEFAULT_ID`).
pub const UTF8_MB4_DEFAULT_NUMBER: u32 = 45;

/// php-src's `mysqlnd_find_charset_name()`: the first entry of a name,
/// compared without case.
pub fn find_charset_by_name(charset_name: &[u8]) -> Option<CharsetEntry> {
    CHARSET_ENTRY_ITEMS
        .iter()
        .find(|(_, entry_name, _)| entry_name.as_bytes().eq_ignore_ascii_case(charset_name))
        .map(|(charset_number, _, charset_kind)| CharsetEntry {
            charset_number: *charset_number,
            charset_kind: *charset_kind,
        })
}

/// php-src's `mysqlnd_find_charset_nr()`.
pub fn find_charset_by_number(charset_number: u32) -> Option<CharsetEntry> {
    CHARSET_ENTRY_ITEMS
        .iter()
        .find(|(entry_number, _, _)| *entry_number == charset_number)
        .map(|(entry_number, _, charset_kind)| CharsetEntry {
            charset_number: *entry_number,
            charset_kind: *charset_kind,
        })
}

/// php-src's `mysqlnd_cset_escape_slashes()`: `\0`, `\n`, `\r`, `\`, `'`,
/// `"` and `\x1a` escaped with a backslash.
pub fn escape_with_slashes(charset_entry: &CharsetEntry, unescaped_bytes: &[u8]) -> Vec<u8> {
    let charset_kind = charset_entry.charset_kind;
    let mut escaped_bytes = Vec::with_capacity(unescaped_bytes.len() * 2);
    let mut byte_index = 0;
    while byte_index < unescaped_bytes.len() {
        let current_byte = unescaped_bytes[byte_index];
        let mut escape_byte: Option<u8> = None;
        if u32::from(current_byte) >= find_lowest_multibyte(charset_kind) {
            let character_length =
                check_valid_multibyte(charset_kind, &unescaped_bytes[byte_index..]);
            if character_length > 0 {
                let character_end = (byte_index + character_length).min(unescaped_bytes.len());
                escaped_bytes.extend_from_slice(&unescaped_bytes[byte_index..character_end]);
                byte_index = character_end;
                continue;
            }
            if find_multibyte_length(charset_kind, current_byte) > 1 {
                escape_byte = Some(current_byte);
            }
        }
        if escape_byte.is_none() {
            escape_byte = match current_byte {
                0 => Some(b'0'),
                b'\n' => Some(b'n'),
                b'\r' => Some(b'r'),
                b'\\' | b'\'' | b'"' => Some(current_byte),
                0x1A => Some(b'Z'),
                _ => None,
            };
        }
        match escape_byte {
            Some(escape_byte) => {
                escaped_bytes.push(b'\\');
                escaped_bytes.push(escape_byte);
            }
            None => escaped_bytes.push(current_byte),
        }
        byte_index += 1;
    }
    escaped_bytes
}

/// php-src's `mysqlnd_cset_escape_quotes()`, for `NO_BACKSLASH_ESCAPES`:
/// only `'` is doubled.
pub fn escape_with_quotes(charset_entry: &CharsetEntry, unescaped_bytes: &[u8]) -> Vec<u8> {
    let charset_kind = charset_entry.charset_kind;
    let mut escaped_bytes = Vec::with_capacity(unescaped_bytes.len() * 2);
    let mut byte_index = 0;
    while byte_index < unescaped_bytes.len() {
        let current_byte = unescaped_bytes[byte_index];
        if u32::from(current_byte) >= find_lowest_multibyte(charset_kind) {
            let character_length =
                check_valid_multibyte(charset_kind, &unescaped_bytes[byte_index..]);
            if character_length > 0 {
                let character_end = (byte_index + character_length).min(unescaped_bytes.len());
                escaped_bytes.extend_from_slice(&unescaped_bytes[byte_index..character_end]);
                byte_index = character_end;
                continue;
            }
        }
        if current_byte == b'\'' {
            escaped_bytes.extend_from_slice(b"''");
        } else {
            escaped_bytes.push(current_byte);
        }
        byte_index += 1;
    }
    escaped_bytes
}

/// The lowest byte that may start a multibyte character (`LOWEST_MB_*`).
fn find_lowest_multibyte(charset_kind: CharsetKind) -> u32 {
    match charset_kind {
        CharsetKind::SingleByte => 0x100,
        CharsetKind::Big5 | CharsetKind::Gb2312 => 0xA1,
        CharsetKind::Ucs2 | CharsetKind::Utf16 | CharsetKind::Utf32 | CharsetKind::Gb18030 => 0,
        _ => 0x80,
    }
}

/// The length of the valid multibyte character at the start of
/// `byte_slice`, 0 when there is none (php-src's `check_mb_*`).
fn check_valid_multibyte(charset_kind: CharsetKind, byte_slice: &[u8]) -> usize {
    let read_byte = |byte_index: usize| byte_slice.get(byte_index).copied().unwrap_or(0);
    let available_length = byte_slice.len();
    let first_byte = read_byte(0);
    match charset_kind {
        CharsetKind::SingleByte => 0,
        CharsetKind::Utf8Mb3 | CharsetKind::Utf8Mb4 => {
            let sequence_length =
                check_utf8_sequence(byte_slice, charset_kind == CharsetKind::Utf8Mb4);
            if sequence_length > 1 {
                sequence_length
            } else {
                0
            }
        }
        CharsetKind::Big5 => {
            let is_tail = |tail_byte: u8| {
                (0x40..=0x7E).contains(&tail_byte) || (0xA1..=0xFE).contains(&tail_byte)
            };
            if (0xA1..=0xF9).contains(&first_byte) && available_length > 1 && is_tail(read_byte(1))
            {
                2
            } else {
                0
            }
        }
        CharsetKind::Cp932 | CharsetKind::Sjis => {
            let is_head = |head_byte: u8| {
                (0x81..=0x9F).contains(&head_byte) || (0xE0..=0xFC).contains(&head_byte)
            };
            let is_tail = |tail_byte: u8| {
                (0x40..=0x7E).contains(&tail_byte) || (0x80..=0xFC).contains(&tail_byte)
            };
            if is_head(first_byte) && available_length > 1 && is_tail(read_byte(1)) {
                2
            } else {
                0
            }
        }
        CharsetKind::Euckr => {
            if available_length <= 1 || first_byte < 0x80 {
                0
            } else if (0xA1..=0xFE).contains(&read_byte(1)) {
                2
            } else {
                0
            }
        }
        CharsetKind::Eucjpms | CharsetKind::Ujis => {
            let is_valid = |code_byte: u8| (0xA1..=0xFE).contains(&code_byte);
            let is_kata = |code_byte: u8| (0xA1..=0xDF).contains(&code_byte);
            if first_byte < 0x80 {
                return 0;
            }
            // ujis reads the second byte without checking the length.
            let has_second = charset_kind == CharsetKind::Ujis || available_length > 1;
            if has_second
                && ((is_valid(first_byte) && is_valid(read_byte(1)))
                    || (first_byte == 0x8E && is_kata(read_byte(1))))
            {
                2
            } else if first_byte == 0x8F
                && available_length > 2
                && is_valid(read_byte(1))
                && is_valid(read_byte(2))
            {
                3
            } else {
                0
            }
        }
        CharsetKind::Gb2312 => {
            if (0xA1..=0xF7).contains(&first_byte)
                && available_length > 1
                && (0xA1..=0xFE).contains(&read_byte(1))
            {
                2
            } else {
                0
            }
        }
        CharsetKind::Gbk => {
            let tail_byte = read_byte(1);
            if (0x81..=0xFE).contains(&first_byte)
                && available_length > 1
                && ((0x40..=0x7E).contains(&tail_byte) || (0x80..=0xFE).contains(&tail_byte))
            {
                2
            } else {
                0
            }
        }
        CharsetKind::Ucs2 => 2,
        CharsetKind::Utf32 => 4,
        CharsetKind::Utf16 => {
            if available_length < 2 {
                return 0;
            }
            if first_byte & 0xFC == 0xD8 {
                if available_length >= 4 && read_byte(2) & 0xFC == 0xDC {
                    4
                } else {
                    0
                }
            } else if first_byte & 0xFC == 0xDC {
                0
            } else {
                2
            }
        }
        CharsetKind::Gb18030 => {
            let is_odd = |code_byte: u8| (0x81..=0xFE).contains(&code_byte);
            let is_even_two = |code_byte: u8| {
                (0x40..=0x7E).contains(&code_byte) || (0x80..=0xFE).contains(&code_byte)
            };
            let is_even_four = |code_byte: u8| (0x30..=0x39).contains(&code_byte);
            if available_length <= 1 || !is_odd(first_byte) {
                0
            } else if is_even_two(read_byte(1)) {
                2
            } else if available_length > 3
                && is_even_four(read_byte(1))
                && is_odd(read_byte(2))
                && is_even_four(read_byte(3))
            {
                4
            } else {
                0
            }
        }
    }
}

/// php-src's `check_mb_utf8_sequence()` (and its utf8mb3 form, which
/// stops at three bytes).
fn check_utf8_sequence(byte_slice: &[u8], allows_four_bytes: bool) -> usize {
    let Some(&first_byte) = byte_slice.first() else {
        return 0;
    };
    let is_continuation = |byte_index: usize| {
        byte_slice
            .get(byte_index)
            .is_some_and(|code_byte| (code_byte ^ 0x80) < 0x40)
    };
    if first_byte < 0x80 {
        return 1;
    }
    if first_byte < 0xC2 {
        return 0;
    }
    if first_byte < 0xE0 {
        return if byte_slice.len() >= 2 && is_continuation(1) {
            2
        } else {
            0
        };
    }
    if first_byte < 0xF0 {
        if byte_slice.len() < 3
            || !(is_continuation(1)
                && is_continuation(2)
                && (first_byte >= 0xE1 || byte_slice[1] >= 0xA0))
        {
            return 0;
        }
        return 3;
    }
    if allows_four_bytes && first_byte < 0xF5 {
        if byte_slice.len() < 4
            || !(is_continuation(1)
                && is_continuation(2)
                && is_continuation(3)
                && (first_byte >= 0xF1 || byte_slice[1] >= 0x90)
                && (first_byte <= 0xF3 || byte_slice[1] <= 0x8F))
        {
            return 0;
        }
        return 4;
    }
    0
}

/// The length a lead byte announces (php-src's `mysqlnd_mbcharlen_*`).
fn find_multibyte_length(charset_kind: CharsetKind, lead_byte: u8) -> usize {
    match charset_kind {
        CharsetKind::SingleByte => 1,
        CharsetKind::Utf8Mb3 | CharsetKind::Utf8Mb4 => match lead_byte {
            0x00..=0x7F => 1,
            0x80..=0xC1 => 0,
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 if charset_kind == CharsetKind::Utf8Mb4 => 4,
            _ => 0,
        },
        CharsetKind::Big5 => {
            if (0xA1..=0xF9).contains(&lead_byte) {
                2
            } else {
                1
            }
        }
        CharsetKind::Cp932 | CharsetKind::Sjis => {
            if (0x81..=0x9F).contains(&lead_byte) || (0xE0..=0xFC).contains(&lead_byte) {
                2
            } else {
                1
            }
        }
        CharsetKind::Euckr => {
            if (0xA1..=0xFE).contains(&lead_byte) {
                2
            } else {
                1
            }
        }
        CharsetKind::Eucjpms | CharsetKind::Ujis => {
            if (0xA1..=0xFE).contains(&lead_byte) || lead_byte == 0x8E {
                2
            } else if lead_byte == 0x8F {
                3
            } else {
                1
            }
        }
        CharsetKind::Gb2312 => {
            if (0xA1..=0xF7).contains(&lead_byte) {
                2
            } else {
                1
            }
        }
        CharsetKind::Gbk => {
            if (0x81..=0xFE).contains(&lead_byte) {
                2
            } else {
                1
            }
        }
        CharsetKind::Ucs2 => 2,
        CharsetKind::Utf32 => 4,
        CharsetKind::Utf16 => {
            if lead_byte & 0xFC == 0xD8 {
                4
            } else {
                2
            }
        }
        CharsetKind::Gb18030 => usize::from(!(0x81..=0xFE).contains(&lead_byte)),
    }
}

/// php-src's `mysqlnd_charsets`, in its order (the first entry of a name
/// is the one a name finds).
const CHARSET_ENTRY_ITEMS: &[(u32, &str, CharsetKind)] = &[
    (1, "big5", CharsetKind::Big5),
    (3, "dec8", CharsetKind::SingleByte),
    (4, "cp850", CharsetKind::SingleByte),
    (6, "hp8", CharsetKind::SingleByte),
    (7, "koi8r", CharsetKind::SingleByte),
    (8, "latin1", CharsetKind::SingleByte),
    (5, "latin1", CharsetKind::SingleByte),
    (9, "latin2", CharsetKind::SingleByte),
    (2, "latin2", CharsetKind::SingleByte),
    (10, "swe7", CharsetKind::SingleByte),
    (11, "ascii", CharsetKind::SingleByte),
    (12, "ujis", CharsetKind::Ujis),
    (13, "sjis", CharsetKind::Sjis),
    (16, "hebrew", CharsetKind::SingleByte),
    (17, "filename", CharsetKind::SingleByte),
    (18, "tis620", CharsetKind::SingleByte),
    (19, "euckr", CharsetKind::Euckr),
    (21, "latin2", CharsetKind::SingleByte),
    (27, "latin2", CharsetKind::SingleByte),
    (22, "koi8u", CharsetKind::SingleByte),
    (24, "gb2312", CharsetKind::Gb2312),
    (25, "greek", CharsetKind::SingleByte),
    (26, "cp1250", CharsetKind::SingleByte),
    (28, "gbk", CharsetKind::Gbk),
    (30, "latin5", CharsetKind::SingleByte),
    (31, "latin1", CharsetKind::SingleByte),
    (15, "latin1", CharsetKind::SingleByte),
    (32, "armscii8", CharsetKind::SingleByte),
    (33, "utf8", CharsetKind::Utf8Mb3),
    (35, "ucs2", CharsetKind::Ucs2),
    (36, "cp866", CharsetKind::SingleByte),
    (37, "keybcs2", CharsetKind::SingleByte),
    (38, "macce", CharsetKind::SingleByte),
    (39, "macroman", CharsetKind::SingleByte),
    (40, "cp852", CharsetKind::SingleByte),
    (41, "latin7", CharsetKind::SingleByte),
    (20, "latin7", CharsetKind::SingleByte),
    (57, "cp1256", CharsetKind::SingleByte),
    (59, "cp1257", CharsetKind::SingleByte),
    (63, "binary", CharsetKind::SingleByte),
    (97, "eucjpms", CharsetKind::Eucjpms),
    (29, "cp1257", CharsetKind::SingleByte),
    (31, "latin1", CharsetKind::SingleByte),
    (34, "cp1250", CharsetKind::SingleByte),
    (42, "latin7", CharsetKind::SingleByte),
    (43, "macce", CharsetKind::SingleByte),
    (44, "cp1250", CharsetKind::SingleByte),
    (45, "utf8mb4", CharsetKind::Utf8Mb4),
    (46, "utf8mb4", CharsetKind::Utf8Mb4),
    (47, "latin1", CharsetKind::SingleByte),
    (48, "latin1", CharsetKind::SingleByte),
    (49, "latin1", CharsetKind::SingleByte),
    (51, "cp1251", CharsetKind::SingleByte),
    (14, "cp1251", CharsetKind::SingleByte),
    (23, "cp1251", CharsetKind::SingleByte),
    (50, "cp1251", CharsetKind::SingleByte),
    (52, "cp1251", CharsetKind::SingleByte),
    (53, "macroman", CharsetKind::SingleByte),
    (54, "utf16", CharsetKind::Utf16),
    (55, "utf16", CharsetKind::Utf16),
    (56, "utf16le", CharsetKind::Utf16),
    (58, "cp1257", CharsetKind::SingleByte),
    (60, "utf32", CharsetKind::Utf32),
    (61, "utf32", CharsetKind::Utf32),
    (62, "utf16le", CharsetKind::Utf16),
    (64, "armscii8", CharsetKind::SingleByte),
    (65, "ascii", CharsetKind::SingleByte),
    (66, "cp1250", CharsetKind::SingleByte),
    (67, "cp1256", CharsetKind::SingleByte),
    (68, "cp866", CharsetKind::SingleByte),
    (69, "dec8", CharsetKind::SingleByte),
    (70, "greek", CharsetKind::SingleByte),
    (71, "hebrew", CharsetKind::SingleByte),
    (72, "hp8", CharsetKind::SingleByte),
    (73, "keybcs2", CharsetKind::SingleByte),
    (74, "koi8r", CharsetKind::SingleByte),
    (75, "koi8u", CharsetKind::SingleByte),
    (77, "latin2", CharsetKind::SingleByte),
    (78, "latin5", CharsetKind::SingleByte),
    (79, "latin7", CharsetKind::SingleByte),
    (80, "cp850", CharsetKind::SingleByte),
    (81, "cp852", CharsetKind::SingleByte),
    (82, "swe7", CharsetKind::SingleByte),
    (83, "utf8", CharsetKind::Utf8Mb3),
    (84, "big5", CharsetKind::Big5),
    (85, "euckr", CharsetKind::Euckr),
    (86, "gb2312", CharsetKind::Gb2312),
    (87, "gbk", CharsetKind::Gbk),
    (88, "sjis", CharsetKind::Sjis),
    (89, "tis620", CharsetKind::SingleByte),
    (90, "ucs2", CharsetKind::Ucs2),
    (91, "ujis", CharsetKind::Ujis),
    (92, "geostd8", CharsetKind::SingleByte),
    (93, "geostd8", CharsetKind::SingleByte),
    (94, "latin1", CharsetKind::SingleByte),
    (95, "cp932", CharsetKind::Cp932),
    (96, "cp932", CharsetKind::Cp932),
    (97, "eucjpms", CharsetKind::Eucjpms),
    (98, "eucjpms", CharsetKind::Eucjpms),
    (99, "cp1250", CharsetKind::SingleByte),
    (128, "ucs2", CharsetKind::Ucs2),
    (129, "ucs2", CharsetKind::Ucs2),
    (130, "ucs2", CharsetKind::Ucs2),
    (131, "ucs2", CharsetKind::Ucs2),
    (132, "ucs2", CharsetKind::Ucs2),
    (133, "ucs2", CharsetKind::Ucs2),
    (134, "ucs2", CharsetKind::Ucs2),
    (135, "ucs2", CharsetKind::Ucs2),
    (136, "ucs2", CharsetKind::Ucs2),
    (137, "ucs2", CharsetKind::Ucs2),
    (138, "ucs2", CharsetKind::Ucs2),
    (139, "ucs2", CharsetKind::Ucs2),
    (140, "ucs2", CharsetKind::Ucs2),
    (141, "ucs2", CharsetKind::Ucs2),
    (142, "ucs2", CharsetKind::Ucs2),
    (143, "ucs2", CharsetKind::Ucs2),
    (144, "ucs2", CharsetKind::Ucs2),
    (145, "ucs2", CharsetKind::Ucs2),
    (146, "ucs2", CharsetKind::Ucs2),
    (147, "ucs2", CharsetKind::Ucs2),
    (148, "ucs2", CharsetKind::Ucs2),
    (149, "ucs2", CharsetKind::Ucs2),
    (150, "ucs2", CharsetKind::Ucs2),
    (151, "ucs2", CharsetKind::Ucs2),
    (160, "utf32", CharsetKind::Utf32),
    (161, "utf32", CharsetKind::Utf32),
    (162, "utf32", CharsetKind::Utf32),
    (163, "utf32", CharsetKind::Utf32),
    (164, "utf32", CharsetKind::Utf32),
    (165, "utf32", CharsetKind::Utf32),
    (166, "utf32", CharsetKind::Utf32),
    (167, "utf32", CharsetKind::Utf32),
    (168, "utf32", CharsetKind::Utf32),
    (169, "utf32", CharsetKind::Utf32),
    (170, "utf32", CharsetKind::Utf32),
    (171, "utf32", CharsetKind::Utf32),
    (172, "utf32", CharsetKind::Utf32),
    (173, "utf32", CharsetKind::Utf32),
    (174, "utf32", CharsetKind::Utf32),
    (175, "utf32", CharsetKind::Utf32),
    (176, "utf32", CharsetKind::Utf32),
    (177, "utf32", CharsetKind::Utf32),
    (178, "utf32", CharsetKind::Utf32),
    (179, "utf32", CharsetKind::Utf32),
    (180, "utf32", CharsetKind::Utf32),
    (181, "utf32", CharsetKind::Utf32),
    (182, "utf32", CharsetKind::Utf32),
    (183, "utf32", CharsetKind::Utf32),
    (192, "utf8", CharsetKind::Utf8Mb3),
    (193, "utf8", CharsetKind::Utf8Mb3),
    (194, "utf8", CharsetKind::Utf8Mb3),
    (195, "utf8", CharsetKind::Utf8Mb3),
    (196, "utf8", CharsetKind::Utf8Mb3),
    (197, "utf8", CharsetKind::Utf8Mb3),
    (198, "utf8", CharsetKind::Utf8Mb3),
    (199, "utf8", CharsetKind::Utf8Mb3),
    (200, "utf8", CharsetKind::Utf8Mb3),
    (201, "utf8", CharsetKind::Utf8Mb3),
    (202, "utf8", CharsetKind::Utf8Mb3),
    (203, "utf8", CharsetKind::Utf8Mb3),
    (204, "utf8", CharsetKind::Utf8Mb3),
    (205, "utf8", CharsetKind::Utf8Mb3),
    (206, "utf8", CharsetKind::Utf8Mb3),
    (207, "utf8", CharsetKind::Utf8Mb3),
    (208, "utf8", CharsetKind::Utf8Mb3),
    (209, "utf8", CharsetKind::Utf8Mb3),
    (210, "utf8", CharsetKind::Utf8Mb3),
    (211, "utf8", CharsetKind::Utf8Mb3),
    (212, "utf8", CharsetKind::Utf8Mb3),
    (213, "utf8", CharsetKind::Utf8Mb3),
    (214, "utf8", CharsetKind::Utf8Mb3),
    (215, "utf8", CharsetKind::Utf8Mb3),
    (224, "utf8mb4", CharsetKind::Utf8Mb4),
    (225, "utf8mb4", CharsetKind::Utf8Mb4),
    (226, "utf8mb4", CharsetKind::Utf8Mb4),
    (227, "utf8mb4", CharsetKind::Utf8Mb4),
    (228, "utf8mb4", CharsetKind::Utf8Mb4),
    (229, "utf8mb4", CharsetKind::Utf8Mb4),
    (230, "utf8mb4", CharsetKind::Utf8Mb4),
    (231, "utf8mb4", CharsetKind::Utf8Mb4),
    (232, "utf8mb4", CharsetKind::Utf8Mb4),
    (233, "utf8mb4", CharsetKind::Utf8Mb4),
    (234, "utf8mb4", CharsetKind::Utf8Mb4),
    (235, "utf8mb4", CharsetKind::Utf8Mb4),
    (236, "utf8mb4", CharsetKind::Utf8Mb4),
    (237, "utf8mb4", CharsetKind::Utf8Mb4),
    (238, "utf8mb4", CharsetKind::Utf8Mb4),
    (239, "utf8mb4", CharsetKind::Utf8Mb4),
    (240, "utf8mb4", CharsetKind::Utf8Mb4),
    (241, "utf8mb4", CharsetKind::Utf8Mb4),
    (242, "utf8mb4", CharsetKind::Utf8Mb4),
    (243, "utf8mb4", CharsetKind::Utf8Mb4),
    (244, "utf8mb4", CharsetKind::Utf8Mb4),
    (245, "utf8mb4", CharsetKind::Utf8Mb4),
    (246, "utf8mb4", CharsetKind::Utf8Mb4),
    (247, "utf8mb4", CharsetKind::Utf8Mb4),
    (248, "gb18030", CharsetKind::Gb18030),
    (249, "gb18030", CharsetKind::Gb18030),
    (254, "utf8", CharsetKind::Utf8Mb4),
    (255, "utf8mb4", CharsetKind::Utf8Mb4),
    (256, "utf8mb4", CharsetKind::Utf8Mb4),
    (257, "utf8mb4", CharsetKind::Utf8Mb4),
    (258, "utf8mb4", CharsetKind::Utf8Mb4),
    (259, "utf8mb4", CharsetKind::Utf8Mb4),
    (260, "utf8mb4", CharsetKind::Utf8Mb4),
    (261, "utf8mb4", CharsetKind::Utf8Mb4),
    (262, "utf8mb4", CharsetKind::Utf8Mb4),
    (263, "utf8mb4", CharsetKind::Utf8Mb4),
    (264, "utf8mb4", CharsetKind::Utf8Mb4),
    (265, "utf8mb4", CharsetKind::Utf8Mb4),
    (266, "utf8mb4", CharsetKind::Utf8Mb4),
    (267, "utf8mb4", CharsetKind::Utf8Mb4),
    (268, "utf8mb4", CharsetKind::Utf8Mb4),
    (269, "utf8mb4", CharsetKind::Utf8Mb4),
    (270, "utf8mb4", CharsetKind::Utf8Mb4),
    (271, "utf8mb4", CharsetKind::Utf8Mb4),
    (272, "utf8mb4", CharsetKind::Utf8Mb4),
    (273, "utf8mb4", CharsetKind::Utf8Mb4),
    (274, "utf8mb4", CharsetKind::Utf8Mb4),
    (275, "utf8mb4", CharsetKind::Utf8Mb4),
    (276, "utf8mb4", CharsetKind::Utf8Mb4),
    (277, "utf8mb4", CharsetKind::Utf8Mb4),
    (278, "utf8mb4", CharsetKind::Utf8Mb4),
    (279, "utf8mb4", CharsetKind::Utf8Mb4),
    (280, "utf8mb4", CharsetKind::Utf8Mb4),
    (281, "utf8mb4", CharsetKind::Utf8Mb4),
    (282, "utf8mb4", CharsetKind::Utf8Mb4),
    (283, "utf8mb4", CharsetKind::Utf8Mb4),
    (284, "utf8mb4", CharsetKind::Utf8Mb4),
    (285, "utf8mb4", CharsetKind::Utf8Mb4),
    (286, "utf8mb4", CharsetKind::Utf8Mb4),
    (287, "utf8mb4", CharsetKind::Utf8Mb4),
    (288, "utf8mb4", CharsetKind::Utf8Mb4),
    (289, "utf8mb4", CharsetKind::Utf8Mb4),
    (290, "utf8mb4", CharsetKind::Utf8Mb4),
    (291, "utf8mb4", CharsetKind::Utf8Mb4),
    (292, "utf8mb4", CharsetKind::Utf8Mb4),
    (293, "utf8mb4", CharsetKind::Utf8Mb4),
    (294, "utf8mb4", CharsetKind::Utf8Mb4),
    (295, "utf8mb4", CharsetKind::Utf8Mb4),
    (296, "utf8mb4", CharsetKind::Utf8Mb4),
    (297, "utf8mb4", CharsetKind::Utf8Mb4),
    (298, "utf8mb4", CharsetKind::Utf8Mb4),
    (299, "utf8mb4", CharsetKind::Utf8Mb4),
    (300, "utf8mb4", CharsetKind::Utf8Mb4),
    (303, "utf8mb4", CharsetKind::Utf8Mb4),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_with_slashes_keeps_multibyte_characters() {
        let utf8_entry = find_charset_by_name(b"UTF8MB4").expect("utf8mb4 is known");
        assert_eq!(utf8_entry.charset_number, 45);
        assert_eq!(
            escape_with_slashes(&utf8_entry, "a'b\"\\\0\n\r\x1aé".as_bytes()),
            "a\\'b\\\"\\\\\\0\\n\\r\\Zé".as_bytes()
        );
        let gbk_entry = find_charset_by_name(b"gbk").expect("gbk is known");
        assert_eq!(
            escape_with_slashes(&gbk_entry, b"\xbf\x5c'"),
            b"\xbf\x5c\\'"
        );
        assert_eq!(escape_with_quotes(&utf8_entry, b"a'b\\"), b"a''b\\");
    }
}
