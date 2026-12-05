//! The intl error state, ported from php-src's `ext/intl/intl_error.c`:
//! the last error of the extension (what `intl_get_error_code()` and
//! `intl_get_error_message()` read) and the last error of each object,
//! with the warnings of `intl.error_level` and the `IntlException`s of
//! `intl.use_exceptions`.

use std::ffi::CStr;

use nphp_ext_api::{DiagnosticLevel, NativeContext, NativeError, NativeResult, PhpValue};
use nphp_icu_sys::{U_ZERO_ERROR, UErrorCode, is_icu_failure};

/// One error state (php-src's `intl_error`): an ICU error code and the
/// message that explains it, prefixed with the function's name.
#[derive(Debug, Clone, Default)]
pub(crate) struct IntlError {
    pub(crate) error_code: UErrorCode,
    pub(crate) custom_message: Option<String>,
}

impl IntlError {
    /// `intl_error_reset()`.
    pub(crate) fn reset_error(&mut self) {
        self.error_code = U_ZERO_ERROR;
        self.custom_message = None;
    }

    /// `intl_error_get_message()`: "<message>: <U_ERROR_NAME>".
    pub(crate) fn get_error_message(&self) -> String {
        let error_name = get_error_name(self.error_code);
        match &self.custom_message {
            Some(custom_message) => format!("{custom_message}: {error_name}"),
            None => error_name,
        }
    }

    pub(crate) fn is_failure(&self) -> bool {
        is_icu_failure(self.error_code)
    }
}

/// The extension's per-request state.
#[derive(Default)]
pub(crate) struct IntlGlobalState {
    pub(crate) global_error: IntlError,
    /// How many constructors run (php-src sets `use_exceptions` and
    /// clears `error_level` while one does).
    pub(crate) constructor_depth: usize,
}

pub(crate) fn read_global_state(native_context: &mut dyn NativeContext) -> &mut IntlGlobalState {
    native_context
        .get_extension_state()
        .get_state::<IntlGlobalState>()
}

/// `u_errorName()`.
pub(crate) fn get_error_name(error_code: UErrorCode) -> String {
    // SAFETY: u_errorName returns a static NUL-terminated string for any
    // code ("[BOGUS UErrorCode]" for an unknown one).
    let name_pointer = unsafe { nphp_icu_sys::u_errorName(error_code) };
    if name_pointer.is_null() {
        return String::new();
    }
    // SAFETY: see above.
    unsafe { CStr::from_ptr(name_pointer) }
        .to_string_lossy()
        .into_owned()
}

/// `intl_error_reset(NULL)`.
pub(crate) fn reset_global_error(native_context: &mut dyn NativeContext) {
    read_global_state(native_context).global_error.reset_error();
}

/// `intl_error_set_code(NULL, code)`.
pub(crate) fn set_global_error_code(
    native_context: &mut dyn NativeContext,
    error_code: UErrorCode,
) {
    read_global_state(native_context).global_error.error_code = error_code;
}

/// `intl_error_set_custom_msg(NULL, msg)`: reports the message as
/// `intl.error_level` and `intl.use_exceptions` say, and keeps it.
pub(crate) fn set_global_custom_message(native_context: &mut dyn NativeContext, error_text: &str) {
    let prefixed_message = make_prefixed_message(native_context, error_text);
    let (error_level, use_exceptions) = read_error_handling(native_context);
    if error_level != 0 {
        let diagnostic_level = match error_level {
            8 | 1024 => DiagnosticLevel::Notice,
            8192 => DiagnosticLevel::Deprecated,
            16384 => DiagnosticLevel::UserDeprecated,
            _ => DiagnosticLevel::Warning,
        };
        let function_name = native_context.get_function_name();
        native_context
            .report_diagnostic(diagnostic_level, format!("{function_name}(): {error_text}"));
    }
    if use_exceptions {
        native_context.keep_pending_error(NativeError::create_throw(
            "IntlException",
            prefixed_message.clone(),
        ));
    }
    read_global_state(native_context)
        .global_error
        .custom_message = Some(prefixed_message);
}

/// `intl_error_set(NULL, code, msg)`.
pub(crate) fn set_global_error(
    native_context: &mut dyn NativeContext,
    error_code: UErrorCode,
    error_text: &str,
) {
    set_global_error_code(native_context, error_code);
    set_global_custom_message(native_context, error_text);
}

/// `intl_error_set_custom_msg(err, msg)` for an object's error: kept
/// without any report.
pub(crate) fn set_object_custom_message(
    native_context: &mut dyn NativeContext,
    object_error: &mut IntlError,
    error_text: &str,
) {
    object_error.custom_message = Some(make_prefixed_message(native_context, error_text));
}

/// The message prefixed with "func(): " as php-src keeps it.
pub(crate) fn make_prefixed_message(
    native_context: &mut dyn NativeContext,
    error_text: &str,
) -> String {
    format!("{}(): {error_text}", native_context.get_function_name())
}

/// The effective `intl.error_level` and `intl.use_exceptions`.
pub(crate) fn read_error_handling(native_context: &mut dyn NativeContext) -> (i64, bool) {
    if read_global_state(native_context).constructor_depth > 0 {
        return (0, true);
    }
    let error_level = native_context
        .read_ini_value("intl.error_level")
        .map(|level_text| {
            nphp_ext_api::ini_syntax::parse_quantity_with_error(level_text.get_byte_slice(), false)
                .0
        })
        .unwrap_or(0);
    let use_exceptions = native_context
        .read_ini_value("intl.use_exceptions")
        .map(|flag_text| is_ini_true(flag_text.get_byte_slice()))
        .unwrap_or(false);
    (error_level, use_exceptions)
}

/// `zend_ini_parse_bool()`.
pub(crate) fn is_ini_true(flag_bytes: &[u8]) -> bool {
    let lower_text = String::from_utf8_lossy(flag_bytes).to_ascii_lowercase();
    match lower_text.as_str() {
        "true" | "yes" | "on" => true,
        _ => {
            let digit_end = lower_text
                .bytes()
                .position(|flag_byte| {
                    !flag_byte.is_ascii_digit() && flag_byte != b'-' && flag_byte != b'+'
                })
                .unwrap_or(lower_text.len());
            lower_text[..digit_end].parse::<i64>().unwrap_or(0) != 0
        }
    }
}

/// Runs a constructor with php-src's constructor error handling: errors
/// throw `IntlException`s and give no warnings.
pub(crate) fn run_in_constructor_mode(
    native_context: &mut dyn NativeContext,
    run_constructor: impl FnOnce(&mut dyn NativeContext) -> NativeResult,
) -> NativeResult {
    read_global_state(native_context).constructor_depth += 1;
    let constructor_result = run_constructor(native_context);
    let global_state = read_global_state(native_context);
    global_state.constructor_depth = global_state.constructor_depth.saturating_sub(1);
    constructor_result
}

/// `intl_get_error_code(): int`
pub(crate) fn run_intl_get_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(i64::from(
        read_global_state(native_context).global_error.error_code,
    )))
}

/// `intl_get_error_message(): string`
pub(crate) fn run_intl_get_error_message(native_context: &mut dyn NativeContext) -> NativeResult {
    let error_message = read_global_state(native_context)
        .global_error
        .get_error_message();
    Ok(nphp_ext_api::make_string_value(error_message.as_bytes()))
}

/// `intl_is_failure(int $errorCode): bool`
pub(crate) fn run_intl_is_failure(native_context: &mut dyn NativeContext) -> NativeResult {
    let error_code = native_context.read_argument(0);
    let PhpValue::Int(error_code) = error_code else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Bool(is_icu_failure(error_code as i32)))
}

/// `intl_error_name(int $errorCode): string`
pub(crate) fn run_intl_error_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Int(error_code) = native_context.read_argument(0) else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(nphp_ext_api::make_string_value(
        get_error_name(error_code as i32).as_bytes(),
    ))
}
