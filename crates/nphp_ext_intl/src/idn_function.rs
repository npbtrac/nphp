//! `idn_to_ascii()` and `idn_to_utf8()`, ported from php-src's
//! `ext/intl/idn/idn.cpp` on ICU's UTS #46 `uidna` API.

use std::ffi::c_char;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpValue,
    make_string_value,
};
use nphp_icu_sys::{U_ZERO_ERROR, UErrorCode, UIDNAInfo, is_icu_failure};

use crate::intl_error::{reset_global_error, set_global_custom_message, set_global_error_code};

/// `INTL_IDNA_VARIANT_UTS46`.
const IDNA_VARIANT_UTS46: i64 = 1;
/// `UIDNA_DEFAULT` (nontransitional processing since ICU 76).
const IDNA_DEFAULT_OPTIONS: i64 = 48;

/// `idn_to_ascii(string $domain, int $flags = IDNA_DEFAULT, int $variant = INTL_IDNA_VARIANT_UTS46, &$idna_info = null): string|false`
pub(crate) fn run_idn_to_ascii(native_context: &mut dyn NativeContext) -> NativeResult {
    convert_domain_name(native_context, true)
}

/// `idn_to_utf8(string $domain, int $flags = IDNA_DEFAULT, int $variant = INTL_IDNA_VARIANT_UTS46, &$idna_info = null): string|false`
pub(crate) fn run_idn_to_utf8(native_context: &mut dyn NativeContext) -> NativeResult {
    convert_domain_name(native_context, false)
}

/// `php_intl_idn_check_status()`: true on failure.
fn check_idn_status(
    native_context: &mut dyn NativeContext,
    error_code: UErrorCode,
    error_text: &str,
) -> bool {
    set_global_error_code(native_context, error_code);
    if is_icu_failure(error_code) {
        set_global_custom_message(native_context, error_text);
        return true;
    }
    false
}

fn convert_domain_name(native_context: &mut dyn NativeContext, is_to_ascii: bool) -> NativeResult {
    reset_global_error(native_context);
    let domain_text = native_context.read_string_argument(0);
    let idna_options = if native_context.is_argument_passed(1) {
        native_context.read_int_argument(1)
    } else {
        IDNA_DEFAULT_OPTIONS
    };
    let idna_variant = if native_context.is_argument_passed(2) {
        native_context.read_int_argument(2)
    } else {
        IDNA_VARIANT_UTS46
    };
    let wants_info = native_context.is_argument_passed(3);
    let domain_bytes = domain_text.get_byte_slice();
    if domain_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "domain",
            "must not be empty",
        ));
    }
    if domain_bytes.len() > i32::MAX as usize - 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "domain",
            &format!("must be less than {} bytes", i32::MAX),
        ));
    }
    if idna_variant != IDNA_VARIANT_UTS46 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "flags",
            "must be INTL_IDNA_VARIANT_UTS46",
        ));
    }
    if wants_info {
        native_context.write_reference_argument(3, PhpValue::Array(PhpArray::create_empty()));
    }
    nphp_icu_sys::load_icu_data();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: returns an IDNA instance the caller closes.
    let idna_pointer =
        unsafe { nphp_icu_sys::uidna_openUTS46(idna_options as u32, &mut error_code) };
    if check_idn_status(native_context, error_code, "failed to open UIDNA instance") {
        if !idna_pointer.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::uidna_close(idna_pointer) };
        }
        return Ok(PhpValue::Bool(false));
    }
    let result_capacity: i32 = if is_to_ascii { 255 } else { 252 * 4 };
    let mut result_buffer = vec![0u8; result_capacity as usize];
    let mut idna_info = UIDNAInfo::default();
    // SAFETY: the instance is open; the buffer holds result_capacity
    // bytes and ICU writes no more.
    let result_length = unsafe {
        if is_to_ascii {
            nphp_icu_sys::uidna_nameToASCII_UTF8(
                idna_pointer,
                domain_bytes.as_ptr() as *const c_char,
                domain_bytes.len() as i32,
                result_buffer.as_mut_ptr() as *mut c_char,
                result_capacity,
                &mut idna_info,
                &mut error_code,
            )
        } else {
            nphp_icu_sys::uidna_nameToUnicodeUTF8(
                idna_pointer,
                domain_bytes.as_ptr() as *const c_char,
                domain_bytes.len() as i32,
                result_buffer.as_mut_ptr() as *mut c_char,
                result_capacity,
                &mut idna_info,
                &mut error_code,
            )
        }
    };
    // SAFETY: opened above, closed once.
    unsafe { nphp_icu_sys::uidna_close(idna_pointer) };
    if result_length >= result_capacity
        || check_idn_status(native_context, error_code, "failed to convert name")
    {
        return Ok(PhpValue::Bool(false));
    }
    result_buffer.truncate(result_length.max(0) as usize);
    if wants_info {
        let mut info_array = PhpArray::create_empty();
        info_array.set_value(ArrayKey::from("result"), make_string_value(&result_buffer));
        info_array.set_value(
            ArrayKey::from("isTransitionalDifferent"),
            PhpValue::Bool(idna_info.isTransitionalDifferent != 0),
        );
        info_array.set_value(
            ArrayKey::from("errors"),
            PhpValue::Int(i64::from(idna_info.errors)),
        );
        native_context.write_reference_argument(3, PhpValue::Array(info_array));
    }
    if idna_info.errors != 0 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_string_value(&result_buffer))
}
