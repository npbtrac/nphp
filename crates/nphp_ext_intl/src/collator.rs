//! `Collator` and the `collator_*()` functions, ported from php-src's
//! `ext/intl/collator` on ICU's `ucol` API, with the comparison rules of
//! `collator_sort.c` and `collator_is_numeric.c`.

use std::cmp::Ordering;
use std::ffi::c_int;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpValue,
    make_string_value,
};
use nphp_icu_sys::{U_ZERO_ERROR, UCollator};

use crate::icu_text::{
    U_ILLEGAL_ARGUMENT_ERROR, convert_utf8_to_utf16, get_icu_length, make_c_text, read_c_text,
};
use crate::intl_error::{IntlError, reset_global_error, run_in_constructor_mode, set_global_error};
use crate::intl_object::{
    ConstructResult, IntlObjectState, IntlPayload, IntlTarget, fetch_constructed_target,
    finish_construct, make_construct_target, read_target_object,
};
use crate::locale_function::{
    INTL_MAX_LOCALE_LEN, describe_locale_too_long, resolve_locale_argument,
};

/// The data of a `Collator`.
pub(crate) struct CollatorState {
    collator_pointer: *mut UCollator,
    object_error: IntlError,
}

impl Default for CollatorState {
    fn default() -> Self {
        CollatorState {
            collator_pointer: std::ptr::null_mut(),
            object_error: IntlError::default(),
        }
    }
}

impl Drop for CollatorState {
    fn drop(&mut self) {
        if !self.collator_pointer.is_null() {
            // SAFETY: opened by ucol_open, closed once.
            unsafe { nphp_icu_sys::ucol_close(self.collator_pointer) };
        }
    }
}

impl IntlObjectState for CollatorState {
    const UNCONSTRUCTED_TEXT: &'static str = "Object not initialized";
    const IS_UNCLONEABLE: bool = true;

    fn is_constructed(&self) -> bool {
        !self.collator_pointer.is_null()
    }

    fn get_object_error(&mut self) -> &mut IntlError {
        &mut self.object_error
    }

    fn clone_state(&self) -> Result<Self, String> {
        Err("Trying to clone an uncloneable object of class Collator".to_string())
    }
}

pub(crate) fn create_collator_payload() -> std::rc::Rc<dyn nphp_ext_api::ObjectPayload> {
    IntlPayload::<CollatorState>::create_payload()
}

type CollatorTarget = IntlTarget<CollatorState>;

const SORT_NUMERIC: i64 = 2;
const SORT_STRING: i64 = 1;

/// `collator_create(string $locale): ?Collator`
pub(crate) fn run_collator_create(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_collator(native_context, false)
}

/// `Collator::__construct(string $locale)`
pub(crate) fn run_collator_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    run_in_constructor_mode(native_context, |native_context| {
        construct_collator(native_context, true)
    })
}

fn construct_collator(
    native_context: &mut dyn NativeContext,
    is_constructor: bool,
) -> NativeResult {
    reset_global_error(native_context);
    let locale_text = native_context.read_string_argument(0);
    if locale_text.get_length() > INTL_MAX_LOCALE_LEN {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            &describe_locale_too_long(),
        );
        return Ok(PhpValue::Null);
    }
    let intl_target =
        make_construct_target::<CollatorState>(native_context, "Collator", is_constructor)?;
    let construct_result =
        fill_collator(native_context, &intl_target, locale_text.get_byte_slice());
    finish_construct(intl_target, is_constructor, construct_result)
}

fn fill_collator(
    native_context: &mut dyn NativeContext,
    intl_target: &CollatorTarget,
    locale_bytes: &[u8],
) -> ConstructResult {
    if intl_target.borrow_state().is_constructed() {
        return Err(NativeError::create_throw(
            "Error",
            "Collator object is already constructed",
        ));
    }
    intl_target.borrow_state().object_error.reset_error();
    let locale_bytes = resolve_locale_argument(native_context, locale_bytes);
    let locale_text = make_c_text(&locale_bytes);
    nphp_icu_sys::load_icu_data();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the locale is a valid C string.
    let collator_pointer =
        unsafe { nphp_icu_sys::ucol_open(locale_text.as_ptr(), &mut error_code) };
    {
        let mut collator_state = intl_target.borrow_state();
        collator_state.collator_pointer = collator_pointer;
        collator_state.object_error.error_code = error_code;
    }
    Ok(!intl_target.check_status(native_context, "unable to open ICU collator"))
}

fn get_collator_pointer(intl_target: &CollatorTarget) -> *mut UCollator {
    intl_target.borrow_state().collator_pointer
}

/// `ucol_strcoll()` of two UTF-16 texts.
fn compare_utf16(
    collator_pointer: *const UCollator,
    left_items: &[u16],
    right_items: &[u16],
) -> i64 {
    // SAFETY: the collator is open; the texts stay alive.
    i64::from(unsafe {
        nphp_icu_sys::ucol_strcoll(
            collator_pointer,
            left_items.as_ptr(),
            get_icu_length(left_items),
            right_items.as_ptr(),
            get_icu_length(right_items),
        )
    })
}

/// `Collator::compare(string $string1, string $string2): int|false`
pub(crate) fn run_collator_compare(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let mut text_items = Vec::new();
    for (argument_index, error_text) in [
        "Error converting first argument to UTF-16",
        "Error converting second argument to UTF-16",
    ]
    .into_iter()
    .enumerate()
    {
        let argument_text = native_context.read_string_argument(argument_offset + argument_index);
        match convert_utf8_to_utf16(argument_text.get_byte_slice()) {
            Ok(converted_items) => text_items.push(converted_items),
            Err(error_code) => {
                intl_target.set_error_code(error_code);
                crate::intl_error::set_global_error_code(native_context, error_code);
                intl_target.set_both_custom_message(native_context, error_text);
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    let collator_pointer = get_collator_pointer(&intl_target);
    Ok(PhpValue::Int(compare_utf16(
        collator_pointer,
        &text_items[0],
        &text_items[1],
    )))
}

/// `Collator::getAttribute(int $attribute): int|false`
pub(crate) fn run_collator_get_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let attribute_kind = native_context.read_int_argument(argument_offset) as c_int;
    let collator_pointer = get_collator_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the collator is open; ICU checks the attribute.
    let attribute_value = unsafe {
        nphp_icu_sys::ucol_getAttribute(collator_pointer, attribute_kind, &mut error_code)
    };
    intl_target.set_error_code(error_code);
    if check_collator_status(
        native_context,
        &intl_target,
        "Error getting attribute value",
    ) {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Int(i64::from(attribute_value)))
}

/// `Collator::setAttribute(int $attribute, int $value): bool`
pub(crate) fn run_collator_set_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let attribute_kind = native_context.read_int_argument(argument_offset) as c_int;
    let attribute_value = native_context.read_int_argument(argument_offset + 1) as c_int;
    let collator_pointer = get_collator_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the collator is open; ICU checks the attribute and value.
    unsafe {
        nphp_icu_sys::ucol_setAttribute(
            collator_pointer,
            attribute_kind,
            attribute_value,
            &mut error_code,
        )
    };
    intl_target.set_error_code(error_code);
    if check_collator_status(
        native_context,
        &intl_target,
        "Error setting attribute value",
    ) {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `COLLATOR_CHECK_STATUS`: the global code becomes the object's; on
/// failure both get the message.
fn check_collator_status(
    native_context: &mut dyn NativeContext,
    intl_target: &CollatorTarget,
    error_text: &str,
) -> bool {
    intl_target.check_status(native_context, error_text)
}

/// `Collator::getStrength(): int`
pub(crate) fn run_collator_get_strength(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<CollatorState>(native_context)?;
    let collator_pointer = get_collator_pointer(&intl_target);
    // SAFETY: the collator is open.
    Ok(PhpValue::Int(i64::from(unsafe {
        nphp_icu_sys::ucol_getStrength(collator_pointer)
    })))
}

/// `Collator::setStrength(int $strength): true`
pub(crate) fn run_collator_set_strength(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let collation_strength = native_context.read_int_argument(argument_offset) as c_int;
    let collator_pointer = get_collator_pointer(&intl_target);
    // SAFETY: the collator is open; ICU ignores an invalid strength.
    unsafe { nphp_icu_sys::ucol_setStrength(collator_pointer, collation_strength) };
    Ok(PhpValue::Bool(true))
}

/// `Collator::getLocale(int $type): string|false`
pub(crate) fn run_collator_get_locale(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let locale_type = native_context.read_int_argument(argument_offset) as c_int;
    let collator_pointer = get_collator_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the collator is open.
    let locale_pointer = unsafe {
        nphp_icu_sys::ucol_getLocaleByType(collator_pointer, locale_type, &mut error_code)
    };
    intl_target.set_error_code(error_code);
    if check_collator_status(native_context, &intl_target, "Error getting locale by type") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_string_value(&read_c_text(locale_pointer)))
}

/// `Collator::getErrorCode(): int|false`
pub(crate) fn run_collator_get_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    Ok(match CollatorTarget::find_target(&object_handle) {
        Some(intl_target) => PhpValue::Int(i64::from(intl_target.get_error_code())),
        None => PhpValue::Bool(false),
    })
}

/// `Collator::getErrorMessage(): string|false`
pub(crate) fn run_collator_get_error_message(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    Ok(match CollatorTarget::find_target(&object_handle) {
        Some(intl_target) => make_string_value(
            intl_target
                .borrow_state()
                .object_error
                .get_error_message()
                .as_bytes(),
        ),
        None => PhpValue::Bool(false),
    })
}

/// The sort key of a UTF-16 text (with its final NUL).
fn make_sort_key(collator_pointer: *const UCollator, text_items: &[u16]) -> Vec<u8> {
    // SAFETY: preflight with no buffer.
    let key_length = unsafe {
        nphp_icu_sys::ucol_getSortKey(
            collator_pointer,
            text_items.as_ptr(),
            get_icu_length(text_items),
            std::ptr::null_mut(),
            0,
        )
    };
    if key_length <= 0 {
        return Vec::new();
    }
    let mut key_bytes = vec![0u8; key_length as usize];
    // SAFETY: the buffer holds key_length bytes.
    let written_length = unsafe {
        nphp_icu_sys::ucol_getSortKey(
            collator_pointer,
            text_items.as_ptr(),
            get_icu_length(text_items),
            key_bytes.as_mut_ptr(),
            key_length,
        )
    };
    key_bytes.truncate((written_length.max(0) as usize).min(key_bytes.len()));
    key_bytes
}

/// `Collator::getSortKey(string $string): string|false`
pub(crate) fn run_collator_get_sort_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let source_text = native_context.read_string_argument(argument_offset);
    let source_items = match convert_utf8_to_utf16(source_text.get_byte_slice()) {
        Ok(source_items) => source_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            crate::intl_error::set_global_error_code(native_context, error_code);
            intl_target.set_both_custom_message(
                native_context,
                "Error converting first argument to UTF-16",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let collator_pointer = get_collator_pointer(&intl_target);
    let key_bytes = make_sort_key(collator_pointer, &source_items);
    if key_bytes.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_string_value(&key_bytes[..key_bytes.len() - 1]))
}

/// A value of the array being sorted, as php-src's sort sees it once the
/// strings are converted to UTF-16.
enum SortOperand {
    Text(Vec<u16>),
    Other(PhpValue),
}

/// A number `collator_is_numeric()` found.
#[derive(Clone, Copy)]
enum NumericValue {
    Long(i64),
    Double(f64),
}

fn is_icu_space(code_unit: u16) -> bool {
    // SAFETY: u_isspace takes any code point.
    unsafe { nphp_icu_sys::u_isspace(i32::from(code_unit)) != 0 }
}

/// `collator_u_strtol()` in base 10: the value (`None` on overflow) and
/// where it stopped.
fn parse_utf16_long(text_items: &[u16]) -> (Option<i64>, usize) {
    let read_unit = |unit_index: usize| text_items.get(unit_index).copied().unwrap_or(0);
    let mut unit_index = 0;
    while is_icu_space(read_unit(unit_index)) && unit_index < text_items.len() {
        unit_index += 1;
    }
    let mut is_negative = false;
    if read_unit(unit_index) == u16::from(b'-') {
        is_negative = true;
        unit_index += 1;
    } else if read_unit(unit_index) == u16::from(b'+') {
        unit_index += 1;
    }
    let mut accumulated_value: u64 = 0;
    let cutoff_value: u64 = if is_negative {
        i64::MIN.unsigned_abs()
    } else {
        i64::MAX as u64
    };
    let mut digit_count = 0;
    let mut has_overflow = false;
    while (u16::from(b'0')..=u16::from(b'9')).contains(&read_unit(unit_index)) {
        let digit_value = u64::from(read_unit(unit_index) - u16::from(b'0'));
        match accumulated_value
            .checked_mul(10)
            .and_then(|scaled_value| scaled_value.checked_add(digit_value))
        {
            Some(next_value) if next_value <= cutoff_value => accumulated_value = next_value,
            _ => has_overflow = true,
        }
        digit_count += 1;
        unit_index += 1;
    }
    if digit_count == 0 {
        return (Some(0), 0);
    }
    if has_overflow {
        return (None, unit_index);
    }
    let signed_value = if is_negative {
        (accumulated_value as i64).wrapping_neg()
    } else {
        accumulated_value as i64
    };
    (Some(signed_value), unit_index)
}

/// `collator_u_strtod()`: the value and where it stopped (0 when there is
/// no number).
fn parse_utf16_double(text_items: &[u16]) -> (f64, usize) {
    let read_unit = |unit_index: usize| text_items.get(unit_index).copied().unwrap_or(0);
    let is_digit = |code_unit: u16| (u16::from(b'0')..=u16::from(b'9')).contains(&code_unit);
    let mut unit_index = 0;
    while unit_index < text_items.len() && is_icu_space(read_unit(unit_index)) {
        unit_index += 1;
    }
    let number_start = unit_index;
    if read_unit(unit_index) == u16::from(b'-') || read_unit(unit_index) == u16::from(b'+') {
        unit_index += 1;
    }
    let mut has_digit = false;
    while is_digit(read_unit(unit_index)) {
        has_digit = true;
        unit_index += 1;
    }
    if read_unit(unit_index) == u16::from(b'.') {
        unit_index += 1;
        while is_digit(read_unit(unit_index)) {
            has_digit = true;
            unit_index += 1;
        }
    }
    if (read_unit(unit_index) == u16::from(b'e') || read_unit(unit_index) == u16::from(b'E'))
        && has_digit
    {
        let exponent_start = unit_index;
        unit_index += 1;
        if read_unit(unit_index) == u16::from(b'-') || read_unit(unit_index) == u16::from(b'+') {
            unit_index += 1;
        }
        let mut has_exponent_digit = false;
        while is_digit(read_unit(unit_index)) {
            has_exponent_digit = true;
            unit_index += 1;
        }
        if !has_exponent_digit {
            unit_index = exponent_start;
        }
    }
    if !has_digit {
        return (0.0, 0);
    }
    let number_text: String = text_items[number_start..unit_index]
        .iter()
        .map(|code_unit| char::from(*code_unit as u8))
        .collect();
    let mut normalized_text = number_text.clone();
    if let Some(dot_index) = normalized_text.find('.') {
        let after_dot = &normalized_text[dot_index + 1..];
        if after_dot.is_empty() || after_dot.starts_with(['e', 'E']) {
            normalized_text.insert(dot_index + 1, '0');
        }
    }
    (normalized_text.parse::<f64>().unwrap_or(0.0), unit_index)
}

/// `collator_is_numeric()` without errors allowed.
fn find_numeric_value(text_items: &[u16]) -> Option<NumericValue> {
    if text_items.is_empty() {
        return None;
    }
    let skip_space = |mut unit_index: usize| {
        while unit_index < text_items.len() && is_icu_space(text_items[unit_index]) {
            unit_index += 1;
        }
        unit_index
    };
    let (long_value, long_end) = parse_utf16_long(text_items);
    if let Some(long_value) = long_value {
        let long_end = skip_space(long_end);
        if long_end == text_items.len() {
            return Some(NumericValue::Long(long_value));
        }
        let first_unit = text_items[0];
        if long_end == 0 && first_unit != u16::from(b'.') && first_unit != u16::from(b'-') {
            return None;
        }
    }
    let (double_value, double_end) = parse_utf16_double(text_items);
    if double_value == 0.0 && double_end == 0 {
        return None;
    }
    if skip_space(double_end) == text_items.len() {
        if !double_value.is_finite() {
            return None;
        }
        return Some(NumericValue::Double(double_value));
    }
    None
}

fn convert_numeric_value(numeric_value: NumericValue) -> PhpValue {
    match numeric_value {
        NumericValue::Long(long_value) => PhpValue::Int(long_value),
        NumericValue::Double(double_value) => PhpValue::Float(double_value),
    }
}

fn convert_operand_text(text_items: &[u16]) -> PhpValue {
    make_string_value(&String::from_utf16_lossy(text_items).into_bytes())
}

/// `collator_convert_object_to_string()`: an object with `__toString()`
/// becomes its UTF-16 text.
fn convert_object_operand(
    native_context: &mut dyn NativeContext,
    sort_operand: &SortOperand,
) -> SortOperand {
    if let SortOperand::Other(PhpValue::Object(object_handle)) = sort_operand
        && native_context.has_method(object_handle, "__toString")
    {
        let object_value = PhpValue::Object(object_handle.clone());
        return match native_context.convert_to_string(&object_value) {
            Ok(object_text) => match convert_utf8_to_utf16(object_text.get_byte_slice()) {
                Ok(text_items) => SortOperand::Text(text_items),
                Err(_) => {
                    native_context.report_diagnostic(
                        nphp_ext_api::DiagnosticLevel::Warning,
                        "Error casting object to string in collator_convert_object_to_string()"
                            .to_string(),
                    );
                    SortOperand::Text(Vec::new())
                }
            },
            Err(native_error) => {
                native_context.keep_pending_error(native_error);
                SortOperand::Text(Vec::new())
            }
        };
    }
    match sort_operand {
        SortOperand::Text(text_items) => SortOperand::Text(text_items.clone()),
        SortOperand::Other(other_value) => SortOperand::Other(other_value.clone()),
    }
}

/// `collator_normalize_sort_argument()`.
fn normalize_sort_operand(sort_operand: &SortOperand) -> PhpValue {
    match sort_operand {
        SortOperand::Text(text_items) => match find_numeric_value(text_items) {
            Some(numeric_value) => convert_numeric_value(numeric_value),
            None => convert_operand_text(text_items),
        },
        SortOperand::Other(other_value) => other_value.clone(),
    }
}

/// `collator_regular_compare_function()`.
fn compare_regular(
    native_context: &mut dyn NativeContext,
    collator_pointer: *const UCollator,
    left_operand: &SortOperand,
    right_operand: &SortOperand,
) -> i64 {
    let left_operand = convert_object_operand(native_context, left_operand);
    let right_operand = convert_object_operand(native_context, right_operand);
    if let (SortOperand::Text(left_items), SortOperand::Text(right_items)) =
        (&left_operand, &right_operand)
    {
        let left_number = find_numeric_value(left_items);
        let right_number = left_number.and_then(|_| find_numeric_value(right_items));
        match (left_number, right_number) {
            (Some(left_number), Some(right_number)) => {
                return i64::from(native_context.compare_values(
                    &convert_numeric_value(left_number),
                    &convert_numeric_value(right_number),
                ));
            }
            _ => return compare_utf16(collator_pointer, left_items, right_items),
        }
    }
    let left_value = normalize_sort_operand(&left_operand);
    let right_value = normalize_sort_operand(&right_operand);
    i64::from(native_context.compare_values(&left_value, &right_value))
}

/// `collator_numeric_compare_function()`.
fn compare_numeric(
    native_context: &mut dyn NativeContext,
    left_operand: &SortOperand,
    right_operand: &SortOperand,
) -> i64 {
    let mut convert_operand = |sort_operand: &SortOperand| -> f64 {
        match sort_operand {
            SortOperand::Text(text_items) => match find_numeric_value(text_items) {
                Some(NumericValue::Long(long_value)) => long_value as f64,
                Some(NumericValue::Double(double_value)) => double_value,
                None => 0.0,
            },
            SortOperand::Other(other_value) => native_context.convert_to_float(other_value),
        }
    };
    let left_number = convert_operand(left_operand);
    let right_number = convert_operand(right_operand);
    match left_number.partial_cmp(&right_number) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Greater) => 1,
        _ => {
            if left_number == right_number {
                0
            } else {
                1
            }
        }
    }
}

/// `collator_icu_compare_function()`.
fn compare_as_strings(
    native_context: &mut dyn NativeContext,
    collator_pointer: *const UCollator,
    left_operand: &SortOperand,
    right_operand: &SortOperand,
) -> i64 {
    let mut convert_operand = |sort_operand: &SortOperand| -> Vec<u16> {
        match sort_operand {
            SortOperand::Text(text_items) => text_items.clone(),
            SortOperand::Other(other_value) => {
                let value_text = match native_context.convert_to_string(other_value) {
                    Ok(value_text) => value_text,
                    Err(native_error) => {
                        native_context.keep_pending_error(native_error);
                        return Vec::new();
                    }
                };
                match convert_utf8_to_utf16(value_text.get_byte_slice()) {
                    Ok(text_items) => text_items,
                    Err(_) => {
                        native_context.report_diagnostic(
                            nphp_ext_api::DiagnosticLevel::Warning,
                            "Error casting object to string in collator_convert_zstr_utf8_to_utf16()".to_string(),
                        );
                        Vec::new()
                    }
                }
            }
        }
    };
    let left_items = convert_operand(left_operand);
    let right_items = convert_operand(right_operand);
    compare_utf16(collator_pointer, &left_items, &right_items)
}

/// `Collator::sort(array &$array, int $flags = Collator::SORT_REGULAR): bool`
pub(crate) fn run_collator_sort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_collator_array(native_context, true)
}

/// `Collator::asort(array &$array, int $flags = Collator::SORT_REGULAR): bool`
pub(crate) fn run_collator_asort(native_context: &mut dyn NativeContext) -> NativeResult {
    sort_collator_array(native_context, false)
}

fn sort_collator_array(
    native_context: &mut dyn NativeContext,
    is_renumbered: bool,
) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let source_array = native_context.read_array_argument(argument_offset);
    let sort_flags = native_context.read_int_argument(argument_offset + 1);
    let mut entry_items: Vec<(ArrayKey, PhpValue, SortOperand)> = Vec::new();
    for (entry_key, entry_value) in source_array.iterate_entry_items() {
        let entry_value = entry_value.clone();
        let sort_operand = match &entry_value {
            PhpValue::String(string_value) => {
                match convert_utf8_to_utf16(string_value.get_byte_slice()) {
                    Ok(text_items) => SortOperand::Text(text_items),
                    Err(error_code) => {
                        intl_target.set_error_code(error_code);
                        intl_target.check_status(
                            native_context,
                            "Error converting hash from UTF-8 to UTF-16",
                        );
                        return Ok(PhpValue::Bool(false));
                    }
                }
            }
            other_value => SortOperand::Other(other_value.clone()),
        };
        entry_items.push((entry_key, entry_value, sort_operand));
    }
    crate::intl_error::set_global_error_code(native_context, U_ZERO_ERROR);
    let collator_pointer = get_collator_pointer(&intl_target);
    entry_items.sort_by(|left_entry, right_entry| {
        let compare_result = match sort_flags {
            SORT_NUMERIC => compare_numeric(native_context, &left_entry.2, &right_entry.2),
            SORT_STRING => compare_as_strings(
                native_context,
                collator_pointer,
                &left_entry.2,
                &right_entry.2,
            ),
            _ => compare_regular(
                native_context,
                collator_pointer,
                &left_entry.2,
                &right_entry.2,
            ),
        };
        compare_result.cmp(&0)
    });
    let mut sorted_array = PhpArray::create_empty();
    for (entry_key, entry_value, _) in entry_items {
        if is_renumbered {
            let _ = sorted_array.push_value(entry_value);
        } else {
            sorted_array.set_value(entry_key, entry_value);
        }
    }
    native_context.write_reference_argument(argument_offset, PhpValue::Array(sorted_array));
    Ok(PhpValue::Bool(true))
}

/// `Collator::sortWithSortKeys(array &$array): bool`
pub(crate) fn run_collator_sort_with_sort_keys(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (intl_target, argument_offset) = fetch_constructed_target::<CollatorState>(native_context)?;
    let source_array = native_context.read_array_argument(argument_offset);
    if source_array.is_empty() {
        return Ok(PhpValue::Bool(true));
    }
    let collator_pointer = get_collator_pointer(&intl_target);
    let mut keyed_items: Vec<(Vec<u8>, PhpValue)> = Vec::new();
    for (_, entry_value) in source_array.iterate_entry_items() {
        let text_items = match entry_value {
            PhpValue::String(string_value) => {
                match convert_utf8_to_utf16(string_value.get_byte_slice()) {
                    Ok(text_items) => text_items,
                    Err(error_code) => {
                        intl_target.set_error_code(error_code);
                        crate::intl_error::set_global_error_code(native_context, error_code);
                        intl_target
                            .set_both_custom_message(native_context, "Sort with sort keys failed");
                        return Ok(PhpValue::Bool(false));
                    }
                }
            }
            _ => Vec::new(),
        };
        let mut sort_key = make_sort_key(collator_pointer, &text_items);
        // php-src compares the keys with strcmp().
        if let Some(nul_index) = sort_key.iter().position(|key_byte| *key_byte == 0) {
            sort_key.truncate(nul_index);
        }
        keyed_items.push((sort_key, entry_value.clone()));
    }
    keyed_items.sort_by(|left_item, right_item| left_item.0.cmp(&right_item.0));
    let sorted_array = PhpArray::create_list(
        keyed_items
            .into_iter()
            .map(|(_, entry_value)| entry_value)
            .collect(),
    );
    native_context.write_reference_argument(argument_offset, PhpValue::Array(sorted_array));
    Ok(PhpValue::Bool(true))
}
