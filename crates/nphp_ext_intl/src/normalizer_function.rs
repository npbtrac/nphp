//! `Normalizer` and the `normalizer_*()` functions, ported from php-src's
//! `ext/intl/normalizer/normalizer_normalize.cpp`.

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue, make_string_value,
};
use nphp_icu_sys::{U_ZERO_ERROR, UErrorCode, UNormalizer2, is_icu_failure};

use crate::icu_text::{
    U_ILLEGAL_ARGUMENT_ERROR, convert_utf8_to_utf16, convert_utf16_to_utf8, fill_uchar_buffer,
    get_icu_length, read_utf8_next,
};
use crate::intl_error::{reset_global_error, set_global_custom_message, set_global_error};

const FORM_D: i64 = 4;
const FORM_KD: i64 = 8;
const FORM_C: i64 = 16;
const FORM_KC: i64 = 32;
const FORM_KC_CF: i64 = 48;

/// `Normalizer::normalize(string $string, int $form = Normalizer::FORM_C): string|false`
pub(crate) fn run_normalizer_normalize(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let input_text = native_context.read_string_argument(0);
    let normal_form = native_context.read_int_argument(1);
    check_normal_form(native_context, normal_form)?;
    let input_items = match convert_utf8_to_utf16(input_text.get_byte_slice()) {
        Ok(input_items) => input_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "Error converting input string to UTF-16",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let normalized_items = match normalize_text(normal_form, &input_items) {
        Ok(normalized_items) => normalized_items,
        Err(_) => {
            set_global_custom_message(native_context, "Error normalizing string");
            return Ok(PhpValue::Bool(false));
        }
    };
    match convert_utf16_to_utf8(&normalized_items) {
        Ok(normalized_bytes) => Ok(make_string_value(&normalized_bytes)),
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "error converting normalized text UTF-8",
            );
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `Normalizer::isNormalized(string $string, int $form = Normalizer::FORM_C): bool`
pub(crate) fn run_normalizer_is_normalized(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let input_text = native_context.read_string_argument(0);
    let normal_form = native_context.read_int_argument(1);
    check_normal_form(native_context, normal_form)?;
    let input_items = match convert_utf8_to_utf16(input_text.get_byte_slice()) {
        Ok(input_items) => input_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "Error converting string to UTF-16.",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let mut error_code = U_ZERO_ERROR;
    let normalizer_pointer = find_normalizer(normal_form, &mut error_code);
    let mut is_normalized = false;
    if !is_icu_failure(error_code) {
        // SAFETY: the normalizer is ICU's singleton; the text is valid.
        is_normalized = unsafe {
            nphp_icu_sys::unorm2_isNormalized(
                normalizer_pointer,
                input_items.as_ptr(),
                get_icu_length(&input_items),
                &mut error_code,
            )
        } != 0;
    }
    if is_icu_failure(error_code) {
        set_global_custom_message(
            native_context,
            "Error testing if string is the given normalization form.",
        );
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(is_normalized))
}

/// `Normalizer::getRawDecomposition(string $string, int $form = Normalizer::FORM_C): ?string`
pub(crate) fn run_normalizer_get_raw_decomposition(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let input_text = native_context.read_string_argument(0);
    let normal_form = native_context.read_int_argument(1);
    let mut error_code = U_ZERO_ERROR;
    let normalizer_pointer = find_normalizer(normal_form, &mut error_code);
    let input_bytes = input_text.get_byte_slice();
    let (code_point, next_offset) = read_utf8_next(input_bytes, 0);
    if next_offset != input_bytes.len() {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "Input string must be exactly one UTF-8 encoded code point long.",
        );
        return Ok(PhpValue::Null);
    }
    if !(0..=0x10FFFF).contains(&code_point) {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "Code point out of range",
        );
        return Ok(PhpValue::Null);
    }
    if is_icu_failure(error_code) {
        // ICU returns an empty decomposition for a failed status.
        return Ok(make_string_value(b""));
    }
    let mut decomposition_items = [0u16; 32];
    // SAFETY: the buffer holds 32 units.
    let decomposition_length = unsafe {
        nphp_icu_sys::unorm2_getRawDecomposition(
            normalizer_pointer,
            code_point,
            decomposition_items.as_mut_ptr(),
            32,
            &mut error_code,
        )
    };
    if decomposition_length == -1 {
        return Ok(PhpValue::Null);
    }
    let used_length = (decomposition_length.max(0) as usize).min(32);
    Ok(make_string_value(
        &convert_utf16_to_utf8(&decomposition_items[..used_length]).unwrap_or_default(),
    ))
}

fn check_normal_form(
    native_context: &mut dyn NativeContext,
    normal_form: i64,
) -> Result<(), NativeError> {
    if matches!(
        normal_form,
        FORM_D | FORM_KD | FORM_C | FORM_KC | FORM_KC_CF
    ) {
        return Ok(());
    }
    Err(native_context.create_argument_error(
        "ValueError",
        2,
        "form",
        "must be a a valid normalization form",
    ))
}

/// `intl_get_normalizer()`.
fn find_normalizer(normal_form: i64, error_code: &mut UErrorCode) -> *const UNormalizer2 {
    nphp_icu_sys::load_icu_data();
    // SAFETY: the getters return ICU's singletons.
    unsafe {
        match normal_form {
            FORM_C => nphp_icu_sys::unorm2_getNFCInstance(error_code),
            FORM_D => nphp_icu_sys::unorm2_getNFDInstance(error_code),
            FORM_KC => nphp_icu_sys::unorm2_getNFKCInstance(error_code),
            FORM_KD => nphp_icu_sys::unorm2_getNFKDInstance(error_code),
            FORM_KC_CF => nphp_icu_sys::unorm2_getNFKCCasefoldInstance(error_code),
            _ => {
                *error_code = U_ILLEGAL_ARGUMENT_ERROR;
                std::ptr::null()
            }
        }
    }
}

fn normalize_text(normal_form: i64, input_items: &[u16]) -> Result<Vec<u16>, UErrorCode> {
    let mut error_code = U_ZERO_ERROR;
    let normalizer_pointer = find_normalizer(normal_form, &mut error_code);
    if is_icu_failure(error_code) {
        return Err(error_code);
    }
    let expansion_factor = if matches!(normal_form, FORM_D | FORM_KD) {
        3
    } else {
        1
    };
    fill_uchar_buffer(
        input_items.len().saturating_mul(expansion_factor) + 1,
        |dest_buffer, dest_capacity, error_code| {
            // SAFETY: the buffer holds dest_capacity + 1 units.
            unsafe {
                nphp_icu_sys::unorm2_normalize(
                    normalizer_pointer,
                    input_items.as_ptr(),
                    get_icu_length(input_items),
                    dest_buffer,
                    dest_capacity,
                    error_code,
                )
            }
        },
    )
}
