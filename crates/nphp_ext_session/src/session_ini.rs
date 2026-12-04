//! The `session.*` INI settings and their checks (php-src's
//! `PHP_INI_BEGIN()` in `session.c` and its `OnUpdate...` handlers).
//!
//! A session setting can't change while a session is active, nor once
//! the headers are sent: `ini_set()` warns and returns false. Some
//! settings are deprecated for some values (`session.sid_length` other
//! than 32): the check reports that through
//! [`nphp_ext_api::report_ini_diagnostic`]. The values themselves are
//! read from the settings when the session needs them, so nothing else
//! is stored here.

use nphp_ext_api::ini_syntax::parse_quantity_with_error;
use nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string;
use nphp_ext_api::{
    DiagnosticLevel, IniCheckDiagnostic, IniEntry, IniValueChecker, NativeContext, PhpString,
    is_ini_startup_stage, read_ini_output_start, report_ini_diagnostic,
};

use crate::session_serializer::SerializerKind;
use crate::session_state::{
    SaveModule, describe_already_started, describe_headers_sent, is_session_active,
    read_session_global, update_session_global,
};

/// The session's settings, in php-src's order, with their defaults.
pub(crate) const SESSION_INI_ITEMS: &[IniEntry] = &[
    define_setting("session.save_path", "", Some(check_save_path)),
    define_setting("session.name", "PHPSESSID", Some(check_session_name)),
    define_setting("session.save_handler", "files", Some(check_save_handler)),
    define_setting("session.auto_start", "0", None),
    define_setting("session.gc_probability", "1", Some(check_gc_probability)),
    define_setting("session.gc_divisor", "100", Some(check_gc_divisor)),
    define_setting("session.gc_maxlifetime", "1440", Some(check_session_change)),
    define_setting(
        "session.serialize_handler",
        "php",
        Some(check_serialize_handler),
    ),
    define_setting("session.cookie_lifetime", "0", Some(check_cookie_lifetime)),
    define_setting("session.cookie_path", "/", Some(check_session_change)),
    define_setting("session.cookie_domain", "", Some(check_session_change)),
    define_setting("session.cookie_secure", "0", Some(check_session_change)),
    define_setting(
        "session.cookie_partitioned",
        "0",
        Some(check_session_change),
    ),
    define_setting("session.cookie_httponly", "0", Some(check_session_change)),
    define_setting("session.cookie_samesite", "", Some(check_session_change)),
    define_setting("session.use_cookies", "1", Some(check_session_change)),
    define_setting(
        "session.use_only_cookies",
        "1",
        Some(check_use_only_cookies),
    ),
    define_setting("session.use_strict_mode", "0", Some(check_session_change)),
    define_setting("session.referer_check", "", Some(check_referer_check)),
    define_setting(
        "session.cache_limiter",
        "nocache",
        Some(check_session_change),
    ),
    define_setting("session.cache_expire", "180", Some(check_session_change)),
    define_setting("session.use_trans_sid", "0", Some(check_use_trans_sid)),
    define_setting("session.sid_length", "32", Some(check_sid_length)),
    define_setting("session.sid_bits_per_character", "4", Some(check_sid_bits)),
    define_setting("session.lazy_write", "1", Some(check_session_change)),
    define_setting("session.upload_progress.enabled", "0", None),
    define_setting("session.upload_progress.cleanup", "1", None),
    define_setting("session.upload_progress.prefix", "upload_progress_", None),
    define_setting(
        "session.upload_progress.name",
        "PHP_SESSION_UPLOAD_PROGRESS",
        None,
    ),
    define_setting(
        "session.upload_progress.freq",
        "1%",
        Some(check_upload_frequency),
    ),
    define_setting("session.upload_progress.min_freq", "1", None),
];

/// The characters a session name may not contain
/// (`SESSION_FORBIDDEN_CHARS`).
pub(crate) const FORBIDDEN_NAME_BYTES: &[u8] = b"=,;.[ \t\r\n\x0b\x0c";

/// A setting's value as a string.
pub(crate) fn read_setting_text(
    native_context: &dyn NativeContext,
    setting_name: &str,
) -> PhpString {
    native_context
        .read_ini_value(setting_name)
        .unwrap_or_else(PhpString::create_empty)
}

/// A boolean setting (`zend_ini_parse_bool()`).
pub(crate) fn read_setting_flag(native_context: &dyn NativeContext, setting_name: &str) -> bool {
    parse_ini_bool(read_setting_text(native_context, setting_name).get_byte_slice())
}

/// An integer setting read as php-src's `OnUpdateLong` stores it
/// (`zend_ini_parse_quantity()`).
pub(crate) fn read_setting_quantity(native_context: &dyn NativeContext, setting_name: &str) -> i64 {
    parse_quantity_with_error(
        read_setting_text(native_context, setting_name).get_byte_slice(),
        false,
    )
    .0
}

/// `session.sid_length` or `session.sid_bits_per_character`, as their
/// checks accepted them (`strtol()`).
pub(crate) fn read_setting_long(native_context: &dyn NativeContext, setting_name: &str) -> i64 {
    parse_leading_long(read_setting_text(native_context, setting_name).get_byte_slice()).0
}

/// `zend_ini_parse_bool()`: "true", "yes" and "on" (any case), or a
/// number other than 0.
pub(crate) fn parse_ini_bool(value_bytes: &[u8]) -> bool {
    if value_bytes.eq_ignore_ascii_case(b"true")
        || value_bytes.eq_ignore_ascii_case(b"yes")
        || value_bytes.eq_ignore_ascii_case(b"on")
    {
        return true;
    }
    parse_leading_long(value_bytes).0 != 0
}

/// C's `strtol(value, &end, 10)`: the number, and whether it ran to the
/// end of the text (or to a NUL byte, where a C string ends).
pub(crate) fn parse_leading_long(value_bytes: &[u8]) -> (i64, bool) {
    let mut byte_index = 0;
    while value_bytes.get(byte_index).is_some_and(|value_byte| {
        matches!(value_byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
    }) {
        byte_index += 1;
    }
    let is_negative = value_bytes.get(byte_index) == Some(&b'-');
    if matches!(value_bytes.get(byte_index), Some(b'-' | b'+')) {
        byte_index += 1;
    }
    let digit_start = byte_index;
    let mut long_value: i64 = 0;
    let mut is_overflowed = false;
    while let Some(digit_byte) = value_bytes
        .get(byte_index)
        .filter(|digit_byte| digit_byte.is_ascii_digit())
    {
        let digit_value = i64::from(digit_byte - b'0');
        match long_value.checked_mul(10).and_then(|scaled_value| {
            if is_negative {
                scaled_value.checked_sub(digit_value)
            } else {
                scaled_value.checked_add(digit_value)
            }
        }) {
            Some(next_value) if !is_overflowed => long_value = next_value,
            _ => {
                is_overflowed = true;
                long_value = if is_negative { i64::MIN } else { i64::MAX };
            }
        }
        byte_index += 1;
    }
    if byte_index == digit_start {
        // No digits: `end` is the start of the text.
        return (
            0,
            value_bytes
                .first()
                .is_none_or(|first_byte| *first_byte == 0),
        );
    }
    let is_complete = value_bytes
        .get(byte_index)
        .is_none_or(|end_byte| *end_byte == 0);
    (long_value, is_complete)
}

const fn define_setting(
    setting_name: &'static str,
    default_value: &'static str,
    check_value: Option<IniValueChecker>,
) -> IniEntry {
    IniEntry {
        setting_name,
        default_value,
        check_value,
        setting_deprecation: None,
    }
}

/// A deprecation the check reports with the function's name ("ini_set():
/// ...", "PHP Startup: ...").
fn report_check_deprecation(message_text: &str) {
    report_ini_diagnostic(IniCheckDiagnostic {
        diagnostic_level: DiagnosticLevel::Deprecated,
        diagnostic_message: message_text.to_string(),
        has_function_prefix: true,
    });
}

/// `SESSION_CHECK_ACTIVE_STATE` and `SESSION_CHECK_OUTPUT_STATE`: no
/// change while a session is active or once the headers are sent.
fn check_session_change(_new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    if is_session_active() {
        return Err(describe_already_started(
            "Session ini settings cannot be changed when a session is active",
        ));
    }
    if let Some(output_start) = read_ini_output_start() {
        return Err(describe_headers_sent(
            "Session ini settings cannot be changed after headers have already been sent",
            Some(output_start),
        ));
    }
    Ok(())
}

/// `OnUpdateSaveDir`: no NUL byte at run time.
fn check_save_path(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if !is_ini_startup_stage() && new_value.get_byte_slice().contains(&0) {
        return Err(String::new());
    }
    Ok(())
}

/// `OnUpdateName`: not empty, not numeric, no NUL byte and none of
/// [`FORBIDDEN_NAME_BYTES`].
fn check_session_name(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    let name_bytes = new_value.get_byte_slice();
    if name_bytes.is_empty()
        || name_bytes.contains(&0)
        || parse_numeric_string(name_bytes, false).is_some()
        || name_bytes
            .iter()
            .any(|name_byte| FORBIDDEN_NAME_BYTES.contains(name_byte))
    {
        let shown_bytes = &name_bytes[..name_bytes
            .iter()
            .position(|name_byte| *name_byte == 0)
            .unwrap_or(name_bytes.len())];
        return Err(format!(
            "session.name \"{}\" must not be numeric, empty, contain null bytes or any of the following characters \"=,;.[ \\t\\r\\n\\013\\014\"",
            String::from_utf8_lossy(shown_bytes)
        ));
    }
    Ok(())
}

/// `OnUpdateSaveHandler`: a known module; `user` only from
/// `session_set_save_handler()`. The module before the change becomes
/// the one `SessionHandler` wraps.
fn check_save_handler(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    let found_module = SaveModule::find_save_module(new_value.get_byte_slice());
    let Some(found_module) = found_module else {
        if is_ini_startup_stage() {
            // php-src checks this once the modules are active; the session
            // is then disabled.
            return Ok(());
        }
        return Err(format!(
            "Session save handler \"{}\" cannot be found",
            new_value.convert_to_lossy_text()
        ));
    };
    if found_module == SaveModule::UserModule && !read_session_global().is_handler_setting {
        return Err("Session save handler \"user\" cannot be set by ini_set()".to_string());
    }
    if !is_ini_startup_stage() {
        let previous_module = SaveModule::find_save_module(current_value.get_byte_slice());
        update_session_global(|session_global| session_global.default_module = previous_module);
    }
    Ok(())
}

/// `OnUpdateSerializer`: a known serializer.
fn check_serialize_handler(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if SerializerKind::find_serializer(new_value.get_byte_slice()).is_none()
        && !is_ini_startup_stage()
    {
        return Err(format!(
            "Serialization handler \"{}\" cannot be found",
            new_value.convert_to_lossy_text()
        ));
    }
    Ok(())
}

/// `OnUpdateCookieLifetime`: not negative.
fn check_cookie_lifetime(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if parse_leading_long(new_value.get_byte_slice()).0 < 0 {
        return Err("CookieLifetime cannot be negative".to_string());
    }
    Ok(())
}

/// Reads a quantity as `zend_ini_parse_quantity_warn()` does, reporting
/// a malformed one.
fn parse_checked_quantity(new_value: &PhpString, setting_name: &str) -> i64 {
    let (quantity_value, error_text) = parse_quantity_with_error(new_value.get_byte_slice(), false);
    if let Some(error_text) = error_text {
        report_ini_diagnostic(IniCheckDiagnostic {
            diagnostic_level: DiagnosticLevel::Warning,
            diagnostic_message: format!("Invalid \"{setting_name}\" setting. {error_text}"),
            has_function_prefix: false,
        });
    }
    quantity_value
}

/// `OnUpdateSessionGcProbability`: not negative.
fn check_gc_probability(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if parse_checked_quantity(new_value, "session.gc_probability") < 0 {
        return Err("session.gc_probability must be greater than or equal to 0".to_string());
    }
    Ok(())
}

/// `OnUpdateSessionDivisor`: above 0.
fn check_gc_divisor(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if parse_checked_quantity(new_value, "session.gc_divisor") <= 0 {
        return Err("session.gc_divisor must be greater than 0".to_string());
    }
    Ok(())
}

/// `OnUpdateUseOnlyCookies`: turning it off is deprecated.
fn check_use_only_cookies(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if !parse_ini_bool(new_value.get_byte_slice()) {
        report_check_deprecation("Disabling session.use_only_cookies INI setting is deprecated");
    }
    Ok(())
}

/// `OnUpdateUseTransSid`: turning it on is deprecated.
fn check_use_trans_sid(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if parse_ini_bool(new_value.get_byte_slice()) {
        report_check_deprecation("Enabling session.use_trans_sid INI setting is deprecated");
    }
    Ok(())
}

/// `OnUpdateRefererCheck`: any value is deprecated.
fn check_referer_check(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    if !new_value.is_empty() {
        report_check_deprecation("Usage of session.referer_check INI setting is deprecated");
    }
    Ok(())
}

/// `OnUpdateSidLength`: 22 to 256; any value but 32 is deprecated.
fn check_sid_length(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    let (length_value, is_complete) = parse_leading_long(new_value.get_byte_slice());
    if length_value != 32 {
        report_check_deprecation("session.sid_length INI setting is deprecated");
    }
    if is_complete && (22..=256).contains(&length_value) {
        return Ok(());
    }
    Err("session.configuration \"session.sid_length\" must be between 22 and 256".to_string())
}

/// `OnUpdateSidBits`: 4 to 6; any value but 4 is deprecated.
fn check_sid_bits(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    check_session_change(new_value, current_value)?;
    let (bits_value, is_complete) = parse_leading_long(new_value.get_byte_slice());
    if bits_value != 4 {
        report_check_deprecation("session.sid_bits_per_character INI setting is deprecated");
    }
    if is_complete && (4..=6).contains(&bits_value) {
        return Ok(());
    }
    Err(
        "session.configuration \"session.sid_bits_per_character\" must be between 4 and 6"
            .to_string(),
    )
}

/// `OnUpdateRfc1867Freq`: bytes, or a percentage up to 100%.
fn check_upload_frequency(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    let value_bytes = new_value.get_byte_slice();
    let frequency_value = parse_leading_long(value_bytes).0 as i32;
    if frequency_value < 0 {
        return Err("session.upload_progress.freq must be greater than or equal to 0".to_string());
    }
    if value_bytes.last() == Some(&b'%') && frequency_value > 100 {
        return Err("session.upload_progress.freq must be less than or equal to 100%".to_string());
    }
    Ok(())
}
