//! `Spoofchecker`, ported from php-src's `ext/intl/spoofchecker` on ICU's
//! `uspoof` API (UTS #39 security checks).

use std::ffi::c_int;

use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue};
use nphp_icu_sys::{
    U_BUFFER_OVERFLOW_ERROR, U_ZERO_ERROR, UErrorCode, USpoofCheckResult, USpoofChecker,
    is_icu_failure,
};

use crate::icu_text::{convert_utf8_to_utf16, get_icu_length, make_c_text};
use crate::intl_error::{IntlError, get_error_name};
use crate::intl_object::{
    IntlObjectState, IntlPayload, IntlTarget, fetch_constructed_target, read_target_object,
};

/// The data of a `Spoofchecker`.
pub(crate) struct SpoofcheckerState {
    spoof_pointer: *mut USpoofChecker,
    /// `uspoofres`: opened by the constructor, null in a clone (as in
    /// php-src, whose clone handler doesn't copy it).
    result_pointer: *mut USpoofCheckResult,
    object_error: IntlError,
}

impl Default for SpoofcheckerState {
    fn default() -> Self {
        SpoofcheckerState {
            spoof_pointer: std::ptr::null_mut(),
            result_pointer: std::ptr::null_mut(),
            object_error: IntlError::default(),
        }
    }
}

impl Drop for SpoofcheckerState {
    fn drop(&mut self) {
        if !self.spoof_pointer.is_null() {
            // SAFETY: opened by uspoof_open or uspoof_clone, closed once.
            unsafe { nphp_icu_sys::uspoof_close(self.spoof_pointer) };
        }
        if !self.result_pointer.is_null() {
            // SAFETY: opened by uspoof_openCheckResult, closed once.
            unsafe { nphp_icu_sys::uspoof_closeCheckResult(self.result_pointer) };
        }
    }
}

impl IntlObjectState for SpoofcheckerState {
    const UNCONSTRUCTED_TEXT: &'static str = "Found unconstructed Spoofchecker";

    fn is_constructed(&self) -> bool {
        !self.spoof_pointer.is_null()
    }

    fn get_object_error(&mut self) -> &mut IntlError {
        &mut self.object_error
    }

    fn clone_state(&self) -> Result<Self, String> {
        if self.spoof_pointer.is_null() {
            return Err("Cannot clone uninitialized SpoofChecker".to_string());
        }
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the checker is open.
        let cloned_pointer =
            unsafe { nphp_icu_sys::uspoof_clone(self.spoof_pointer, &mut error_code) };
        if is_icu_failure(error_code) || cloned_pointer.is_null() {
            if !cloned_pointer.is_null() {
                // SAFETY: just cloned.
                unsafe { nphp_icu_sys::uspoof_close(cloned_pointer) };
            }
            return Err("Failed to clone SpoofChecker".to_string());
        }
        Ok(SpoofcheckerState {
            spoof_pointer: cloned_pointer,
            result_pointer: std::ptr::null_mut(),
            object_error: IntlError::default(),
        })
    }
}

pub(crate) fn create_spoofchecker_payload() -> std::rc::Rc<dyn nphp_ext_api::ObjectPayload> {
    IntlPayload::<SpoofcheckerState>::create_payload()
}

type SpoofcheckerTarget = IntlTarget<SpoofcheckerState>;

/// `USPOOF_ASCII` ... `USPOOF_UNRESTRICTIVE`, the levels
/// `setRestrictionLevel()` takes.
const RESTRICTION_LEVEL_ITEMS: [i64; 6] = [
    0x1000_0000,
    0x2000_0000,
    0x3000_0000,
    0x4000_0000,
    0x5000_0000,
    0x6000_0000,
];
/// `USPOOF_HIGHLY_RESTRICTIVE`, the level the constructor sets.
const DEFAULT_RESTRICTION_LEVEL: c_int = 0x3000_0000;
/// `USET_IGNORE_SPACE`.
const USET_IGNORE_SPACE: i64 = 1;
/// The pattern options `setAllowedChars()` takes besides 0:
/// `USET_IGNORE_SPACE` alone or with one of `USET_CASE_INSENSITIVE`,
/// `USET_ADD_CASE_MAPPINGS` and `USET_SIMPLE_CASE_INSENSITIVE`.
const PATTERN_OPTION_ITEMS: [i64; 4] = [
    USET_IGNORE_SPACE,
    USET_IGNORE_SPACE | 6,
    USET_IGNORE_SPACE | 2,
    USET_IGNORE_SPACE | 4,
];

/// The checker of `$this`, after `SPOOFCHECKER_METHOD_FETCH_OBJECT`.
fn fetch_spoof_target(
    native_context: &mut dyn NativeContext,
) -> Result<(SpoofcheckerTarget, *mut USpoofChecker), NativeError> {
    let (intl_target, _) = fetch_constructed_target::<SpoofcheckerState>(native_context)?;
    let spoof_pointer = intl_target.borrow_state().spoof_pointer;
    Ok((intl_target, spoof_pointer))
}

/// Keeps the object's error code and gives the "(code) NAME" warning a
/// failed call ends with; true on failure.
fn report_icu_failure(
    native_context: &mut dyn NativeContext,
    intl_target: &SpoofcheckerTarget,
    error_code: UErrorCode,
) -> bool {
    intl_target.set_error_code(error_code);
    if !is_icu_failure(error_code) {
        return false;
    }
    native_context.report_warning(&format!("({error_code}) {}", get_error_name(error_code)));
    true
}

/// The length of a UTF-8 text as ICU takes it.
fn get_utf8_length(text_bytes: &[u8]) -> i32 {
    text_bytes.len().min(i32::MAX as usize) as i32
}

/// `Spoofchecker::__construct()`
pub(crate) fn run_spoofchecker_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    crate::intl_error::reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let Some(intl_target) = SpoofcheckerTarget::find_target(&object_handle) else {
        return Err(NativeError::create_throw(
            "Error",
            SpoofcheckerState::UNCONSTRUCTED_TEXT,
        ));
    };
    intl_target.borrow_state().object_error.reset_error();
    if intl_target.borrow_state().is_constructed() {
        return Err(NativeError::create_throw(
            "Error",
            "Spoofchecker object is already constructed",
        ));
    }
    nphp_icu_sys::load_icu_data();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: returns a checker the state closes.
    let spoof_pointer = unsafe { nphp_icu_sys::uspoof_open(&mut error_code) };
    if is_icu_failure(error_code) || spoof_pointer.is_null() {
        if !spoof_pointer.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::uspoof_close(spoof_pointer) };
        }
        intl_target.set_error_code(error_code);
        return Err(NativeError::create_throw(
            "IntlException",
            "Spoofchecker::__construct(): unable to open ICU Spoof Checker",
        ));
    }
    // SAFETY: the checker is open.
    unsafe { nphp_icu_sys::uspoof_setRestrictionLevel(spoof_pointer, DEFAULT_RESTRICTION_LEVEL) };
    // SAFETY: returns a result the state closes.
    let result_pointer = unsafe { nphp_icu_sys::uspoof_openCheckResult(&mut error_code) };
    let mut object_state = intl_target.borrow_state();
    object_state.spoof_pointer = spoof_pointer;
    object_state.result_pointer = result_pointer;
    object_state.object_error.error_code = error_code;
    Ok(PhpValue::Null)
}

/// `Spoofchecker::isSuspicious(string $string, &$errorCode = null): bool`
pub(crate) fn run_spoofchecker_is_suspicious(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let (intl_target, spoof_pointer) = fetch_spoof_target(native_context)?;
    let result_pointer = intl_target.borrow_state().result_pointer;
    let source_bytes = source_text.get_byte_slice();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the checker is open; the result is open or null (allowed);
    // the text stays alive for the call.
    let check_flags = unsafe {
        nphp_icu_sys::uspoof_check2UTF8(
            spoof_pointer,
            source_bytes.as_ptr().cast(),
            get_utf8_length(source_bytes),
            result_pointer,
            &mut error_code,
        )
    };
    if report_icu_failure(native_context, &intl_target, error_code) {
        // SAFETY: the result is open or null; a failed status returns 0.
        let error_mask =
            unsafe { nphp_icu_sys::uspoof_getCheckResultChecks(result_pointer, &mut error_code) };
        if error_mask != check_flags {
            native_context.report_warning(&format!(
                "unexpected error ({check_flags}), does not relate to the flags passed to setChecks ({error_mask})"
            ));
        }
        return Ok(PhpValue::Bool(true));
    }
    if native_context.is_argument_passed(1) {
        native_context.write_reference_argument(1, PhpValue::Int(i64::from(check_flags)));
    }
    Ok(PhpValue::Bool(check_flags != 0))
}

/// `Spoofchecker::areConfusable(string $string1, string $string2, &$errorCode = null): bool`
pub(crate) fn run_spoofchecker_are_confusable(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let first_text = native_context.read_string_argument(0);
    let second_text = native_context.read_string_argument(1);
    let (intl_target, spoof_pointer) = fetch_spoof_target(native_context)?;
    let first_bytes = first_text.get_byte_slice();
    let second_bytes = second_text.get_byte_slice();
    let mut error_code = U_ZERO_ERROR;
    let mut confusable_flags = 0;
    if first_bytes.len() > i32::MAX as usize || second_bytes.len() > i32::MAX as usize {
        error_code = U_BUFFER_OVERFLOW_ERROR;
    } else {
        // SAFETY: the checker is open; both texts stay alive for the call.
        confusable_flags = unsafe {
            nphp_icu_sys::uspoof_areConfusableUTF8(
                spoof_pointer,
                first_bytes.as_ptr().cast(),
                get_utf8_length(first_bytes),
                second_bytes.as_ptr().cast(),
                get_utf8_length(second_bytes),
                &mut error_code,
            )
        };
    }
    if report_icu_failure(native_context, &intl_target, error_code) {
        return Ok(PhpValue::Bool(true));
    }
    if native_context.is_argument_passed(2) {
        native_context.write_reference_argument(2, PhpValue::Int(i64::from(confusable_flags)));
    }
    Ok(PhpValue::Bool(confusable_flags != 0))
}

/// `Spoofchecker::setAllowedLocales(string $locales): void`
pub(crate) fn run_spoofchecker_set_allowed_locales(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let locale_text = native_context.read_string_argument(0);
    let (intl_target, spoof_pointer) = fetch_spoof_target(native_context)?;
    let locale_list = make_c_text(locale_text.get_byte_slice());
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the checker is open; the list is NUL-terminated.
    unsafe {
        nphp_icu_sys::uspoof_setAllowedLocales(spoof_pointer, locale_list.as_ptr(), &mut error_code)
    };
    report_icu_failure(native_context, &intl_target, error_code);
    Ok(PhpValue::Null)
}

/// `Spoofchecker::setChecks(int $checks): void`
pub(crate) fn run_spoofchecker_set_checks(native_context: &mut dyn NativeContext) -> NativeResult {
    let check_flags = native_context.read_int_argument(0);
    let (intl_target, spoof_pointer) = fetch_spoof_target(native_context)?;
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the checker is open. php-src passes the zend_long on as an
    // int32_t, keeping its low 32 bits.
    unsafe { nphp_icu_sys::uspoof_setChecks(spoof_pointer, check_flags as i32, &mut error_code) };
    report_icu_failure(native_context, &intl_target, error_code);
    Ok(PhpValue::Null)
}

/// `Spoofchecker::setRestrictionLevel(int $level): void`
pub(crate) fn run_spoofchecker_set_restriction_level(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let restriction_level = native_context.read_int_argument(0);
    let (_, spoof_pointer) = fetch_spoof_target(native_context)?;
    if !RESTRICTION_LEVEL_ITEMS.contains(&restriction_level) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "level",
            "must be one of Spoofchecker::ASCII, Spoofchecker::SINGLE_SCRIPT_RESTRICTIVE, Spoofchecker::HIGHLY_RESTRICTIVE, Spoofchecker::MODERATELY_RESTRICTIVE, Spoofchecker::MINIMALLY_RESTRICTIVE, or Spoofchecker::UNRESTRICTIVE",
        ));
    }
    // SAFETY: the checker is open; the level is one of ICU's.
    unsafe { nphp_icu_sys::uspoof_setRestrictionLevel(spoof_pointer, restriction_level as c_int) };
    Ok(PhpValue::Null)
}

/// `Spoofchecker::setAllowedChars(string $pattern, int $patternOptions = 0): void`
pub(crate) fn run_spoofchecker_set_allowed_chars(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let pattern_option = if native_context.is_argument_passed(1) {
        native_context.read_int_argument(1)
    } else {
        0
    };
    let (intl_target, spoof_pointer) = fetch_spoof_target(native_context)?;
    let pattern_bytes = pattern_text.get_byte_slice();
    if pattern_bytes.len() > i32::MAX as usize {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "pattern",
            &format!("must be less than or equal to {} bytes long", i32::MAX),
        ));
    }
    if pattern_bytes.first() != Some(&b'[') || pattern_bytes.last() != Some(&b']') {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "pattern",
            "must be a valid regular expression character set pattern",
        ));
    }
    let pattern_items = match convert_utf8_to_utf16(pattern_bytes) {
        Ok(pattern_items) => pattern_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "pattern",
                &format!(
                    "string conversion to unicode encoding failed ({error_code}) {}",
                    get_error_name(error_code)
                ),
            ));
        }
    };
    if pattern_option != 0 && !PATTERN_OPTION_ITEMS.contains(&pattern_option) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "patternOptions",
            "must be a valid pattern option, 0 or (SpoofChecker::IGNORE_SPACE|(<none> or SpoofChecker::CASE_INSENSITIVE or SpoofChecker::ADD_CASE_MAPPINGS or SpoofChecker::SIMPLE_CASE_INSENSITIVE))",
        ));
    }
    // SAFETY: returns a set closed below.
    let char_set = unsafe { nphp_icu_sys::uset_openEmpty() };
    if char_set.is_null() {
        return Err(NativeError::create_throw(
            "Error",
            "Spoofchecker::setAllowedChars(): out of memory",
        ));
    }
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the set is open; the pattern stays alive for the call.
    unsafe {
        nphp_icu_sys::uset_applyPattern(
            char_set,
            pattern_items.as_ptr(),
            get_icu_length(&pattern_items),
            pattern_option as u32,
            &mut error_code,
        )
    };
    if is_icu_failure(error_code) {
        // SAFETY: opened above, closed once.
        unsafe { nphp_icu_sys::uset_close(char_set) };
        intl_target.set_error_code(error_code);
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "pattern",
            &format!(
                "must be a valid regular expression character set pattern ({error_code}) {}",
                get_error_name(error_code)
            ),
        ));
    }
    // SAFETY: the set and the checker are open; the checker keeps a copy
    // of the set, which is closed once.
    unsafe {
        nphp_icu_sys::uset_compact(char_set);
        nphp_icu_sys::uspoof_setAllowedChars(spoof_pointer, char_set, &mut error_code);
        nphp_icu_sys::uset_close(char_set);
    }
    report_icu_failure(native_context, &intl_target, error_code);
    Ok(PhpValue::Null)
}
