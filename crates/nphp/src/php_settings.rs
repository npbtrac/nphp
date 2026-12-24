//! PHP's settings (epic 16, #126, story 4), shared by interpreter mode
//! and the runtime of compiled programs: PHP 8.5.13's settings with
//! their built-in values and who may change them, the five settings
//! nphp has itself, PHP's way of reading their values, and
//! `ini_parse_quantity`.
//!
//! nphp has five settings of its own (`display_errors`,
//! `error_reporting`, `log_errors`, `max_execution_time`,
//! `memory_limit`): a script and its owner may change them. Every other
//! setting of PHP keeps PHP's built-in value, which `ini_get` gives;
//! changing one waits for epic 30 (#140).
//!
//! A compiled program carries the values it was compiled with as a
//! block of records ([`SettingsBlock`]): each is its length (4 bytes,
//! little-endian; [`NULL_RECORD`] for none) and its bytes. The first
//! five are the values of nphp's settings when the script starts, then
//! the ini file read (`php_ini_loaded_file`), the files of the scanned
//! folders (`php_ini_scanned_files`), then the configuration's entries
//! (`get_cfg_var`), a name and a value each.

use core::fmt::Write;

use crate::native_layout::BUILT_IN_MEMORY_LIMIT;
use crate::php_messages::{DISPLAY_ERRORS, DISPLAY_OFF, DISPLAY_OUTPUT};
use crate::script_memory::{find_memory_usage, find_real_size};

/// PHP 8.5.13's settings (`php -n`), one a line, sorted: the name, a
/// tab, who may change it (the bits of [`USER_ACCESS`], 2 for a folder's
/// file, 4 for the system), and, after another tab, the built-in value
/// (none: `null`).
pub const PHP_SETTING_ITEMS: &str = include_str!("php_setting_items.txt");

/// The bit of a setting a script may change with `ini_set`.
pub const USER_ACCESS: u8 = 1;

/// The length of a record of a [`SettingsBlock`] that has no value.
pub const NULL_RECORD: u32 = u32::MAX;

/// The entries the command line's PHP puts in its configuration, which
/// `get_cfg_var` gives: the first before any ini file, which can change
/// it; the others after the ini files, which can't change them (only
/// `-d` can).
pub const CLI_CONFIG_ITEMS: [(&str, &str); 6] = [
    ("display_errors", "1"),
    ("html_errors", "0"),
    ("implicit_flush", "1"),
    ("max_execution_time", "0"),
    ("max_input_time", "-1"),
    ("output_buffering", "0"),
];
/// How many of [`CLI_CONFIG_ITEMS`] come before the ini files.
pub const CLI_FIRST_COUNT: usize = 1;

/// The settings nphp has itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnSetting {
    DisplayErrors = 0,
    ErrorReporting = 1,
    LogErrors = 2,
    MaxExecutionTime = 3,
    MemoryLimit = 4,
}

/// How many settings nphp has itself.
pub const OWN_SETTING_COUNT: usize = 5;

impl OwnSetting {
    pub const ALL_SETTINGS: [OwnSetting; OWN_SETTING_COUNT] = [
        OwnSetting::DisplayErrors,
        OwnSetting::ErrorReporting,
        OwnSetting::LogErrors,
        OwnSetting::MaxExecutionTime,
        OwnSetting::MemoryLimit,
    ];

    pub fn find_setting_name(self) -> &'static str {
        match self {
            OwnSetting::DisplayErrors => "display_errors",
            OwnSetting::ErrorReporting => "error_reporting",
            OwnSetting::LogErrors => "log_errors",
            OwnSetting::MaxExecutionTime => "max_execution_time",
            OwnSetting::MemoryLimit => "memory_limit",
        }
    }

    /// The setting of this name (as PHP, the case counts).
    pub fn find_own_setting(setting_name: &[u8]) -> Option<OwnSetting> {
        OwnSetting::ALL_SETTINGS
            .into_iter()
            .find(|own_setting| own_setting.find_setting_name().as_bytes() == setting_name)
    }

    /// Its value when nothing sets it: PHP's on the command line.
    pub fn find_built_in_value(self) -> Option<&'static [u8]> {
        match self {
            OwnSetting::DisplayErrors => Some(b"1"),
            OwnSetting::ErrorReporting => None,
            OwnSetting::LogErrors => Some(b"0"),
            OwnSetting::MaxExecutionTime => Some(b"0"),
            OwnSetting::MemoryLimit => Some(b"128M"),
        }
    }
}

/// A setting of PHP's: who may change it, and its built-in value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhpSetting {
    pub access_bits: u8,
    pub built_in_value: Option<&'static [u8]>,
}

/// The setting of PHP's of this name, if PHP has one.
pub fn find_php_setting(setting_name: &[u8]) -> Option<PhpSetting> {
    if setting_name.is_empty() {
        return None;
    }
    let setting_line = find_setting_line(setting_name)?;
    let mut line_parts = setting_line.splitn(3, |&text_byte| text_byte == b'\t');
    line_parts.next();
    let access_bits = line_parts
        .next()
        .and_then(|access_text| access_text.first())
        .map_or(0, |access_digit| access_digit.wrapping_sub(b'0'));
    Some(PhpSetting {
        access_bits,
        built_in_value: line_parts.next(),
    })
}

/// How many settings [`PHP_SETTING_ITEMS`] has: one a line, each ended
/// by a newline.
const SETTING_COUNT: usize = count_setting_lines(PHP_SETTING_ITEMS.as_bytes());

/// Where each line of [`PHP_SETTING_ITEMS`] starts, found when nphp is
/// built: the search goes straight to a line, with no bytes read to find
/// its edges.
static SETTING_STARTS: [u16; SETTING_COUNT] = find_setting_starts(PHP_SETTING_ITEMS.as_bytes());

/// For each first byte, the first line whose name starts with that byte
/// or a later one (the last entry is [`SETTING_COUNT`]): the search
/// looks only at the lines of the name's first byte.
static FIRST_BYTE_LINES: [u8; 257] = find_first_byte_lines(PHP_SETTING_ITEMS.as_bytes());

// A line's number fits in a byte.
const _: () = assert!(SETTING_COUNT < 256);

const fn find_first_byte_lines(item_bytes: &[u8]) -> [u8; 257] {
    let start_items = find_setting_starts(item_bytes);
    let mut line_items = [0u8; 257];
    let mut first_byte = 0;
    let mut line_index = 0;
    while first_byte < 257 {
        while line_index < SETTING_COUNT
            && (item_bytes[start_items[line_index] as usize] as usize) < first_byte
        {
            line_index += 1;
        }
        line_items[first_byte] = line_index as u8;
        first_byte += 1;
    }
    line_items
}

const fn count_setting_lines(item_bytes: &[u8]) -> usize {
    assert!(
        item_bytes.len() < u16::MAX as usize,
        "the starts fit in 16 bits"
    );
    let mut byte_index = 0;
    let mut line_count = 0;
    while byte_index < item_bytes.len() {
        if item_bytes[byte_index] == b'\n' {
            line_count += 1;
        }
        byte_index += 1;
    }
    line_count
}

const fn find_setting_starts(item_bytes: &[u8]) -> [u16; SETTING_COUNT] {
    let mut start_items = [0u16; SETTING_COUNT];
    let mut byte_index = 0;
    let mut line_index = 1;
    while byte_index < item_bytes.len() {
        if item_bytes[byte_index] == b'\n' && line_index < SETTING_COUNT {
            start_items[line_index] = (byte_index + 1) as u16;
            line_index += 1;
        }
        byte_index += 1;
    }
    start_items
}

/// How the name a line of [`PHP_SETTING_ITEMS`] starts with (up to its
/// tab or newline) compares with `setting_name`, byte by byte, in one
/// pass.
fn compare_line_name(line_bytes: &[u8], setting_name: &[u8]) -> core::cmp::Ordering {
    let is_name_end = |byte_index: usize| {
        line_bytes
            .get(byte_index)
            .is_none_or(|&line_byte| line_byte == b'\t' || line_byte == b'\n')
    };
    for (byte_index, &name_byte) in setting_name.iter().enumerate() {
        if is_name_end(byte_index) {
            return core::cmp::Ordering::Less;
        }
        let line_byte = line_bytes[byte_index];
        if line_byte != name_byte {
            return line_byte.cmp(&name_byte);
        }
    }
    if is_name_end(setting_name.len()) {
        core::cmp::Ordering::Equal
    } else {
        core::cmp::Ordering::Greater
    }
}

/// The line of [`PHP_SETTING_ITEMS`] for this name, without its newline:
/// the lines are sorted by name, byte by byte (a test below checks it),
/// so the search halves the lines left at each look.
fn find_setting_line(setting_name: &[u8]) -> Option<&'static [u8]> {
    let item_bytes = PHP_SETTING_ITEMS.as_bytes();
    let first_byte = *setting_name.first()? as usize;
    let first_line = FIRST_BYTE_LINES[first_byte] as usize;
    let end_line = FIRST_BYTE_LINES[first_byte + 1] as usize;
    let line_index = first_line
        + SETTING_STARTS[first_line..end_line]
            .binary_search_by(|&line_start| {
                compare_line_name(&item_bytes[line_start as usize..], setting_name)
            })
            .ok()?;
    let line_start = SETTING_STARTS[line_index] as usize;
    let line_end = SETTING_STARTS
        .get(line_index + 1)
        .map_or(item_bytes.len(), |&next_start| next_start as usize)
        - 1;
    Some(&item_bytes[line_start..line_end])
}

/// Where a mode keeps the values of nphp's own settings: interpreter
/// mode in its world, a compiled program in its memory.
pub trait SettingPlace {
    /// The value now (`None`: `null`).
    fn read_own_value(&self, own_setting: OwnSetting) -> Option<&[u8]>;
    /// Gives it a new value and does what that changes; false when there
    /// is no memory for it.
    fn write_own_value(&mut self, own_setting: OwnSetting, value_bytes: &[u8]) -> bool;
    /// Gives it back the value it started with.
    fn restore_own_value(&mut self, own_setting: OwnSetting);
    /// The value of a setting of an extension now; `None` when none has
    /// this name.
    fn read_extension_value(&self, setting_name: &[u8]) -> Option<Option<&[u8]>>;
    /// Gives a setting of an extension a new value; `None` when none has
    /// this name.
    fn write_extension_value(
        &mut self,
        setting_name: &[u8],
        value_bytes: &[u8],
    ) -> Option<SettingChange<'static>>;
    /// Gives it back the value it started with.
    fn restore_extension_value(&mut self, setting_name: &[u8]);
}

/// The value of the setting `setting_name` (`ini_get`): `None` for no
/// such setting, `Some(None)` for `null` (which `ini_get` gives as
/// `""`).
pub fn find_setting_value<'place>(
    setting_place: &'place impl SettingPlace,
    setting_name: &[u8],
) -> Option<Option<&'place [u8]>> {
    if let Some(own_setting) = OwnSetting::find_own_setting(setting_name) {
        return Some(setting_place.read_own_value(own_setting));
    }
    if let Some(extension_value) = setting_place.read_extension_value(setting_name) {
        return Some(extension_value);
    }
    find_php_setting(setting_name).map(|php_setting| php_setting.built_in_value)
}

/// What `ini_set` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingChange<'value> {
    /// No such setting, or one a script can't change: `false`.
    Refused,
    /// Changed (or given the value it has), with PHP's warning about
    /// the value, if any.
    Changed(Option<QuantityWarning<'value>>),
    /// No memory for the value.
    NoMemory,
    /// A setting nphp doesn't have yet, given another value than PHP's
    /// built-in one: nphp stops.
    FixedSetting,
    /// A memory limit below the memory the script holds: `false`, with
    /// PHP's warnings (about the value, if any, then
    /// [`write_failed_limit`]): the limit, and the memory held.
    LimitRefused(Option<QuantityWarning<'value>>, u64, u64),
}

/// `ini_set(name, value)`, once the caller has kept the old value.
pub fn change_setting<'value>(
    setting_place: &mut impl SettingPlace,
    setting_name: &[u8],
    value_bytes: &'value [u8],
) -> SettingChange<'value> {
    if let Some(own_setting) = OwnSetting::find_own_setting(setting_name) {
        let quantity_warning = match own_setting {
            OwnSetting::MemoryLimit => {
                let (limit_bytes, quantity_warning) = read_quantity(value_bytes, false);
                let usage_bytes = find_real_size(find_memory_usage().0);
                if limit_bytes != u64::MAX && limit_bytes < usage_bytes {
                    return SettingChange::LimitRefused(quantity_warning, limit_bytes, usage_bytes);
                }
                quantity_warning
            }
            _ => None,
        };
        if !setting_place.write_own_value(own_setting, value_bytes) {
            return SettingChange::NoMemory;
        }
        return SettingChange::Changed(quantity_warning);
    }
    if let Some(setting_change) = setting_place.write_extension_value(setting_name, value_bytes) {
        return setting_change;
    }
    match find_php_setting(setting_name) {
        Some(php_setting) if php_setting.access_bits & USER_ACCESS != 0 => {
            if check_same_value(php_setting.built_in_value, value_bytes) {
                SettingChange::Changed(None)
            } else {
                SettingChange::FixedSetting
            }
        }
        _ => SettingChange::Refused,
    }
}

/// `ini_restore(name)`.
pub fn restore_setting(setting_place: &mut impl SettingPlace, setting_name: &[u8]) {
    if let Some(own_setting) = OwnSetting::find_own_setting(setting_name) {
        setting_place.restore_own_value(own_setting);
        return;
    }
    setting_place.restore_extension_value(setting_name);
}

/// Whether a value given to a setting nphp doesn't have is PHP's
/// built-in one: the same bytes, or both off (`""` and `"0"`).
pub fn check_same_value(built_in_value: Option<&[u8]>, given_value: &[u8]) -> bool {
    let built_in_value = built_in_value.unwrap_or_default();
    built_in_value == given_value
        || (matches!(built_in_value, b"" | b"0") && matches!(given_value, b"" | b"0"))
}

/// The memory limit a value of `memory_limit` gives (`None`: PHP's
/// built-in one), in bytes; `u64::MAX` (`-1`) for none.
pub fn find_limit_bytes(value_bytes: Option<&[u8]>) -> u64 {
    match value_bytes {
        Some(value_bytes) => read_quantity(value_bytes, false).0,
        None => BUILT_IN_MEMORY_LIMIT,
    }
}

/// PHP's warning when a memory limit is below the memory the script
/// holds.
pub fn write_failed_limit(
    limit_bytes: u64,
    usage_bytes: u64,
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    write!(
        message_writer,
        "Failed to set memory limit to {limit_bytes} bytes (Current memory usage is {usage_bytes} bytes)"
    )
}

/// PHP's warning for a value of `memory_limit` that is not well written.
pub fn write_limit_warning(
    quantity_warning: QuantityWarning<'_>,
    value_bytes: &[u8],
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    message_writer.write_str("Invalid \"memory_limit\" setting. ")?;
    quantity_warning.write_message(value_bytes, message_writer)
}

/// The number at the start of a value, as C's `strtol` reads it in base
/// 10 (PHP's `ZEND_STRTOL`): spaces, a sign, digits; 0 for none, and
/// the largest or smallest number past them.
pub fn read_leading_number(value_bytes: &[u8]) -> i64 {
    let mut byte_offset = 0;
    while value_bytes
        .get(byte_offset)
        .is_some_and(|&value_byte| matches!(value_byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r'))
    {
        byte_offset += 1;
    }
    let is_negative = match value_bytes.get(byte_offset) {
        Some(b'-') => {
            byte_offset += 1;
            true
        }
        Some(b'+') => {
            byte_offset += 1;
            false
        }
        _ => false,
    };
    let mut read_number: i64 = 0;
    while let Some(&digit_byte) = value_bytes.get(byte_offset)
        && digit_byte.is_ascii_digit()
    {
        let digit_value = i64::from(digit_byte - b'0');
        read_number = match read_number.checked_mul(10).and_then(|tens_number| {
            if is_negative {
                tens_number.checked_sub(digit_value)
            } else {
                tens_number.checked_add(digit_value)
            }
        }) {
            Some(read_number) => read_number,
            None => return if is_negative { i64::MIN } else { i64::MAX },
        };
        byte_offset += 1;
    }
    read_number
}

/// C's `atoi`, which PHP uses for some settings: [`read_leading_number`]
/// kept in a C `int`.
pub fn read_int_number(value_bytes: &[u8]) -> i64 {
    i64::from(read_leading_number(value_bytes) as i32)
}

/// A value of `log_errors` and the other settings that are on or off:
/// on for `true`, `yes` and `on` (any case), or a number not 0.
pub fn check_setting_on(value_bytes: &[u8]) -> bool {
    [&b"true"[..], b"yes", b"on"]
        .iter()
        .any(|on_word| value_bytes.eq_ignore_ascii_case(on_word))
        || read_int_number(value_bytes) != 0
}

/// Where a value of `display_errors` sends the messages
/// ([`DISPLAY_OUTPUT`] ...).
pub fn find_display_mode(value_bytes: Option<&[u8]>) -> u8 {
    let Some(value_bytes) = value_bytes else {
        return DISPLAY_OUTPUT;
    };
    if [&b"on"[..], b"yes", b"true", b"stdout"]
        .iter()
        .any(|output_word| value_bytes.eq_ignore_ascii_case(output_word))
    {
        return DISPLAY_OUTPUT;
    }
    if value_bytes.eq_ignore_ascii_case(b"stderr") {
        return DISPLAY_ERRORS;
    }
    match read_leading_number(value_bytes) {
        0 => DISPLAY_OFF,
        2 => DISPLAY_ERRORS,
        _ => DISPLAY_OUTPUT,
    }
}

/// The level of errors a value of `error_reporting` gives: `E_ALL` for
/// none, else the number it starts with, in a C `int` (`E_ALL` written
/// is 0: only an ini file works out constants).
pub fn find_error_level(value_bytes: Option<&[u8]>) -> i64 {
    match value_bytes {
        Some(value_bytes) => read_int_number(value_bytes),
        None => crate::php_messages::E_ALL,
    }
}

/// Why a quantity (`128M`) is read with a warning, and what it was read
/// as: PHP's `zend_ini_parse_quantity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantityWarning<'value> {
    /// No digit where one is needed: read as 0.
    NoDigits,
    /// `0x`, `0o` or `0b` with no digit after it: read as 0.
    NoDigitsAfterPrefix,
    /// `0` and a letter that is no base: read as 0.
    UnknownPrefix(u8),
    /// The last byte is no multiplier: read as the number before it.
    UnknownMultiplier(u8, &'value [u8]),
    /// More than one byte after the number: read with the last one.
    LongMultiplier(&'value [u8], u8),
    /// Too large: what the arithmetic of 64 bits gave.
    OutOfRange,
}

impl QuantityWarning<'_> {
    /// PHP's message, for the value `value_bytes` it was read from.
    pub fn write_message(
        self,
        value_bytes: &[u8],
        message_writer: &mut impl Write,
    ) -> core::fmt::Result {
        if let QuantityWarning::UnknownPrefix(prefix_byte) = self {
            message_writer.write_str("Invalid prefix \"0")?;
            crate::php_messages::write_lossy_path(&[prefix_byte], message_writer)?;
            return message_writer
                .write_str("\", interpreting as \"0\" for backwards compatibility");
        }
        message_writer.write_str("Invalid quantity \"")?;
        write_escaped_bytes(value_bytes, message_writer)?;
        match self {
            QuantityWarning::NoDigits => message_writer.write_str(
                "\": no valid leading digits, interpreting as \"0\" for backwards compatibility",
            ),
            QuantityWarning::NoDigitsAfterPrefix => message_writer.write_str(
                "\": no digits after base prefix, interpreting as \"0\" for backwards compatibility",
            ),
            QuantityWarning::UnknownMultiplier(multiplier_byte, number_bytes) => {
                message_writer.write_str("\": unknown multiplier \"")?;
                write_escaped_bytes(&[multiplier_byte], message_writer)?;
                message_writer.write_str("\", interpreting as \"")?;
                write_escaped_bytes(number_bytes, message_writer)?;
                message_writer.write_str("\" for backwards compatibility")
            }
            QuantityWarning::LongMultiplier(number_bytes, multiplier_byte) => {
                message_writer.write_str("\", interpreting as \"")?;
                write_escaped_bytes(number_bytes, message_writer)?;
                write_escaped_bytes(&[multiplier_byte], message_writer)?;
                message_writer.write_str("\" for backwards compatibility")
            }
            QuantityWarning::OutOfRange => message_writer.write_str(
                "\": value is out of range, using overflow result for backwards compatibility",
            ),
            QuantityWarning::UnknownPrefix(_) => Ok(()),
        }
    }
}

/// Writes bytes as PHP's `smart_str_append_escaped` does: `\n`, `\r`,
/// `\t`, `\f`, `\v`, `\\`, `\e`, and `\xHH` for the other bytes that are
/// not printable ASCII.
pub fn write_escaped_bytes(
    value_bytes: &[u8],
    message_writer: &mut impl Write,
) -> core::fmt::Result {
    for &value_byte in value_bytes {
        match value_byte {
            b'\n' => message_writer.write_str("\\n")?,
            b'\r' => message_writer.write_str("\\r")?,
            b'\t' => message_writer.write_str("\\t")?,
            0x0C => message_writer.write_str("\\f")?,
            0x0B => message_writer.write_str("\\v")?,
            b'\\' => message_writer.write_str("\\\\")?,
            0x1B => message_writer.write_str("\\e")?,
            0x20..=0x7E => message_writer.write_char(char::from(value_byte))?,
            _ => write!(message_writer, "\\x{value_byte:02X}")?,
        }
    }
    Ok(())
}

/// Whether a byte is a space for [`read_quantity`]: PHP's
/// `zend_is_whitespace_char`.
fn check_quantity_space(value_byte: u8) -> bool {
    matches!(value_byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// Reads a quantity (`128M`, `1G`, `-1`, `0x10k`) as PHP's
/// `zend_ini_parse_quantity` does: its number as 64 bits (signed when
/// `is_signed`; else `-1` alone is the largest number), and a warning
/// when it is not well written.
pub fn read_quantity(value_bytes: &[u8], is_signed: bool) -> (u64, Option<QuantityWarning<'_>>) {
    match read_plain_quantity(value_bytes, is_signed) {
        Some(plain_number) => (plain_number, None),
        None => read_long_quantity(value_bytes, is_signed),
    }
}

/// [`read_quantity`] for any quantity, byte by byte, as PHP reads it.
fn read_long_quantity(value_bytes: &[u8], is_signed: bool) -> (u64, Option<QuantityWarning<'_>>) {
    let mut start_offset = 0;
    let mut end_offset = value_bytes.len();
    while start_offset < end_offset && check_quantity_space(value_bytes[start_offset]) {
        start_offset += 1;
    }
    while start_offset < end_offset && check_quantity_space(value_bytes[end_offset - 1]) {
        end_offset -= 1;
    }
    if start_offset == end_offset {
        return (0, None);
    }
    let mut digit_offset = start_offset;
    let mut is_negative = false;
    match value_bytes[digit_offset] {
        b'+' => digit_offset += 1,
        b'-' => {
            is_negative = true;
            digit_offset += 1;
        }
        _ => {}
    }
    let byte_at = |byte_offset: usize| -> u8 {
        if byte_offset < end_offset {
            value_bytes[byte_offset]
        } else {
            0
        }
    };
    if !byte_at(digit_offset).is_ascii_digit() {
        return (0, Some(QuantityWarning::NoDigits));
    }
    // C's automatic base: `0` starts an octal number.
    let mut number_base = 0;
    if byte_at(digit_offset) == b'0' && !byte_at(digit_offset + 1).is_ascii_digit() {
        if digit_offset + 1 == end_offset {
            return (0, None);
        }
        match byte_at(digit_offset + 1) {
            b'g' | b'G' | b'm' | b'M' | b'k' | b'K' => {}
            prefix_byte => {
                number_base = match prefix_byte {
                    b'x' | b'X' => 16,
                    b'o' | b'O' => 8,
                    b'b' | b'B' => 2,
                    _ => return (0, Some(QuantityWarning::UnknownPrefix(prefix_byte))),
                };
                digit_offset += 2;
                // What C's `strtoull` would take there.
                if digit_offset == end_offset
                    || check_quantity_space(byte_at(digit_offset))
                    || matches!(byte_at(digit_offset), b'+' | b'-')
                {
                    return (0, Some(QuantityWarning::NoDigitsAfterPrefix));
                }
            }
        }
    }
    // C's `strtoull` from there, which takes spaces and a sign too.
    let (mut read_number, digits_end, is_overflow) =
        read_unsigned_digits(value_bytes, digit_offset, end_offset, number_base);
    let mut is_overflow = is_overflow;
    if !is_overflow && is_signed {
        if is_negative && read_number == (i64::MAX as u64) + 1 {
            read_number = 0u64.wrapping_sub(read_number);
        } else if (read_number as i64) < 0 {
            is_overflow = true;
        } else if is_negative {
            read_number = 0u64.wrapping_sub(read_number);
        }
    } else if !is_overflow && is_negative {
        // `-1` alone means the largest, as `memory_limit=-1`.
        if read_number == 1 && digits_end == end_offset {
            read_number = u64::MAX;
        } else {
            is_overflow = true;
        }
    }
    if digits_end == digit_offset {
        return (0, Some(QuantityWarning::NoDigits));
    }
    let mut suffix_offset = digits_end;
    while suffix_offset < end_offset && check_quantity_space(value_bytes[suffix_offset]) {
        suffix_offset += 1;
    }
    if suffix_offset == end_offset {
        return if is_overflow {
            (read_number, Some(QuantityWarning::OutOfRange))
        } else {
            (read_number, None)
        };
    }
    let multiplier_byte = value_bytes[end_offset - 1];
    let number_bytes = &value_bytes[..suffix_offset];
    let multiplier_shift = match multiplier_byte {
        b'g' | b'G' => 30,
        b'm' | b'M' => 20,
        b'k' | b'K' => 10,
        _ => {
            return (
                read_number,
                Some(QuantityWarning::UnknownMultiplier(
                    multiplier_byte,
                    number_bytes,
                )),
            );
        }
    };
    let multiplier_factor: u64 = 1 << multiplier_shift;
    if !is_overflow {
        is_overflow = if is_signed {
            let signed_number = read_number as i64;
            if signed_number > 0 {
                signed_number > i64::MAX / multiplier_factor as i64
            } else {
                signed_number < i64::MIN / multiplier_factor as i64
            }
        } else {
            read_number > u64::MAX / multiplier_factor
        };
    }
    read_number = read_number.wrapping_mul(multiplier_factor);
    if suffix_offset != end_offset - 1 {
        return (
            read_number,
            Some(QuantityWarning::LongMultiplier(
                number_bytes,
                multiplier_byte,
            )),
        );
    }
    if is_overflow {
        return (read_number, Some(QuantityWarning::OutOfRange));
    }
    (read_number, None)
}

/// The usual quantity, read at once: up to 18 decimal digits, the first
/// not 0, and at most one multiplier (`k`, `m` or `g`, in either case)
/// after them, with a number that stays in range. `None` for any other
/// (spaces, a sign, a prefix, a warning): [`read_quantity`] reads it the
/// long way, which gives the same number for these.
fn read_plain_quantity(value_bytes: &[u8], is_signed: bool) -> Option<u64> {
    let (multiplier_shift, digit_bytes) = match value_bytes.split_last()? {
        (b'k' | b'K', digit_bytes) => (10, digit_bytes),
        (b'm' | b'M', digit_bytes) => (20, digit_bytes),
        (b'g' | b'G', digit_bytes) => (30, digit_bytes),
        _ => (0, value_bytes),
    };
    if !(1..=18).contains(&digit_bytes.len()) || digit_bytes[0] == b'0' {
        return None;
    }
    let mut read_number: u64 = 0;
    for &digit_byte in digit_bytes {
        if !digit_byte.is_ascii_digit() {
            return None;
        }
        // At most 18 digits: below 10^18, which can't overflow.
        read_number = read_number * 10 + u64::from(digit_byte - b'0');
    }
    let largest_number = if is_signed { i64::MAX as u64 } else { u64::MAX };
    (read_number <= largest_number >> multiplier_shift).then_some(read_number << multiplier_shift)
}

/// C's `strtoull(bytes, &end, base)` on `value_bytes[start..end]` (base
/// 0: `0x` starts a hexadecimal number, `0` an octal one): the number
/// (its negation for a `-`, as C gives it), where the digits end
/// (`start_offset` for none), and whether it was too large.
fn read_unsigned_digits(
    value_bytes: &[u8],
    start_offset: usize,
    end_offset: usize,
    number_base: u32,
) -> (u64, usize, bool) {
    let mut byte_offset = start_offset;
    while byte_offset < end_offset && check_quantity_space(value_bytes[byte_offset]) {
        byte_offset += 1;
    }
    let mut is_negative = false;
    if byte_offset < end_offset && matches!(value_bytes[byte_offset], b'+' | b'-') {
        is_negative = value_bytes[byte_offset] == b'-';
        byte_offset += 1;
    }
    let is_hex_start = byte_offset + 2 < end_offset
        && value_bytes[byte_offset] == b'0'
        && matches!(value_bytes[byte_offset + 1], b'x' | b'X')
        && char::from(value_bytes[byte_offset + 2]).is_ascii_hexdigit();
    let number_base = match number_base {
        0 if is_hex_start => 16,
        0 if value_bytes.get(byte_offset) == Some(&b'0') => 8,
        0 => 10,
        number_base => number_base,
    };
    if number_base == 16
        && byte_offset + 1 < end_offset
        && value_bytes[byte_offset] == b'0'
        && matches!(value_bytes[byte_offset + 1], b'x' | b'X')
        && byte_offset + 2 < end_offset
        && char::from(value_bytes[byte_offset + 2]).is_ascii_hexdigit()
    {
        byte_offset += 2;
    }
    let digits_start = byte_offset;
    let mut read_number: u64 = 0;
    let mut is_overflow = false;
    while byte_offset < end_offset
        && let Some(digit_value) = char::from(value_bytes[byte_offset]).to_digit(number_base)
    {
        match read_number
            .checked_mul(u64::from(number_base))
            .and_then(|shifted_number| shifted_number.checked_add(u64::from(digit_value)))
        {
            Some(next_number) => read_number = next_number,
            None => is_overflow = true,
        }
        byte_offset += 1;
    }
    if byte_offset == digits_start {
        return (0, start_offset, false);
    }
    if is_overflow {
        return (u64::MAX, byte_offset, true);
    }
    if is_negative {
        read_number = 0u64.wrapping_sub(read_number);
    }
    (read_number, byte_offset, false)
}

/// The values a compiled program was compiled with ([the module's
/// records](self)), which its runtime reads.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct SettingsBlock<'block> {
    block_bytes: &'block [u8],
}

#[allow(dead_code)]
impl<'block> SettingsBlock<'block> {
    /// The index of the record of the ini file read, then of the scanned
    /// files', then of the first entry's name.
    pub const LOADED_FILE_RECORD: usize = OWN_SETTING_COUNT;
    pub const SCANNED_FILES_RECORD: usize = OWN_SETTING_COUNT + 1;
    pub const FIRST_ENTRY_RECORD: usize = OWN_SETTING_COUNT + 2;

    pub fn create_block(block_bytes: &'block [u8]) -> SettingsBlock<'block> {
        SettingsBlock { block_bytes }
    }

    /// The records in order: `None` for one with no value.
    pub fn visit_records(self) -> impl Iterator<Item = Option<&'block [u8]>> {
        let mut block_rest = self.block_bytes;
        core::iter::from_fn(move || {
            let (length_bytes, record_rest) = block_rest.split_first_chunk::<4>()?;
            let record_length = u32::from_le_bytes(*length_bytes);
            if record_length == NULL_RECORD {
                block_rest = record_rest;
                return Some(None);
            }
            let (record_bytes, next_rest) = record_rest.split_at_checked(record_length as usize)?;
            block_rest = next_rest;
            Some(Some(record_bytes))
        })
    }

    /// The record at `record_index`: `None` for one with no value, or
    /// past the last.
    pub fn find_record(self, record_index: usize) -> Option<&'block [u8]> {
        self.visit_records().nth(record_index).flatten()
    }

    /// The value of the configuration's entry `entry_name`
    /// (`get_cfg_var`); the last one, when an entry is given twice.
    pub fn find_entry(self, entry_name: &[u8]) -> Option<&'block [u8]> {
        let mut entry_records = self.visit_records().skip(SettingsBlock::FIRST_ENTRY_RECORD);
        let mut found_value = None;
        while let (Some(name_record), Some(value_record)) =
            (entry_records.next(), entry_records.next())
        {
            if name_record == Some(entry_name) {
                found_value = value_record;
            }
        }
        found_value
    }
}

/// Writes a record of a [`SettingsBlock`].
pub fn write_settings_record(record_value: Option<&[u8]>, mut add_bytes: impl FnMut(&[u8])) {
    match record_value {
        Some(record_bytes) => {
            add_bytes(&(record_bytes.len() as u32).to_le_bytes());
            add_bytes(record_bytes);
        }
        None => add_bytes(&NULL_RECORD.to_le_bytes()),
    }
}

#[cfg(test)]
mod php_settings_tests {
    use super::{
        PHP_SETTING_ITEMS, find_php_setting, find_setting_line, read_long_quantity, read_quantity,
    };

    /// The search halves the list, so the list must be sorted by name,
    /// byte by byte, with one line for each name.
    #[test]
    fn keeps_settings_sorted() {
        let name_items: Vec<&str> = PHP_SETTING_ITEMS
            .lines()
            .map(|setting_line| setting_line.split('\t').next().unwrap_or_default())
            .collect();
        assert!(
            name_items
                .windows(2)
                .all(|name_pair| name_pair[0] < name_pair[1])
        );
    }

    /// Every setting is found by its name, and no other name is.
    #[test]
    fn finds_every_setting() {
        for setting_line in PHP_SETTING_ITEMS.lines() {
            let setting_name = setting_line.split('\t').next().unwrap_or_default();
            assert_eq!(
                find_setting_line(setting_name.as_bytes()),
                Some(setting_line.as_bytes()),
                "{setting_name}"
            );
            for other_name in [
                format!("{setting_name}_"),
                format!("{setting_name}\t"),
                setting_name[..setting_name.len() - 1].to_string(),
                setting_name.to_uppercase(),
            ] {
                if !PHP_SETTING_ITEMS
                    .lines()
                    .any(|other_line| other_line.split('\t').next() == Some(other_name.as_str()))
                {
                    assert_eq!(
                        find_setting_line(other_name.as_bytes()),
                        None,
                        "{other_name}"
                    );
                }
            }
        }
        for missing_name in ["", "\n", "0", "a", "zzz", "\u{ff}", "html_errors\nx"] {
            assert!(
                find_php_setting(missing_name.as_bytes()).is_none(),
                "{missing_name:?}"
            );
        }
        let html_setting = find_php_setting(b"html_errors").expect("html_errors");
        assert_eq!(html_setting.built_in_value, Some(&b"0"[..]));
    }

    /// The short way gives what the long way gives, for quantities of
    /// every shape around the ones it takes.
    #[test]
    fn reads_plain_quantities_as_long_way() {
        let mut quantity_items: Vec<String> = Vec::new();
        for number_text in [
            "1",
            "9",
            "10",
            "512",
            "1024",
            "0",
            "00",
            "01",
            "8589934591",
            "8589934592",
            "8796093022207",
            "8796093022208",
            "9007199254740991",
            "999999999999999999",
            "1000000000000000000",
            "9223372036854775807",
            "18446744073709551615",
            "18446744073709551616",
            "",
            "-1",
            "+1",
            " 1",
            "1 ",
            "0x10",
            "1.5",
            "12a",
        ] {
            for multiplier_text in ["", "k", "K", "m", "M", "g", "G", "kk", "b", " k"] {
                quantity_items.push(format!("{number_text}{multiplier_text}"));
            }
        }
        for quantity_text in &quantity_items {
            for is_signed in [true, false] {
                assert_eq!(
                    read_quantity(quantity_text.as_bytes(), is_signed),
                    read_long_quantity(quantity_text.as_bytes(), is_signed),
                    "{quantity_text:?}, signed {is_signed}"
                );
            }
        }
    }
}
