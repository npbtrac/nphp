//! `NumberFormatter` and the `numfmt_*()` functions, ported from php-src's
//! `ext/intl/formatter` (`formatter_main.c`, `formatter_format.c`,
//! `formatter_parse.c`, `formatter_attr.c`) on ICU's `unum` API.

use std::ffi::c_int;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue, make_string_value,
};
use nphp_icu_sys::{U_ZERO_ERROR, UErrorCode, UNumberFormat, UParseError, is_icu_failure};

use crate::icu_text::{
    U_ILLEGAL_ARGUMENT_ERROR, U_UNSUPPORTED_ERROR, convert_utf8_to_utf16, convert_utf16_to_utf8,
    fill_uchar_buffer, get_icu_length, make_c_text, read_c_text,
};
use crate::intl_error::{IntlError, reset_global_error, run_in_constructor_mode, set_global_error};
use crate::intl_object::{
    ConstructResult, IntlObjectState, IntlPayload, IntlTarget, fetch_constructed_target,
    finish_construct, make_construct_target, read_target_object,
};
use crate::locale_function::{
    INTL_MAX_LOCALE_LEN, canonicalize_locale, describe_locale_too_long, resolve_locale_argument,
};

/// The data of a `NumberFormatter` (php-src's `formatter_data`).
pub(crate) struct NumberFormatterState {
    format_pointer: *mut UNumberFormat,
    object_error: IntlError,
}

impl Default for NumberFormatterState {
    fn default() -> Self {
        NumberFormatterState {
            format_pointer: std::ptr::null_mut(),
            object_error: IntlError::default(),
        }
    }
}

impl Drop for NumberFormatterState {
    fn drop(&mut self) {
        if !self.format_pointer.is_null() {
            // SAFETY: the formatter was opened by unum_open or unum_clone
            // and is closed once.
            unsafe { nphp_icu_sys::unum_close(self.format_pointer) };
        }
    }
}

impl IntlObjectState for NumberFormatterState {
    const UNCONSTRUCTED_TEXT: &'static str = "Found unconstructed NumberFormatter";

    fn is_constructed(&self) -> bool {
        !self.format_pointer.is_null()
    }

    fn get_object_error(&mut self) -> &mut IntlError {
        &mut self.object_error
    }

    fn clone_state(&self) -> Result<Self, String> {
        if self.format_pointer.is_null() {
            return Err("Cannot clone uninitialized NumberFormatter".to_string());
        }
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the formatter is open.
        let cloned_pointer =
            unsafe { nphp_icu_sys::unum_clone(self.format_pointer, &mut error_code) };
        if is_icu_failure(error_code) || cloned_pointer.is_null() {
            if !cloned_pointer.is_null() {
                // SAFETY: just cloned.
                unsafe { nphp_icu_sys::unum_close(cloned_pointer) };
            }
            return Err("Failed to clone NumberFormatter".to_string());
        }
        Ok(NumberFormatterState {
            format_pointer: cloned_pointer,
            object_error: IntlError::default(),
        })
    }
}

pub(crate) fn create_number_formatter_payload() -> std::rc::Rc<dyn nphp_ext_api::ObjectPayload> {
    IntlPayload::<NumberFormatterState>::create_payload()
}

type FormatterTarget = IntlTarget<NumberFormatterState>;

const FORMAT_TYPE_DEFAULT: i64 = 0;
const FORMAT_TYPE_INT32: i64 = 1;
const FORMAT_TYPE_INT64: i64 = 2;
const FORMAT_TYPE_DOUBLE: i64 = 3;
const FORMAT_TYPE_CURRENCY: i64 = 4;
/// `UNUM_ROUNDING_INCREMENT`.
const ROUNDING_INCREMENT_ATTRIBUTE: i64 = 12;
/// `UNUM_FORMAT_SYMBOL_COUNT` of ICU 79.
const FORMAT_SYMBOL_COUNT: i64 = 29;

/// `numfmt_create(string $locale, int $style, ?string $pattern = null): ?NumberFormatter`
pub(crate) fn run_numfmt_create(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_number_formatter(native_context, false)
}

/// `NumberFormatter::__construct(string $locale, int $style, ?string $pattern = null)`
pub(crate) fn run_number_formatter_construct(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    run_in_constructor_mode(native_context, |native_context| {
        construct_number_formatter(native_context, true)
    })
}

fn construct_number_formatter(
    native_context: &mut dyn NativeContext,
    is_constructor: bool,
) -> NativeResult {
    reset_global_error(native_context);
    let locale_text = native_context.read_string_argument(0);
    let format_style = native_context.read_int_argument(1);
    let pattern_text = native_context.read_optional_string_argument(2);
    if locale_text.get_length() > INTL_MAX_LOCALE_LEN {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            &describe_locale_too_long(),
        );
        return Ok(PhpValue::Null);
    }
    let intl_target = make_construct_target::<NumberFormatterState>(
        native_context,
        "NumberFormatter",
        is_constructor,
    )?;
    let construct_result = fill_number_formatter(
        native_context,
        &intl_target,
        locale_text.get_byte_slice(),
        format_style,
        pattern_text
            .as_ref()
            .map(|pattern_text| pattern_text.get_byte_slice()),
    );
    finish_construct(intl_target, is_constructor, construct_result)
}

fn fill_number_formatter(
    native_context: &mut dyn NativeContext,
    intl_target: &FormatterTarget,
    locale_bytes: &[u8],
    format_style: i64,
    pattern_bytes: Option<&[u8]>,
) -> ConstructResult {
    if intl_target.borrow_state().is_constructed() {
        return Err(NativeError::create_throw(
            "Error",
            "NumberFormatter object is already constructed",
        ));
    }
    intl_target.borrow_state().object_error.reset_error();
    let mut pattern_items = None;
    if let Some(pattern_bytes) = pattern_bytes
        && !pattern_bytes.is_empty()
    {
        match convert_utf8_to_utf16(pattern_bytes) {
            Ok(converted_items) => pattern_items = Some(converted_items),
            Err(error_code) => {
                intl_target.set_error_code(error_code);
                intl_target.check_status(native_context, "error converting pattern to UTF-16");
                return Ok(false);
            }
        }
    }
    let locale_bytes = resolve_locale_argument(native_context, locale_bytes);
    let locale_text = make_c_text(&locale_bytes);
    nphp_icu_sys::load_icu_data();
    // SAFETY: the locale is a valid C string.
    let language_code =
        read_c_text(unsafe { nphp_icu_sys::uloc_getISO3Language(locale_text.as_ptr()) });
    if language_code.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "locale",
            &format!(
                "\"{}\" is invalid",
                String::from_utf8_lossy(locale_text.as_bytes())
            ),
        ));
    }
    let final_locale = canonicalize_locale(locale_text.as_bytes())
        .map(|canonical_bytes| make_c_text(&canonical_bytes))
        .unwrap_or(locale_text);
    let mut error_code = U_ZERO_ERROR;
    let (pattern_pointer, pattern_length) = match &pattern_items {
        Some(pattern_items) => (pattern_items.as_ptr(), get_icu_length(pattern_items)),
        None => (std::ptr::null(), 0),
    };
    // SAFETY: the pattern and locale stay alive for the call.
    let format_pointer = unsafe {
        nphp_icu_sys::unum_open(
            format_style.clamp(i64::from(c_int::MIN), i64::from(c_int::MAX)) as c_int,
            pattern_pointer,
            pattern_length,
            final_locale.as_ptr(),
            std::ptr::null_mut(),
            &mut error_code,
        )
    };
    {
        let mut formatter_state = intl_target.borrow_state();
        formatter_state.format_pointer = format_pointer;
        formatter_state.object_error.error_code = error_code;
    }
    Ok(!intl_target.check_status(native_context, "number formatter creation failed"))
}

/// The open formatter of a method's object.
fn get_format_pointer(intl_target: &FormatterTarget) -> *mut UNumberFormat {
    intl_target.borrow_state().format_pointer
}

/// `INTL_METHOD_RETVAL_UTF8`.
fn return_utf8_text(
    native_context: &mut dyn NativeContext,
    intl_target: &FormatterTarget,
    text_items: &[u16],
) -> NativeResult {
    match convert_utf16_to_utf8(text_items) {
        Ok(text_bytes) => Ok(make_string_value(&text_bytes)),
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error converting value to UTF-8");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// Stores an ICU call's error in the object and checks it; `Some(false)`
/// to return on failure.
fn store_result<ResultType>(
    native_context: &mut dyn NativeContext,
    intl_target: &FormatterTarget,
    call_result: Result<ResultType, UErrorCode>,
    error_text: &str,
) -> Option<ResultType> {
    match call_result {
        Ok(result_value) => {
            crate::intl_error::set_global_error_code(native_context, U_ZERO_ERROR);
            Some(result_value)
        }
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, error_text);
            None
        }
    }
}

/// php-src's `zend_dval_to_lval()`: 0 for a float out of range.
fn convert_float_to_long(float_value: f64) -> i64 {
    if !float_value.is_finite()
        || float_value >= 9.223_372_036_854_776e18
        || float_value < -9.223_372_036_854_776e18
    {
        return 0;
    }
    float_value as i64
}

/// A C cast of a double to `int64_t` (x86's result for one out of range).
fn cast_float_to_int64(float_value: f64) -> i64 {
    if !float_value.is_finite()
        || float_value >= 9.223_372_036_854_776e18
        || float_value < -9.223_372_036_854_776e18
    {
        return i64::MIN;
    }
    float_value as i64
}

/// `NumberFormatter::format(int|float $num, int $type = NumberFormatter::TYPE_DEFAULT): string|false`
pub(crate) fn run_numfmt_format(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let number_value = native_context.read_argument(argument_offset);
    let mut format_type = native_context.read_int_argument(argument_offset + 1);
    if format_type == FORMAT_TYPE_DEFAULT {
        format_type = match number_value {
            PhpValue::Float(_) => FORMAT_TYPE_DOUBLE,
            _ => FORMAT_TYPE_INT64,
        };
    }
    let format_pointer = get_format_pointer(&intl_target);
    let format_result = match format_type {
        FORMAT_TYPE_INT32 => {
            let int_value = match number_value {
                PhpValue::Float(float_value) => convert_float_to_long(float_value),
                PhpValue::Int(int_value) => int_value,
                _ => 0,
            } as i32;
            fill_uchar_buffer(32, |result_buffer, result_capacity, error_code| {
                // SAFETY: the formatter is open; the buffer is large enough.
                unsafe {
                    nphp_icu_sys::unum_format(
                        format_pointer,
                        int_value,
                        result_buffer,
                        result_capacity,
                        std::ptr::null_mut(),
                        error_code,
                    )
                }
            })
        }
        FORMAT_TYPE_INT64 => {
            let int_value = match number_value {
                PhpValue::Float(float_value) => cast_float_to_int64(float_value),
                PhpValue::Int(int_value) => int_value,
                _ => 0,
            };
            fill_uchar_buffer(32, |result_buffer, result_capacity, error_code| {
                // SAFETY: see above.
                unsafe {
                    nphp_icu_sys::unum_formatInt64(
                        format_pointer,
                        int_value,
                        result_buffer,
                        result_capacity,
                        std::ptr::null_mut(),
                        error_code,
                    )
                }
            })
        }
        FORMAT_TYPE_DOUBLE => {
            let float_value = match number_value {
                PhpValue::Float(float_value) => float_value,
                PhpValue::Int(int_value) => int_value as f64,
                _ => 0.0,
            };
            fill_uchar_buffer(32, |result_buffer, result_capacity, error_code| {
                // SAFETY: see above.
                unsafe {
                    nphp_icu_sys::unum_formatDouble(
                        format_pointer,
                        float_value,
                        result_buffer,
                        result_capacity,
                        std::ptr::null_mut(),
                        error_code,
                    )
                }
            })
        }
        FORMAT_TYPE_CURRENCY => {
            return Err(create_currency_type_error(
                native_context,
                argument_offset,
                "formatCurrency",
                "numfmt_format_currency",
            ));
        }
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                argument_offset + 2,
                "type",
                "must be a NumberFormatter::TYPE_* constant",
            ));
        }
    };
    let Some(formatted_items) = store_result(
        native_context,
        &intl_target,
        format_result,
        "Number formatting failed",
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    return_utf8_text(native_context, &intl_target, &formatted_items)
}

fn create_currency_type_error(
    native_context: &mut dyn NativeContext,
    argument_offset: usize,
    method_name: &str,
    function_name: &str,
) -> NativeError {
    if argument_offset == 0 {
        native_context.create_argument_error(
            "ValueError",
            2,
            "type",
            &format!(
                "cannot be NumberFormatter::TYPE_CURRENCY constant, use NumberFormatter::{method_name}() method instead"
            ),
        )
    } else {
        native_context.create_argument_error(
            "ValueError",
            3,
            "type",
            &format!(
                "cannot be NumberFormatter::TYPE_CURRENCY constant, use {function_name}() function instead"
            ),
        )
    }
}

/// `NumberFormatter::formatCurrency(float $amount, string $currency): string|false`
pub(crate) fn run_numfmt_format_currency(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let amount_value = native_context.read_float_argument(argument_offset);
    let currency_text = native_context.read_string_argument(argument_offset + 1);
    let mut currency_items = match convert_utf8_to_utf16(currency_text.get_byte_slice()) {
        Ok(currency_items) => currency_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Currency conversion to UTF-16 failed");
            return Ok(PhpValue::Bool(false));
        }
    };
    crate::intl_error::set_global_error_code(native_context, U_ZERO_ERROR);
    // ICU reads the currency code as a NUL-terminated 3-letter code.
    currency_items.push(0);
    while currency_items.len() < 4 {
        currency_items.push(0);
    }
    let format_pointer = get_format_pointer(&intl_target);
    let format_result = fill_uchar_buffer(32, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open; the currency is NUL-terminated.
        unsafe {
            nphp_icu_sys::unum_formatDoubleCurrency(
                format_pointer,
                amount_value,
                currency_items.as_mut_ptr(),
                result_buffer,
                result_capacity,
                std::ptr::null_mut(),
                error_code,
            )
        }
    });
    match format_result {
        Ok(formatted_items) => return_utf8_text(native_context, &intl_target, &formatted_items),
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            crate::intl_error::set_global_error_code(native_context, error_code);
            intl_target.set_both_custom_message(native_context, "Number formatting failed");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `intl_convert_utf8_offset_to_utf16()`: `Err` for an offset inside an
/// ill-formed or cut sequence.
fn convert_utf8_offset(text_bytes: &[u8], byte_position: i32) -> Result<i32, UErrorCode> {
    if byte_position < 0 || byte_position as usize > text_bytes.len() {
        return Ok(byte_position);
    }
    let prefix_items = convert_utf8_to_utf16(&text_bytes[..byte_position as usize])?;
    Ok(prefix_items.len() as i32)
}

/// `intl_convert_utf16_offset_to_utf8()`.
pub(crate) fn convert_utf16_offset(text_items: &[u16], mut unit_position: i32) -> i32 {
    if unit_position < 0 || unit_position as usize > text_items.len() {
        return unit_position;
    }
    let position_index = unit_position as usize;
    if position_index > 0
        && position_index < text_items.len()
        && (0xD800..0xDC00).contains(&text_items[position_index - 1])
        && (0xDC00..0xE000).contains(&text_items[position_index])
    {
        unit_position -= 1;
    }
    String::from_utf16_lossy(&text_items[..unit_position as usize]).len() as i32
}

/// `NumberFormatter::parse(string $string, int $type = NumberFormatter::TYPE_DOUBLE, &$offset = null): int|float|false`
pub(crate) fn run_numfmt_parse(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let source_text = native_context.read_string_argument(argument_offset);
    let parse_type = native_context.read_int_argument(argument_offset + 1);
    let mut parse_position = None;
    if native_context.is_argument_passed(argument_offset + 2) {
        let position_value = native_context
            .read_argument(argument_offset + 2)
            .resolve_reference();
        parse_position = Some(native_context.convert_to_int(&position_value) as i32);
    }
    let source_items = match convert_utf8_to_utf16(source_text.get_byte_slice()) {
        Ok(source_items) => source_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "String conversion to UTF-16 failed");
            return Ok(PhpValue::Bool(false));
        }
    };
    if let Some(byte_position) = parse_position {
        match convert_utf8_offset(source_text.get_byte_slice(), byte_position) {
            Ok(unit_position) => parse_position = Some(unit_position),
            Err(error_code) => {
                intl_target.set_error_code(error_code);
                intl_target.check_status(native_context, "Invalid UTF-8 offset");
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    let mut position_cell = parse_position.unwrap_or(0);
    let position_pointer: *mut i32 = if parse_position.is_some() {
        &mut position_cell
    } else {
        std::ptr::null_mut()
    };
    let source_length = get_icu_length(&source_items);
    // SAFETY: the formatter is open; the text and position stay alive.
    let parsed_value = unsafe {
        match parse_type {
            FORMAT_TYPE_INT32 => PhpValue::Int(i64::from(nphp_icu_sys::unum_parse(
                format_pointer,
                source_items.as_ptr(),
                source_length,
                position_pointer,
                &mut error_code,
            ))),
            FORMAT_TYPE_INT64 => PhpValue::Int(nphp_icu_sys::unum_parseInt64(
                format_pointer,
                source_items.as_ptr(),
                source_length,
                position_pointer,
                &mut error_code,
            )),
            FORMAT_TYPE_DOUBLE => PhpValue::Float(nphp_icu_sys::unum_parseDouble(
                format_pointer,
                source_items.as_ptr(),
                source_length,
                position_pointer,
                &mut error_code,
            )),
            FORMAT_TYPE_CURRENCY => {
                return Err(create_currency_type_error(
                    native_context,
                    argument_offset,
                    "parseCurrency",
                    "numfmt_parse_currency",
                ));
            }
            _ => {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    argument_offset + 2,
                    "type",
                    "must be a NumberFormatter::TYPE_* constant",
                ));
            }
        }
    };
    if parse_position.is_some() {
        let byte_position = convert_utf16_offset(&source_items, position_cell);
        native_context
            .write_reference_argument(argument_offset + 2, PhpValue::Int(i64::from(byte_position)));
    }
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Number parsing failed") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(parsed_value)
}

/// `NumberFormatter::parseCurrency(string $string, &$currency, &$offset = null): float|false`
pub(crate) fn run_numfmt_parse_currency(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let source_text = native_context.read_string_argument(argument_offset);
    let source_items = match convert_utf8_to_utf16(source_text.get_byte_slice()) {
        Ok(source_items) => source_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "String conversion to UTF-16 failed");
            return Ok(PhpValue::Bool(false));
        }
    };
    let mut parse_position = None;
    if native_context.is_argument_passed(argument_offset + 2) {
        let position_value = native_context
            .read_argument(argument_offset + 2)
            .resolve_reference();
        let byte_position = native_context.convert_to_int(&position_value) as i32;
        match convert_utf8_offset(source_text.get_byte_slice(), byte_position) {
            Ok(unit_position) => parse_position = Some(unit_position),
            Err(error_code) => {
                intl_target.set_error_code(error_code);
                intl_target.check_status(native_context, "Invalid UTF-8 offset");
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    let mut position_cell = parse_position.unwrap_or(0);
    let position_pointer: *mut i32 = if parse_position.is_some() {
        &mut position_cell
    } else {
        std::ptr::null_mut()
    };
    let mut currency_items = [0u16; 5];
    // SAFETY: the formatter is open; the currency buffer holds 4 units
    // and a NUL.
    let parsed_value = unsafe {
        nphp_icu_sys::unum_parseDoubleCurrency(
            format_pointer,
            source_items.as_ptr(),
            get_icu_length(&source_items),
            position_pointer,
            currency_items.as_mut_ptr(),
            &mut error_code,
        )
    };
    if parse_position.is_some() {
        let byte_position = convert_utf16_offset(&source_items, position_cell);
        native_context
            .write_reference_argument(argument_offset + 2, PhpValue::Int(i64::from(byte_position)));
    }
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Number parsing failed") {
        return Ok(PhpValue::Bool(false));
    }
    let currency_end = currency_items
        .iter()
        .position(|currency_unit| *currency_unit == 0)
        .unwrap_or(currency_items.len());
    match convert_utf16_to_utf8(&currency_items[..currency_end]) {
        Ok(currency_bytes) => {
            native_context
                .write_reference_argument(argument_offset + 1, make_string_value(&currency_bytes));
            Ok(PhpValue::Float(parsed_value))
        }
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Currency conversion to UTF-8 failed");
            Ok(PhpValue::Bool(false))
        }
    }
}

fn is_int_attribute(attribute_kind: i64) -> bool {
    (0..=19).contains(&attribute_kind) && attribute_kind != ROUNDING_INCREMENT_ATTRIBUTE
}

/// `NumberFormatter::getAttribute(int $attribute): int|float|false`
pub(crate) fn run_numfmt_get_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let attribute_kind = native_context.read_int_argument(argument_offset);
    let format_pointer = get_format_pointer(&intl_target);
    let mut attribute_value = PhpValue::Bool(false);
    if is_int_attribute(attribute_kind) {
        // SAFETY: the formatter is open.
        let int_value =
            unsafe { nphp_icu_sys::unum_getAttribute(format_pointer, attribute_kind as c_int) };
        if int_value == -1 {
            intl_target.set_error_code(U_UNSUPPORTED_ERROR);
        } else {
            attribute_value = PhpValue::Int(i64::from(int_value));
        }
    } else if attribute_kind == ROUNDING_INCREMENT_ATTRIBUTE {
        // SAFETY: the formatter is open.
        let float_value = unsafe {
            nphp_icu_sys::unum_getDoubleAttribute(format_pointer, attribute_kind as c_int)
        };
        if float_value == -1.0 {
            intl_target.set_error_code(U_UNSUPPORTED_ERROR);
        } else {
            attribute_value = PhpValue::Float(float_value);
        }
    } else {
        intl_target.set_error_code(U_UNSUPPORTED_ERROR);
    }
    if intl_target.check_status(native_context, "Error getting attribute value") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(attribute_value)
}

/// `NumberFormatter::setAttribute(int $attribute, int|float $value): bool`
pub(crate) fn run_numfmt_set_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let attribute_kind = native_context.read_int_argument(argument_offset);
    let new_value = native_context.read_argument(argument_offset + 1);
    let format_pointer = get_format_pointer(&intl_target);
    if is_int_attribute(attribute_kind) {
        let int_value = match new_value {
            PhpValue::Float(float_value) => convert_float_to_long(float_value),
            PhpValue::Int(int_value) => int_value,
            _ => 0,
        };
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::unum_setAttribute(
                format_pointer,
                attribute_kind as c_int,
                int_value as i32,
            )
        };
    } else if attribute_kind == ROUNDING_INCREMENT_ATTRIBUTE {
        let float_value = match new_value {
            PhpValue::Float(float_value) => float_value,
            PhpValue::Int(int_value) => int_value as f64,
            _ => 0.0,
        };
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::unum_setDoubleAttribute(
                format_pointer,
                attribute_kind as c_int,
                float_value,
            )
        };
    } else {
        intl_target.set_error_code(U_UNSUPPORTED_ERROR);
    }
    if intl_target.check_status(native_context, "Error setting attribute value") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// The ICU `int` of a PHP int argument (C's implicit truncation).
fn truncate_to_c_int(int_value: i64) -> c_int {
    int_value as c_int
}

/// `NumberFormatter::getTextAttribute(int $attribute): string|false`
pub(crate) fn run_numfmt_get_text_attribute(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let attribute_kind = truncate_to_c_int(native_context.read_int_argument(argument_offset));
    let format_pointer = get_format_pointer(&intl_target);
    let attribute_result = fill_uchar_buffer(64, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::unum_getTextAttribute(
                format_pointer,
                attribute_kind,
                result_buffer,
                result_capacity,
                error_code,
            )
        }
    });
    let Some(attribute_items) = store_result(
        native_context,
        &intl_target,
        attribute_result,
        "Error getting attribute value",
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    return_utf8_text(native_context, &intl_target, &attribute_items)
}

/// `NumberFormatter::setTextAttribute(int $attribute, string $value): bool`
pub(crate) fn run_numfmt_set_text_attribute(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let attribute_kind = truncate_to_c_int(native_context.read_int_argument(argument_offset));
    let value_text = native_context.read_string_argument(argument_offset + 1);
    let value_items = match convert_utf8_to_utf16(value_text.get_byte_slice()) {
        Ok(value_items) => value_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error converting attribute value to UTF-16");
            return Ok(PhpValue::Bool(false));
        }
    };
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the formatter is open; the value stays alive.
    unsafe {
        nphp_icu_sys::unum_setTextAttribute(
            format_pointer,
            attribute_kind,
            value_items.as_ptr(),
            get_icu_length(&value_items),
            &mut error_code,
        );
    }
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Error setting text attribute") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `NumberFormatter::getSymbol(int $symbol): string|false`
pub(crate) fn run_numfmt_get_symbol(native_context: &mut dyn NativeContext) -> NativeResult {
    let (object_handle, argument_offset) = read_target_object(native_context);
    reset_global_error(native_context);
    let symbol_kind = native_context.read_int_argument(argument_offset);
    if !(0..FORMAT_SYMBOL_COUNT).contains(&symbol_kind) {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "invalid symbol value",
        );
        return Ok(PhpValue::Bool(false));
    }
    drop(object_handle);
    let (intl_target, _) = fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let format_pointer = get_format_pointer(&intl_target);
    let symbol_result = fill_uchar_buffer(4, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open; the symbol is in range.
        unsafe {
            nphp_icu_sys::unum_getSymbol(
                format_pointer,
                symbol_kind as c_int,
                result_buffer,
                result_capacity,
                error_code,
            )
        }
    });
    let Some(symbol_items) = store_result(
        native_context,
        &intl_target,
        symbol_result,
        "Error getting symbol value",
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    return_utf8_text(native_context, &intl_target, &symbol_items)
}

/// `NumberFormatter::setSymbol(int $symbol, string $value): bool`
pub(crate) fn run_numfmt_set_symbol(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, argument_offset) = read_target_object(native_context);
    reset_global_error(native_context);
    let symbol_kind = native_context.read_int_argument(argument_offset);
    if !(0..FORMAT_SYMBOL_COUNT).contains(&symbol_kind) {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "invalid symbol value",
        );
        return Ok(PhpValue::Bool(false));
    }
    let (intl_target, _) = fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let value_text = native_context.read_string_argument(argument_offset + 1);
    let value_items = match convert_utf8_to_utf16(value_text.get_byte_slice()) {
        Ok(value_items) => value_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error converting symbol value to UTF-16");
            return Ok(PhpValue::Bool(false));
        }
    };
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the formatter is open; the symbol is in range.
    unsafe {
        nphp_icu_sys::unum_setSymbol(
            format_pointer,
            symbol_kind as c_int,
            value_items.as_ptr(),
            get_icu_length(&value_items),
            &mut error_code,
        );
    }
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Error setting symbol value") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `NumberFormatter::getPattern(): string|false`
pub(crate) fn run_numfmt_get_pattern(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let format_pointer = get_format_pointer(&intl_target);
    let pattern_result = fill_uchar_buffer(64, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::unum_toPattern(
                format_pointer,
                0,
                result_buffer,
                result_capacity,
                error_code,
            )
        }
    });
    let Some(pattern_items) = store_result(
        native_context,
        &intl_target,
        pattern_result,
        "Error getting formatter pattern",
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    return_utf8_text(native_context, &intl_target, &pattern_items)
}

/// `NumberFormatter::setPattern(string $pattern): bool`
pub(crate) fn run_numfmt_set_pattern(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let pattern_text = native_context.read_string_argument(argument_offset);
    let pattern_items = match convert_utf8_to_utf16(pattern_text.get_byte_slice()) {
        Ok(pattern_items) => pattern_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error converting pattern to UTF-16");
            return Ok(PhpValue::Bool(false));
        }
    };
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    let mut parse_error = UParseError::default();
    // SAFETY: the formatter is open; the pattern stays alive.
    unsafe {
        nphp_icu_sys::unum_applyPattern(
            format_pointer,
            0,
            pattern_items.as_ptr(),
            get_icu_length(&pattern_items),
            &mut parse_error,
            &mut error_code,
        );
    }
    intl_target.set_error_code(error_code);
    if is_icu_failure(error_code) {
        intl_target.set_both_custom_message(
            native_context,
            &format!(
                "Error setting pattern value at line {}, offset {}",
                parse_error.line, parse_error.offset
            ),
        );
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `NumberFormatter::getLocale(int $type = ULOC_ACTUAL_LOCALE): string|false`
pub(crate) fn run_numfmt_get_locale(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<NumberFormatterState>(native_context)?;
    let locale_type = truncate_to_c_int(native_context.read_int_argument(argument_offset));
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the formatter is open.
    let locale_pointer =
        unsafe { nphp_icu_sys::unum_getLocaleByType(format_pointer, locale_type, &mut error_code) };
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Error getting locale") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_string_value(&read_c_text(locale_pointer)))
}

/// `NumberFormatter::getErrorCode(): int`
pub(crate) fn run_numfmt_get_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let error_code = FormatterTarget::find_target(&object_handle)
        .map(|intl_target| intl_target.get_error_code())
        .unwrap_or(0);
    Ok(PhpValue::Int(i64::from(error_code)))
}

/// `NumberFormatter::getErrorMessage(): string`
pub(crate) fn run_numfmt_get_error_message(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let error_message = FormatterTarget::find_target(&object_handle)
        .map(|intl_target| intl_target.borrow_state().object_error.get_error_message())
        .unwrap_or_default();
    Ok(make_string_value(error_message.as_bytes()))
}
