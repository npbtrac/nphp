//! `Locale` (php-src's `ext/intl/locale`): the default locale, and the
//! locale helpers the other classes use.

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeResult, PhpString, PhpValue, make_string_value,
};

use crate::icu_text::{fill_char_buffer, make_c_text, read_c_text};

/// `INTL_MAX_LOCALE_LEN` (`ULOC_FULLNAME_CAPACITY - 1`).
pub(crate) const INTL_MAX_LOCALE_LEN: usize = 156;

/// `intl_locale_get_default()`: `intl.default_locale`, else ICU's default.
pub(crate) fn get_default_locale(native_context: &mut dyn NativeContext) -> Vec<u8> {
    if let Some(locale_text) = native_context.read_ini_value("intl.default_locale")
        && !locale_text.is_empty()
    {
        return locale_text.get_byte_slice().to_vec();
    }
    get_icu_default_locale()
}

/// `uloc_getDefault()`.
pub(crate) fn get_icu_default_locale() -> Vec<u8> {
    nphp_icu_sys::load_icu_data();
    // SAFETY: returns a static NUL-terminated string.
    read_c_text(unsafe { nphp_icu_sys::uloc_getDefault() })
}

/// The locale a constructor opens: the default for an empty one.
pub(crate) fn resolve_locale_argument(
    native_context: &mut dyn NativeContext,
    locale_bytes: &[u8],
) -> Vec<u8> {
    if locale_bytes.is_empty() {
        get_default_locale(native_context)
    } else {
        locale_bytes.to_vec()
    }
}

/// The "Locale string too long" error text.
pub(crate) fn describe_locale_too_long() -> String {
    format!("Locale string too long, should be no longer than {INTL_MAX_LOCALE_LEN} characters")
}

/// `uloc_canonicalize()`; `None` on failure.
pub(crate) fn canonicalize_locale(locale_bytes: &[u8]) -> Option<Vec<u8>> {
    nphp_icu_sys::load_icu_data();
    let locale_text = make_c_text(locale_bytes);
    let canonical_bytes = fill_char_buffer(157, |name_buffer, name_capacity, error_code| {
        // SAFETY: the buffer holds name_capacity + 1 bytes.
        unsafe {
            nphp_icu_sys::uloc_canonicalize(
                locale_text.as_ptr(),
                name_buffer,
                name_capacity,
                error_code,
            )
        }
    })
    .ok()?;
    if canonical_bytes.is_empty() {
        return None;
    }
    Some(canonical_bytes)
}

/// Whether ICU's C++ `Locale` would be bogus for this ID (php-src checks
/// `isBogus()`): its name can't be read, or its language field is
/// longer than `ULOC_LANG_CAPACITY` allows. ICU crashes on some of
/// those, so they never reach ICU's open functions.
pub(crate) fn is_bogus_locale(locale_bytes: &[u8]) -> bool {
    nphp_icu_sys::load_icu_data();
    let locale_text = make_c_text(locale_bytes);
    let Ok(full_name) = fill_char_buffer(157, |name_buffer, name_capacity, error_code| {
        // SAFETY: the buffer holds name_capacity + 1 bytes.
        unsafe {
            nphp_icu_sys::uloc_getName(locale_text.as_ptr(), name_buffer, name_capacity, error_code)
        }
    }) else {
        return true;
    };
    let language_length = full_name
        .iter()
        .position(|name_byte| matches!(name_byte, b'_' | b'@'))
        .unwrap_or(full_name.len());
    language_length >= 12
}

/// `Locale::getDefault(): string`
pub(crate) fn run_locale_get_default(native_context: &mut dyn NativeContext) -> NativeResult {
    let default_locale = get_default_locale(native_context);
    Ok(make_string_value(&default_locale))
}

/// `Locale::setDefault(string $locale): true`
pub(crate) fn run_locale_set_default(native_context: &mut dyn NativeContext) -> NativeResult {
    let locale_text = native_context.read_string_argument(0);
    if locale_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "locale",
            "must not contain any null bytes",
        ));
    }
    let new_locale = if locale_text.is_empty() {
        PhpString::from(get_icu_default_locale().as_slice())
    } else {
        locale_text
    };
    native_context.change_ini_value("intl.default_locale", &new_locale);
    Ok(PhpValue::Bool(true))
}

/// The `intl.default_locale` check (php-src's `OnUpdateStringUnempty`).
pub(crate) fn check_default_locale(
    new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    if new_value.is_empty() {
        return Err(String::new());
    }
    Ok(())
}

/// The `intl.error_level` check (php-src's `OnUpdateErrorLevel`).
pub(crate) fn check_error_level(
    new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    let (level_value, error_text) =
        nphp_ext_api::ini_syntax::parse_quantity_with_error(new_value.get_byte_slice(), false);
    if let Some(error_text) = error_text {
        nphp_ext_api::report_ini_diagnostic(nphp_ext_api::IniCheckDiagnostic {
            diagnostic_level: nphp_ext_api::DiagnosticLevel::Warning,
            diagnostic_message: format!("Invalid \"intl.error_level\" setting. {error_text}"),
            has_function_prefix: false,
        });
    }
    if level_value != 0 {
        nphp_ext_api::report_ini_diagnostic(nphp_ext_api::IniCheckDiagnostic {
            diagnostic_level: nphp_ext_api::DiagnosticLevel::Deprecated,
            diagnostic_message: "Using a value different than 0 for intl.error_level is deprecated, as the intl.error_level INI setting is deprecated. Instead the intl.use_exceptions INI setting should be enabled to throw exceptions on errors or intl_get_error_code()/intl_get_error_message() should be used to manually deal with errors".to_string(),
            has_function_prefix: true,
        });
    }
    Ok(())
}
