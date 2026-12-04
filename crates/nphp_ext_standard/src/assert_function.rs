//! `assert()`, ported from php-src's `ext/standard/assert.c`. The compiler
//! skips a call when `zend.assertions` is off and adds the assertion's text
//! as its description; this is the function itself.

use nphp_ext_api::nphp_runtime::value_conversion::convert_to_bool;
use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue};

/// `assert(mixed $assertion, Throwable|string|null $description = null): bool`
pub fn run_assert(native_context: &mut dyn NativeContext) -> NativeResult {
    let read_flag = |native_context: &mut dyn NativeContext, setting_name: &str| {
        native_context
            .read_ini_value(setting_name)
            .is_some_and(|setting_text| parse_ini_bool(&setting_text.convert_to_lossy_text()))
    };
    let assertion_level = native_context
        .read_ini_value("zend.assertions")
        .map_or(1, |level_text| {
            parse_leading_int(&level_text.convert_to_lossy_text())
        });
    // Only a dynamic call gets here with assertions off.
    if !read_flag(native_context, "assert.active") || assertion_level <= 0 {
        return Ok(PhpValue::Bool(true));
    }
    let assertion_value = native_context.read_argument(0).resolve_reference();
    if convert_to_bool(&assertion_value, &mut Vec::new()) {
        return Ok(PhpValue::Bool(true));
    }
    let description_text = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Object(description_object) => {
            return Err(NativeError::ThrowObject(description_object));
        }
        PhpValue::String(description_text) => Some(description_text),
        _ => None,
    };
    if read_flag(native_context, "assert.exception") {
        // php-src throws it with the code `E_ERROR`.
        let error_object = native_context.create_object(
            "AssertionError",
            vec![
                PhpValue::String(description_text.unwrap_or_default()),
                PhpValue::Int(1),
            ],
        )?;
        return Err(NativeError::ThrowObject(error_object));
    }
    if read_flag(native_context, "assert.warning") {
        let description_text = description_text
            .map(|description_text| description_text.convert_to_lossy_text())
            .unwrap_or_else(|| "Assertion".to_string());
        native_context.report_warning(&format!("{description_text} failed"));
    }
    Ok(PhpValue::Bool(false))
}

/// php-src's `zend_ini_parse_bool()`: "true", "yes" and "on" (any case),
/// or a number that isn't 0.
fn parse_ini_bool(setting_text: &str) -> bool {
    let setting_text = setting_text.trim();
    ["true", "yes", "on"]
        .iter()
        .any(|true_word| setting_text.eq_ignore_ascii_case(true_word))
        || parse_leading_int(setting_text) != 0
}

/// The number at the start of the text, as C's `atoi()` reads it.
fn parse_leading_int(setting_text: &str) -> i64 {
    let setting_text = setting_text.trim_start();
    let digit_end = setting_text
        .char_indices()
        .find(|(char_index, digit_char)| {
            !(digit_char.is_ascii_digit() || (*char_index == 0 && matches!(digit_char, '-' | '+')))
        })
        .map_or(setting_text.len(), |(char_index, _)| char_index);
    setting_text[..digit_end].parse().unwrap_or(0)
}
