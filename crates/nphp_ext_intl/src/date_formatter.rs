//! `IntlDateFormatter` and the `datefmt_*()` functions, ported from
//! php-src's `ext/intl/dateformat` on ICU's `udat` and `ucal` APIs.
//!
//! Time zones are ICU zone IDs (strings, or `DateTimeZone` objects turned
//! into one as php-src's `timezone_convert_datetimezone()` does);
//! `IntlTimeZone` and `IntlCalendar` objects don't exist yet, so
//! `getTimeZone()` and `getCalendarObject()` aren't available.

use std::ffi::{CString, c_int};

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle,
    PhpArray, PhpValue, make_string_value,
};
use nphp_icu_sys::{U_ZERO_ERROR, UCalendar, UDate, UDateFormat, UErrorCode, is_icu_failure};

use crate::icu_text::{
    U_ILLEGAL_ARGUMENT_ERROR, convert_utf8_to_utf16, convert_utf16_to_utf8, fill_uchar_buffer,
    get_icu_length, make_c_text, read_c_text,
};
use crate::intl_error::{
    IntlError, reset_global_error, run_in_constructor_mode, set_global_custom_message,
    set_global_error, set_global_error_code,
};
use crate::intl_object::{
    IntlObjectState, IntlPayload, IntlTarget, fetch_constructed_target, make_construct_target,
    read_target_object,
};
use crate::locale_function::{
    INTL_MAX_LOCALE_LEN, canonicalize_locale, describe_locale_too_long, get_default_locale,
    is_bogus_locale,
};
use crate::number_formatter::convert_utf16_offset;

/// The data of an `IntlDateFormatter`.
pub(crate) struct DateFormatterState {
    format_pointer: *mut UDateFormat,
    object_error: IntlError,
    date_type: i64,
    time_type: i64,
    calendar_type: i64,
    requested_locale: Vec<u8>,
}

impl Default for DateFormatterState {
    fn default() -> Self {
        DateFormatterState {
            format_pointer: std::ptr::null_mut(),
            object_error: IntlError::default(),
            date_type: 0,
            time_type: 0,
            calendar_type: 0,
            requested_locale: Vec::new(),
        }
    }
}

impl Drop for DateFormatterState {
    fn drop(&mut self) {
        if !self.format_pointer.is_null() {
            // SAFETY: opened by udat_open or udat_clone, closed once.
            unsafe { nphp_icu_sys::udat_close(self.format_pointer) };
        }
    }
}

impl IntlObjectState for DateFormatterState {
    const UNCONSTRUCTED_TEXT: &'static str = "Found unconstructed IntlDateFormatter";

    fn is_constructed(&self) -> bool {
        !self.format_pointer.is_null()
    }

    fn get_object_error(&mut self) -> &mut IntlError {
        &mut self.object_error
    }

    fn clone_state(&self) -> Result<Self, String> {
        if self.format_pointer.is_null() {
            return Err("Cannot clone uninitialized IntlDateFormatter".to_string());
        }
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the formatter is open.
        let cloned_pointer =
            unsafe { nphp_icu_sys::udat_clone(self.format_pointer, &mut error_code) };
        if is_icu_failure(error_code) || cloned_pointer.is_null() {
            if !cloned_pointer.is_null() {
                // SAFETY: just cloned.
                unsafe { nphp_icu_sys::udat_close(cloned_pointer) };
            }
            return Err("Failed to clone IntlDateFormatter".to_string());
        }
        Ok(DateFormatterState {
            format_pointer: cloned_pointer,
            object_error: IntlError::default(),
            date_type: self.date_type,
            time_type: self.time_type,
            calendar_type: self.calendar_type,
            requested_locale: self.requested_locale.clone(),
        })
    }
}

pub(crate) fn create_date_formatter_payload() -> std::rc::Rc<dyn nphp_ext_api::ObjectPayload> {
    IntlPayload::<DateFormatterState>::create_payload()
}

type DateFormatterTarget = IntlTarget<DateFormatterState>;

const UDAT_PATTERN: i64 = -2;
const UCAL_TRADITIONAL: i64 = 0;
const UCAL_GREGORIAN: i64 = 1;
const MILLIS_PER_SECOND: f64 = 1000.0;

/// `INTL_UDATE_FMT_OK()`.
fn is_valid_style(format_style: i64) -> bool {
    matches!(format_style, -2..=3 | 128..=131)
}

/// An owned `UCalendar`.
struct OwnedCalendar(*mut UCalendar);

impl Drop for OwnedCalendar {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: opened by ucal_open or ucal_clone, closed once.
            unsafe { nphp_icu_sys::ucal_close(self.0) };
        }
    }
}

/// An owned `UDateFormat` (for `formatObject()`).
struct OwnedDateFormat(*mut UDateFormat);

impl Drop for OwnedDateFormat {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: opened by udat_open, closed once.
            unsafe { nphp_icu_sys::udat_close(self.0) };
        }
    }
}

/// Opens a calendar of the locale (the locale's own kind for
/// `TRADITIONAL`, else Gregorian) in a time zone.
fn open_calendar(
    calendar_type: i64,
    locale_text: &CString,
    zone_items: &[u16],
) -> Result<OwnedCalendar, UErrorCode> {
    nphp_icu_sys::load_icu_data();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the zone and locale stay alive for the call.
    let calendar_pointer = unsafe {
        nphp_icu_sys::ucal_open(
            zone_items.as_ptr(),
            get_icu_length(zone_items),
            locale_text.as_ptr(),
            if calendar_type == UCAL_TRADITIONAL {
                0
            } else {
                1
            },
            &mut error_code,
        )
    };
    let owned_calendar = OwnedCalendar(calendar_pointer);
    if is_icu_failure(error_code) || calendar_pointer.is_null() {
        return Err(if is_icu_failure(error_code) {
            error_code
        } else {
            crate::icu_text::U_MEMORY_ALLOCATION_ERROR
        });
    }
    Ok(owned_calendar)
}

/// What a time zone argument gave: a zone ID, or why there is none.
enum ZoneOutcome {
    Found(Vec<u16>),
    /// php-src's `intl_errors_set(outside_error, ...)`.
    Failed(UErrorCode, String),
}

/// Throws php-src's `timezone_throw_exception_with_call_location()`.
fn create_zone_exception(native_context: &mut dyn NativeContext, error_text: &str) -> NativeError {
    NativeError::create_throw(
        "IntlException",
        format!("{}(): {error_text}", native_context.get_function_name()),
    )
}

/// Whether ICU knows the zone (php-src compares with
/// `TimeZone::getUnknown()`).
fn is_known_zone(zone_items: &[u16]) -> bool {
    nphp_icu_sys::load_icu_data();
    let mut canonical_items = [0u16; 128];
    let mut is_system_id = 0;
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the buffer holds 128 units.
    let canonical_length = unsafe {
        nphp_icu_sys::ucal_getCanonicalTimeZoneID(
            zone_items.as_ptr(),
            get_icu_length(zone_items),
            canonical_items.as_mut_ptr(),
            128,
            &mut is_system_id,
            &mut error_code,
        )
    };
    if is_icu_failure(error_code) {
        return false;
    }
    let canonical_end = (canonical_length.max(0) as usize).min(128);
    let unknown_items: Vec<u16> = "Etc/Unknown".encode_utf16().collect();
    canonical_items[..canonical_end] != unknown_items[..]
}

/// A zone ID from a string (php-src's `TimeZone::createTimeZone()` path).
fn resolve_zone_text(
    native_context: &mut dyn NativeContext,
    zone_bytes: &[u8],
) -> Result<Vec<u16>, NativeError> {
    let Ok(zone_items) = convert_utf8_to_utf16(zone_bytes) else {
        return Err(create_zone_exception(
            native_context,
            "Time zone identifier given is not a valid UTF-8 string",
        ));
    };
    if !is_known_zone(&zone_items) {
        return Err(create_zone_exception(
            native_context,
            &format!(
                "No such time zone: \"{}\"",
                String::from_utf8_lossy(zone_bytes)
            ),
        ));
    }
    Ok(zone_items)
}

/// The ICU ID of an ext/date zone name (php-src's
/// `timezone_convert_datetimezone()`): an offset becomes `GMT+hh:mm`.
fn convert_date_zone_name(zone_name: &[u8], offset_seconds: Option<i64>) -> ZoneOutcome {
    let zone_id = match offset_seconds {
        Some(offset_seconds) => {
            let offset_minutes = offset_seconds / 60;
            let offset_hours = offset_minutes / 60;
            let minute_part = (offset_minutes - offset_hours * 60).abs();
            if offset_minutes <= -24 * 60 || offset_minutes >= 24 * 60 {
                return ZoneOutcome::Failed(
                    U_ILLEGAL_ARGUMENT_ERROR,
                    "object has an time zone offset that's too large".to_string(),
                );
            }
            format!("GMT{offset_hours:+03}:{minute_part:02}").into_bytes()
        }
        None => zone_name.to_vec(),
    };
    let zone_items: Vec<u16> = zone_id
        .iter()
        .map(|zone_byte| u16::from(*zone_byte))
        .collect();
    if !is_known_zone(&zone_items) {
        return ZoneOutcome::Failed(
            U_ILLEGAL_ARGUMENT_ERROR,
            format!(
                "time zone id '{}' extracted from ext/date DateTimeZone not recognized",
                String::from_utf8_lossy(&zone_id)
            ),
        );
    }
    ZoneOutcome::Found(zone_items)
}

/// The offset in seconds an ext/date zone name like `+05:30` gives;
/// `None` for a named zone.
fn parse_offset_name(zone_name: &[u8]) -> Option<i64> {
    let (sign_value, offset_text) = match zone_name.first() {
        Some(b'+') => (1, &zone_name[1..]),
        Some(b'-') => (-1, &zone_name[1..]),
        _ => return None,
    };
    let offset_text = std::str::from_utf8(offset_text).ok()?;
    let mut offset_seconds = 0;
    for (part_index, offset_part) in offset_text.split(':').enumerate() {
        let part_value: i64 = offset_part.parse().ok()?;
        offset_seconds += part_value * [3600, 60, 1].get(part_index)?;
    }
    Some(sign_value * offset_seconds)
}

/// The zone of a `DateTimeZone` object.
fn convert_date_zone_object(
    native_context: &mut dyn NativeContext,
    zone_object: &ObjectHandle,
) -> Result<ZoneOutcome, NativeError> {
    let zone_name = native_context.call_method(zone_object, "getName", Vec::new())?;
    let zone_name = native_context.convert_to_string(&zone_name)?;
    let zone_bytes = zone_name.get_byte_slice();
    Ok(convert_date_zone_name(
        zone_bytes,
        parse_offset_name(zone_bytes),
    ))
}

/// php-src's `timezone_process_timezone_argument()`.
fn process_zone_argument(
    native_context: &mut dyn NativeContext,
    zone_value: &PhpValue,
) -> Result<ZoneOutcome, NativeError> {
    match zone_value {
        PhpValue::Null => {
            let default_zone = native_context
                .call_value(&make_string_value(b"date_default_timezone_get"), Vec::new())?;
            let default_zone = native_context.convert_to_string(&default_zone)?;
            Ok(ZoneOutcome::Found(resolve_zone_text(
                native_context,
                default_zone.get_byte_slice(),
            )?))
        }
        PhpValue::Object(zone_object)
            if native_context.is_instance_of(zone_object, "DateTimeZone") =>
        {
            convert_date_zone_object(native_context, zone_object)
        }
        PhpValue::Object(zone_object) => {
            let zone_text =
                native_context.convert_to_string(&PhpValue::Object(zone_object.clone()))?;
            Ok(ZoneOutcome::Found(resolve_zone_text(
                native_context,
                zone_text.get_byte_slice(),
            )?))
        }
        other_value => {
            let zone_text = native_context.convert_to_string(other_value)?;
            Ok(ZoneOutcome::Found(resolve_zone_text(
                native_context,
                zone_text.get_byte_slice(),
            )?))
        }
    }
}

/// `datefmt_create(?string $locale, int $dateType = IntlDateFormatter::FULL, ...): ?IntlDateFormatter`
pub(crate) fn run_datefmt_create(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_date_formatter(native_context, false)
}

/// `IntlDateFormatter::__construct(...)`
pub(crate) fn run_date_formatter_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    run_in_constructor_mode(native_context, |native_context| {
        construct_date_formatter(native_context, true)
    })
}

fn construct_date_formatter(
    native_context: &mut dyn NativeContext,
    is_constructor: bool,
) -> NativeResult {
    reset_global_error(native_context);
    let intl_target = make_construct_target::<DateFormatterState>(
        native_context,
        "IntlDateFormatter",
        is_constructor,
    )?;
    let is_filled = fill_date_formatter(native_context, &intl_target)?;
    if is_constructor || !is_filled {
        return Ok(PhpValue::Null);
    }
    Ok(PhpValue::Object(intl_target.object_handle))
}

/// `datefmt_ctor()`: false when it failed (the errors are set).
fn fill_date_formatter(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
) -> Result<bool, NativeError> {
    let locale_argument = native_context.read_optional_string_argument(0);
    let date_type = native_context.read_int_argument(1);
    let time_type = native_context.read_int_argument(2);
    let zone_value = native_context.read_argument(3);
    let calendar_value = native_context.read_argument(4);
    let pattern_text = native_context.read_optional_string_argument(5);
    intl_target.borrow_state().object_error.reset_error();
    if intl_target.borrow_state().is_constructed() {
        intl_target.set_both_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "cannot call constructor twice",
        );
        return Ok(false);
    }
    if !is_valid_style(date_type) {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "invalid date format style",
        );
        return Ok(false);
    }
    if !is_valid_style(time_type) {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "invalid time format style",
        );
        return Ok(false);
    }
    if date_type == UDAT_PATTERN && time_type != UDAT_PATTERN {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "datefmt_create: time format must be IntlDateFormatter::PATTERN if date format is IntlDateFormatter::PATTERN",
        );
        return Ok(false);
    }
    let locale_bytes = locale_argument
        .as_ref()
        .map(|locale_text| locale_text.get_byte_slice().to_vec())
        .unwrap_or_default();
    if locale_bytes.len() > INTL_MAX_LOCALE_LEN {
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            &describe_locale_too_long(),
        );
        return Ok(false);
    }
    let given_length = locale_bytes.len();
    let locale_bytes = if locale_bytes.is_empty() {
        get_default_locale(native_context)
    } else {
        locale_bytes
    };
    let locale_text = make_c_text(&locale_bytes);
    let final_locale = canonicalize_locale(locale_text.as_bytes())
        .map(|canonical_bytes| make_c_text(&canonical_bytes))
        .unwrap_or_else(|| locale_text.clone());
    nphp_icu_sys::load_icu_data();
    // SAFETY: the locale is a valid C string.
    let language_code =
        read_c_text(unsafe { nphp_icu_sys::uloc_getISO3Language(final_locale.as_ptr()) });
    if is_bogus_locale(final_locale.as_bytes())
        || (given_length == 1 && locale_text.as_bytes().first() != Some(&b'C'))
        || (given_length > 1 && language_code.is_empty())
    {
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
    let calendar_type = match calendar_value {
        PhpValue::Null => UCAL_GREGORIAN,
        PhpValue::Int(calendar_type)
            if calendar_type == UCAL_TRADITIONAL || calendar_type == UCAL_GREGORIAN =>
        {
            calendar_type
        }
        _ => {
            intl_target.set_both_error(
                native_context,
                U_ILLEGAL_ARGUMENT_ERROR,
                "Invalid value for calendar type; it must be one of IntlDateFormatter::TRADITIONAL (locale's default calendar) or IntlDateFormatter::GREGORIAN. Alternatively, it can be an IntlCalendar object",
            );
            return Ok(false);
        }
    };
    let zone_items = match process_zone_argument(native_context, &zone_value)? {
        ZoneOutcome::Found(zone_items) => zone_items,
        ZoneOutcome::Failed(error_code, error_text) => {
            intl_target.set_both_error(native_context, error_code, &error_text);
            return Ok(false);
        }
    };
    let calendar_handle = match open_calendar(calendar_type, &final_locale, &zone_items) {
        Ok(calendar_handle) => calendar_handle,
        Err(_) => {
            intl_target.set_both_error(
                native_context,
                U_ILLEGAL_ARGUMENT_ERROR,
                "Failure instantiating calendar",
            );
            return Ok(false);
        }
    };
    let mut pattern_items = None;
    if let Some(pattern_text) = &pattern_text
        && !pattern_text.is_empty()
    {
        match convert_utf8_to_utf16(pattern_text.get_byte_slice()) {
            Ok(converted_items) => pattern_items = Some(converted_items),
            Err(error_code) => {
                intl_target.set_error_code(error_code);
                set_global_error(
                    native_context,
                    error_code,
                    "error converting pattern to UTF-16",
                );
                return Ok(false);
            }
        }
    }
    let (pattern_pointer, pattern_length) = match &pattern_items {
        Some(pattern_items) => (pattern_items.as_ptr(), get_icu_length(pattern_items)),
        None => (std::ptr::null(), 0),
    };
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the locale and pattern stay alive for the call.
    let format_pointer = unsafe {
        nphp_icu_sys::udat_open(
            time_type as c_int,
            date_type as c_int,
            final_locale.as_ptr(),
            std::ptr::null(),
            0,
            pattern_pointer,
            pattern_length,
            &mut error_code,
        )
    };
    if !format_pointer.is_null() && !is_icu_failure(error_code) {
        if pattern_items.is_some() {
            // SAFETY: the formatter is open; the pattern stays alive.
            unsafe {
                nphp_icu_sys::udat_applyPattern(format_pointer, 1, pattern_pointer, pattern_length)
            };
        }
        // SAFETY: the formatter and the calendar are open; the formatter
        // copies the calendar.
        unsafe { nphp_icu_sys::udat_setCalendar(format_pointer, calendar_handle.0) };
    }
    {
        let mut formatter_state = intl_target.borrow_state();
        formatter_state.format_pointer = format_pointer;
        formatter_state.object_error.error_code = error_code;
    }
    if is_icu_failure(error_code) || format_pointer.is_null() {
        set_global_error(native_context, error_code, "date formatter creation failed");
        return Ok(false);
    }
    let mut formatter_state = intl_target.borrow_state();
    formatter_state.date_type = date_type;
    formatter_state.time_type = time_type;
    formatter_state.calendar_type = calendar_type;
    formatter_state.requested_locale = final_locale.as_bytes().to_vec();
    Ok(true)
}

fn get_format_pointer(intl_target: &DateFormatterTarget) -> *mut UDateFormat {
    intl_target.borrow_state().format_pointer
}

/// `INTL_METHOD_RETVAL_UTF8`.
fn return_utf8_text(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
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

/// `udat_format()` of an instant.
fn format_instant(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
    date_value: UDate,
) -> NativeResult {
    let format_pointer = get_format_pointer(intl_target);
    let format_result = fill_uchar_buffer(64, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::udat_format(
                format_pointer,
                date_value,
                result_buffer,
                result_capacity,
                std::ptr::null_mut(),
                error_code,
            )
        }
    });
    match format_result {
        Ok(formatted_items) => {
            set_global_error_code(native_context, U_ZERO_ERROR);
            return_utf8_text(native_context, intl_target, &formatted_items)
        }
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Date formatting failed");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// The parts of a `DateTimeInterface` object: milliseconds and zone.
fn decompose_date_time(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
) -> Result<(f64, ZoneOutcome), NativeError> {
    let timestamp_value = native_context.call_method(date_object, "getTimestamp", Vec::new())?;
    let PhpValue::Int(timestamp_value) = timestamp_value else {
        return Ok((
            f64::NAN,
            ZoneOutcome::Failed(
                5,
                format!(
                    "{}::getTimestamp() did not return an int",
                    date_object.get_display_class_name()
                ),
            ),
        ));
    };
    let microsecond_text =
        native_context.call_method(date_object, "format", vec![make_string_value(b"u")])?;
    let microsecond_value = native_context.convert_to_int(&microsecond_text);
    let date_millis =
        MILLIS_PER_SECOND * timestamp_value as f64 + (microsecond_value / 1000) as f64;
    let zone_object = native_context.call_method(date_object, "getTimezone", Vec::new())?;
    let zone_outcome = match zone_object {
        PhpValue::Object(zone_object) => {
            let zone_name = native_context.call_method(&zone_object, "getName", Vec::new())?;
            let zone_name = native_context.convert_to_string(&zone_name)?;
            let zone_bytes = zone_name.get_byte_slice();
            let offset_seconds = match parse_offset_name(zone_bytes) {
                Some(_) => {
                    let offset_value =
                        native_context.call_method(date_object, "getOffset", Vec::new())?;
                    Some(native_context.convert_to_int(&offset_value))
                }
                None => None,
            };
            match convert_date_zone_name(zone_bytes, offset_seconds) {
                ZoneOutcome::Found(zone_items) => ZoneOutcome::Found(zone_items),
                ZoneOutcome::Failed(..) => ZoneOutcome::Failed(
                    U_ILLEGAL_ARGUMENT_ERROR,
                    "could not convert DateTime's time zone".to_string(),
                ),
            }
        }
        _ => ZoneOutcome::Found("GMT".encode_utf16().collect()),
    };
    Ok((date_millis, zone_outcome))
}

/// `intl_zval_to_millis()`: the instant, or the error to set.
fn convert_to_millis(
    native_context: &mut dyn NativeContext,
    date_value: &PhpValue,
) -> Result<Result<f64, (UErrorCode, String)>, NativeError> {
    Ok(match date_value.resolve_reference() {
        PhpValue::Int(int_value) => Ok(MILLIS_PER_SECOND * int_value as f64),
        PhpValue::Float(float_value) => Ok(MILLIS_PER_SECOND * float_value),
        PhpValue::String(string_value) => {
            match nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(
                string_value.get_byte_slice(),
                true,
            )
            .map(|numeric_parse| numeric_parse.numeric_value)
            {
                Some(nphp_ext_api::nphp_runtime::numeric_string::NumericValue::Int(int_value)) => {
                    Ok(MILLIS_PER_SECOND * int_value as f64)
                }
                Some(nphp_ext_api::nphp_runtime::numeric_string::NumericValue::Float(
                    float_value,
                )) => Ok(MILLIS_PER_SECOND * float_value),
                None => Err((
                    U_ILLEGAL_ARGUMENT_ERROR,
                    format!(
                        "string '{}' is not numeric, which would be required for it to be a valid date",
                        String::from_utf8_lossy(string_value.get_byte_slice())
                    ),
                )),
            }
        }
        PhpValue::Object(date_object)
            if native_context.is_instance_of(&date_object, "DateTimeInterface") =>
        {
            match decompose_date_time(native_context, &date_object)?.0 {
                date_millis if date_millis.is_nan() => Err((
                    5,
                    format!(
                        "{}::getTimestamp() did not return an int",
                        date_object.get_display_class_name()
                    ),
                )),
                date_millis => Ok(date_millis),
            }
        }
        PhpValue::Object(_) => Err((
            U_ILLEGAL_ARGUMENT_ERROR,
            "invalid object type for date/time (only IntlCalendar and DateTimeInterface permitted)"
                .to_string(),
        )),
        _ => Err((
            U_ILLEGAL_ARGUMENT_ERROR,
            "invalid PHP type for date".to_string(),
        )),
    })
}

/// `IntlDateFormatter::format($datetime): string|false`
pub(crate) fn run_datefmt_format(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let date_value = native_context
        .read_argument(argument_offset)
        .resolve_reference();
    let date_millis = if let PhpValue::Array(field_array) = &date_value {
        if field_array.is_empty() {
            return Ok(PhpValue::Bool(false));
        }
        let date_millis = compute_array_instant(native_context, &intl_target, field_array);
        if intl_target.check_status(native_context, "date formatting failed") {
            return Ok(PhpValue::Bool(false));
        }
        date_millis
    } else {
        match convert_to_millis(native_context, &date_value)? {
            Ok(date_millis) => date_millis,
            Err((error_code, error_text)) => {
                intl_target.set_both_error(native_context, error_code, &error_text);
                return Ok(PhpValue::Bool(false));
            }
        }
    };
    format_instant(native_context, &intl_target, date_millis)
}

/// `internal_get_timestamp()`: the instant of a `localtime()`-style array.
fn compute_array_instant(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
    field_array: &PhpArray,
) -> f64 {
    let read_field = |native_context: &mut dyn NativeContext, field_name: &str| -> i32 {
        if intl_target.borrow_state().object_error.is_failure() {
            return 0;
        }
        let Some(field_value) = field_array.get_value(&ArrayKey::from(field_name)) else {
            return 0;
        };
        match field_value.resolve_reference() {
            PhpValue::Int(int_value) if i32::try_from(int_value).is_ok() => int_value as i32,
            PhpValue::Int(int_value) => {
                intl_target.set_both_error(
                    native_context,
                    U_ILLEGAL_ARGUMENT_ERROR,
                    &format!("value {int_value} is out of bounds for a 32-bit integer in key '{field_name}'"),
                );
                0
            }
            _ => {
                intl_target.set_both_error(
                    native_context,
                    U_ILLEGAL_ARGUMENT_ERROR,
                    &format!(
                        "parameter array contains a non-integer element for key '{field_name}'"
                    ),
                );
                0
            }
        }
    };
    let year_value = read_field(native_context, "tm_year").wrapping_add(1900);
    let month_value = read_field(native_context, "tm_mon");
    let hour_value = read_field(native_context, "tm_hour");
    let minute_value = read_field(native_context, "tm_min");
    let second_value = read_field(native_context, "tm_sec");
    let day_value = read_field(native_context, "tm_mday");
    let error_code = intl_target.get_error_code();
    if error_code != U_ZERO_ERROR {
        intl_target.set_both_error(native_context, error_code, "error cloning calendar");
        return 0.0;
    }
    let format_pointer = get_format_pointer(intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the formatter is open; its calendar is cloned.
    let calendar_handle = OwnedCalendar(unsafe {
        nphp_icu_sys::ucal_clone(
            nphp_icu_sys::udat_getCalendar(format_pointer),
            &mut error_code,
        )
    });
    if error_code != U_ZERO_ERROR || calendar_handle.0.is_null() {
        intl_target.set_both_error(native_context, error_code, "error cloning calendar");
        return 0.0;
    }
    // SAFETY: the calendar is open.
    let date_millis = unsafe {
        nphp_icu_sys::ucal_setDateTime(
            calendar_handle.0,
            year_value,
            month_value,
            day_value,
            hour_value,
            minute_value,
            second_value,
            &mut error_code,
        );
        nphp_icu_sys::ucal_getMillis(calendar_handle.0, &mut error_code)
    };
    intl_target.set_error_code(error_code);
    date_millis
}

/// `IntlDateFormatter::formatObject($datetime, $format = null, ?string $locale = null): string|false`
pub(crate) fn run_datefmt_format_object(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let date_value = native_context.read_argument(0).resolve_reference();
    let PhpValue::Object(date_object) = date_value else {
        let type_name = describe_value_type(&date_value);
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "datetime",
            &format!("must be of type object, {type_name} given"),
        ));
    };
    let format_value = native_context.read_argument(1).resolve_reference();
    let locale_bytes = match native_context.read_optional_string_argument(2) {
        Some(locale_text) => locale_text.get_byte_slice().to_vec(),
        None => get_default_locale(native_context),
    };
    const DEFAULT_STYLE: i64 = 2;
    let mut date_style = DEFAULT_STYLE;
    let mut time_style = DEFAULT_STYLE;
    let mut pattern_items = None;
    let is_valid_object_style = |style_value: &PhpValue| matches!(style_value, PhpValue::Int(style_value) if matches!(*style_value, -1..=3 | 128..=131));
    match &format_value {
        PhpValue::Null => {}
        PhpValue::Array(style_array) => {
            if style_array.get_length() != 2 {
                set_global_error(
                    native_context,
                    U_ILLEGAL_ARGUMENT_ERROR,
                    "bad format; if array, it must have two elements",
                );
                return Ok(PhpValue::Bool(false));
            }
            for (style_index, (_, style_value)) in style_array.iterate_entry_items().enumerate() {
                let style_value = style_value.resolve_reference();
                if !is_valid_object_style(&style_value) {
                    set_global_error(
                        native_context,
                        U_ILLEGAL_ARGUMENT_ERROR,
                        if style_index == 0 {
                            "bad format; the date format (first element of the array) is not valid"
                        } else {
                            "bad format; the time format (second element of the array) is not valid"
                        },
                    );
                    return Ok(PhpValue::Bool(false));
                }
                let PhpValue::Int(style_value) = style_value else {
                    continue;
                };
                if style_index == 0 {
                    date_style = style_value;
                } else {
                    time_style = style_value;
                }
            }
        }
        PhpValue::Int(style_value) => {
            if !is_valid_object_style(&format_value) {
                set_global_error(
                    native_context,
                    U_ILLEGAL_ARGUMENT_ERROR,
                    "the date/time format type is invalid",
                );
                return Ok(PhpValue::Bool(false));
            }
            date_style = *style_value;
            time_style = *style_value;
        }
        other_value => {
            let pattern_text = native_context.convert_to_string(other_value)?;
            if pattern_text.is_empty() {
                set_global_error(
                    native_context,
                    U_ILLEGAL_ARGUMENT_ERROR,
                    "the format is empty",
                );
                return Ok(PhpValue::Bool(false));
            }
            pattern_items = Some(
                String::from_utf8_lossy(pattern_text.get_byte_slice())
                    .encode_utf16()
                    .collect::<Vec<u16>>(),
            );
        }
    }
    if time_style != -1 {
        time_style &= !128;
    }
    if !native_context.is_instance_of(&date_object, "DateTimeInterface") {
        set_global_error(
            native_context,
            U_ZERO_ERROR,
            "the passed object must be an instance of either IntlCalendar or DateTimeInterface",
        );
        return Ok(PhpValue::Bool(false));
    }
    let (date_millis, zone_outcome) = decompose_date_time(native_context, &date_object)?;
    let zone_items = match zone_outcome {
        ZoneOutcome::Found(zone_items) if !date_millis.is_nan() => zone_items,
        _ => return Ok(PhpValue::Bool(false)),
    };
    let locale_text = make_c_text(&locale_bytes);
    if is_bogus_locale(locale_text.as_bytes()) {
        // php-src crashes in ICU here; nphp fails instead.
        set_global_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            "could not create GregorianCalendar",
        );
        return Ok(PhpValue::Bool(false));
    }
    let calendar_handle = match open_calendar(UCAL_GREGORIAN, &locale_text, &zone_items) {
        Ok(calendar_handle) => calendar_handle,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "could not create GregorianCalendar",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let mut error_code = U_ZERO_ERROR;
    let format_handle = match &pattern_items {
        Some(pattern_items) => {
            // SAFETY: the locale and pattern stay alive for the call.
            let format_handle = OwnedDateFormat(unsafe {
                nphp_icu_sys::udat_open(
                    UDAT_PATTERN as c_int,
                    UDAT_PATTERN as c_int,
                    locale_text.as_ptr(),
                    std::ptr::null(),
                    0,
                    pattern_items.as_ptr(),
                    get_icu_length(pattern_items),
                    &mut error_code,
                )
            });
            if is_icu_failure(error_code) || format_handle.0.is_null() {
                set_global_error(
                    native_context,
                    error_code,
                    "could not create SimpleDateFormat",
                );
                return Ok(PhpValue::Bool(false));
            }
            format_handle
        }
        None => {
            // SAFETY: the locale stays alive for the call.
            let format_handle = OwnedDateFormat(unsafe {
                nphp_icu_sys::udat_open(
                    time_style as c_int,
                    date_style as c_int,
                    locale_text.as_ptr(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    &mut error_code,
                )
            });
            if format_handle.0.is_null() {
                set_global_error(native_context, U_ZERO_ERROR, "could not create DateFormat");
                return Ok(PhpValue::Bool(false));
            }
            format_handle
        }
    };
    // SAFETY: the formatter and calendar are open; the formatter copies it.
    unsafe { nphp_icu_sys::udat_setCalendar(format_handle.0, calendar_handle.0) };
    let format_result = fill_uchar_buffer(64, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::udat_format(
                format_handle.0,
                date_millis,
                result_buffer,
                result_capacity,
                std::ptr::null_mut(),
                error_code,
            )
        }
    });
    match format_result.and_then(|formatted_items| convert_utf16_to_utf8(&formatted_items)) {
        Ok(formatted_bytes) => Ok(make_string_value(&formatted_bytes)),
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "error converting result to UTF-8",
            );
            Ok(PhpValue::Bool(false))
        }
    }
}

fn describe_value_type(php_value: &PhpValue) -> String {
    match php_value {
        PhpValue::Null => "null".to_string(),
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        PhpValue::Int(_) => "int".to_string(),
        PhpValue::Float(_) => "float".to_string(),
        PhpValue::String(_) => "string".to_string(),
        PhpValue::Array(_) => "array".to_string(),
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        _ => "mixed".to_string(),
    }
}

/// The parse position argument: `None` when not passed, `Err` with the
/// return value when it is out of range.
fn read_parse_position(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    text_length: usize,
) -> Result<Option<i32>, PhpValue> {
    if !native_context.is_argument_passed(parameter_index) {
        return Ok(None);
    }
    let position_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    let long_position = native_context.convert_to_int(&position_value);
    if i32::try_from(long_position).is_err() {
        set_global_error_code(native_context, U_ILLEGAL_ARGUMENT_ERROR);
        set_global_custom_message(native_context, "String index is out of valid range.");
        return Err(PhpValue::Bool(false));
    }
    let parse_position = long_position as i32;
    if parse_position < 0 || parse_position as usize > text_length {
        return Err(PhpValue::Bool(false));
    }
    Ok(Some(parse_position))
}

/// The text to parse in UTF-16 with the position converted; `Err` with
/// the return value on failure.
fn prepare_parse_text(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
    text_bytes: &[u8],
    parse_position: &mut Option<i32>,
) -> Result<Vec<u16>, PhpValue> {
    let text_items = match convert_utf8_to_utf16(text_bytes) {
        Ok(text_items) => text_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error converting timezone to UTF-16");
            return Err(PhpValue::Bool(false));
        }
    };
    if let Some(byte_position) = *parse_position
        && byte_position >= 0
        && byte_position as usize <= text_bytes.len()
    {
        match convert_utf8_to_utf16(&text_bytes[..byte_position as usize]) {
            Ok(prefix_items) => *parse_position = Some(prefix_items.len() as i32),
            Err(error_code) => {
                intl_target.set_error_code(error_code);
                intl_target.check_status(native_context, "Invalid UTF-8 offset");
                return Err(PhpValue::Bool(false));
            }
        }
    }
    Ok(text_items)
}

/// `IntlDateFormatter::parse(string $string, &$offset = null): int|float|false`
pub(crate) fn run_datefmt_parse(native_context: &mut dyn NativeContext) -> NativeResult {
    parse_to_timestamp(native_context, false)
}

/// `IntlDateFormatter::parseToCalendar(string $string, &$offset = null): int|float|false`
pub(crate) fn run_datefmt_parse_to_calendar(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    parse_to_timestamp(native_context, true)
}

fn parse_to_timestamp(
    native_context: &mut dyn NativeContext,
    updates_calendar: bool,
) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let source_text = native_context.read_string_argument(argument_offset);
    let text_bytes = source_text.get_byte_slice();
    let mut parse_position =
        match read_parse_position(native_context, argument_offset + 1, text_bytes.len()) {
            Ok(parse_position) => parse_position,
            Err(return_value) => return Ok(return_value),
        };
    let return_value = parse_timestamp_value(
        native_context,
        &intl_target,
        text_bytes,
        &mut parse_position,
        updates_calendar,
    );
    if let Some(parse_position) = parse_position {
        native_context.write_reference_argument(
            argument_offset + 1,
            PhpValue::Int(i64::from(parse_position)),
        );
    }
    Ok(return_value)
}

fn parse_timestamp_value(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
    text_bytes: &[u8],
    parse_position: &mut Option<i32>,
    updates_calendar: bool,
) -> PhpValue {
    let text_items =
        match prepare_parse_text(native_context, intl_target, text_bytes, parse_position) {
            Ok(text_items) => text_items,
            Err(return_value) => return return_value,
        };
    let format_pointer = get_format_pointer(intl_target);
    let mut error_code = U_ZERO_ERROR;
    let mut position_cell = parse_position.unwrap_or(0);
    let position_pointer: *mut i32 = if parse_position.is_some() {
        &mut position_cell
    } else {
        std::ptr::null_mut()
    };
    let date_millis = if updates_calendar {
        // SAFETY: the formatter is open; php-src parses into the
        // formatter's own calendar.
        unsafe {
            let calendar_pointer = nphp_icu_sys::udat_getCalendar(format_pointer) as *mut UCalendar;
            nphp_icu_sys::udat_parseCalendar(
                format_pointer,
                calendar_pointer,
                text_items.as_ptr(),
                get_icu_length(&text_items),
                position_pointer,
                &mut error_code,
            );
            if parse_position.is_some() {
                *parse_position = Some(convert_utf16_offset(&text_items, position_cell));
            }
            intl_target.set_error_code(error_code);
            if intl_target.check_status(native_context, "Calendar parsing failed") {
                return PhpValue::Bool(false);
            }
            nphp_icu_sys::ucal_getMillis(calendar_pointer, &mut error_code)
        }
    } else {
        // SAFETY: the formatter is open; the text stays alive.
        let date_millis = unsafe {
            nphp_icu_sys::udat_parse(
                format_pointer,
                text_items.as_ptr(),
                get_icu_length(&text_items),
                position_pointer,
                &mut error_code,
            )
        };
        if parse_position.is_some() {
            *parse_position = Some(convert_utf16_offset(&text_items, position_cell));
        }
        date_millis
    };
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Date parsing failed") {
        return PhpValue::Bool(false);
    }
    let timestamp_value = date_millis / MILLIS_PER_SECOND;
    if timestamp_value > i64::MAX as f64 || timestamp_value < i64::MIN as f64 {
        PhpValue::Float(if timestamp_value < 0.0 {
            timestamp_value.ceil()
        } else {
            timestamp_value.floor()
        })
    } else {
        PhpValue::Int(timestamp_value as i64)
    }
}

/// `IntlDateFormatter::localtime(string $string, &$offset = null): array|false`
pub(crate) fn run_datefmt_localtime(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let source_text = native_context.read_string_argument(argument_offset);
    let text_bytes = source_text.get_byte_slice();
    let mut parse_position =
        match read_parse_position(native_context, argument_offset + 1, text_bytes.len()) {
            Ok(parse_position) => parse_position,
            Err(return_value) => return Ok(return_value),
        };
    let return_value = parse_local_time(
        native_context,
        &intl_target,
        text_bytes,
        &mut parse_position,
    );
    if let Some(parse_position) = parse_position {
        native_context.write_reference_argument(
            argument_offset + 1,
            PhpValue::Int(i64::from(parse_position)),
        );
    }
    Ok(return_value)
}

fn parse_local_time(
    native_context: &mut dyn NativeContext,
    intl_target: &DateFormatterTarget,
    text_bytes: &[u8],
    parse_position: &mut Option<i32>,
) -> PhpValue {
    let text_items =
        match prepare_parse_text(native_context, intl_target, text_bytes, parse_position) {
            Ok(text_items) => text_items,
            Err(return_value) => return return_value,
        };
    let format_pointer = get_format_pointer(intl_target);
    let mut error_code = U_ZERO_ERROR;
    let mut position_cell = parse_position.unwrap_or(0);
    let position_pointer: *mut i32 = if parse_position.is_some() {
        &mut position_cell
    } else {
        std::ptr::null_mut()
    };
    // SAFETY: the formatter is open; php-src parses into its calendar.
    let calendar_pointer = unsafe {
        let calendar_pointer = nphp_icu_sys::udat_getCalendar(format_pointer) as *mut UCalendar;
        nphp_icu_sys::udat_parseCalendar(
            format_pointer,
            calendar_pointer,
            text_items.as_ptr(),
            get_icu_length(&text_items),
            position_pointer,
            &mut error_code,
        );
        calendar_pointer
    };
    if parse_position.is_some() {
        *parse_position = Some(convert_utf16_offset(&text_items, position_cell));
    }
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Date parsing failed") {
        return PhpValue::Bool(false);
    }
    // UCAL_SECOND 13, UCAL_MINUTE 12, UCAL_HOUR_OF_DAY 11, UCAL_YEAR 1,
    // UCAL_DAY_OF_MONTH 5, UCAL_DAY_OF_WEEK 7, UCAL_DAY_OF_YEAR 6,
    // UCAL_MONTH 2.
    let field_items: [(c_int, &str, i64); 8] = [
        (13, "tm_sec", 0),
        (12, "tm_min", 0),
        (11, "tm_hour", 0),
        (1, "tm_year", 1900),
        (5, "tm_mday", 0),
        (7, "tm_wday", 1),
        (6, "tm_yday", 0),
        (2, "tm_mon", 0),
    ];
    let mut time_array = PhpArray::create_empty();
    for (field_kind, field_name, field_bias) in field_items {
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the calendar belongs to the open formatter.
        let field_value =
            unsafe { nphp_icu_sys::ucal_get(calendar_pointer, field_kind, &mut error_code) };
        intl_target.set_error_code(error_code);
        if intl_target.check_status(
            native_context,
            "Date parsing - localtime failed : could not get a field from calendar",
        ) {
            return PhpValue::Bool(false);
        }
        time_array.set_value(
            ArrayKey::from(field_name),
            PhpValue::Int(i64::from(field_value) - field_bias),
        );
    }
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: see above.
    let is_daylight =
        unsafe { nphp_icu_sys::ucal_inDaylightTime(calendar_pointer, &mut error_code) };
    intl_target.set_error_code(error_code);
    if intl_target.check_status(
        native_context,
        "Date parsing - localtime failed : while checking if currently in DST.",
    ) {
        return PhpValue::Bool(false);
    }
    time_array.set_value(
        ArrayKey::from("tm_isdst"),
        PhpValue::Int(i64::from(is_daylight == 1)),
    );
    PhpValue::Array(time_array)
}

/// `IntlDateFormatter::getDateType(): int|false`
pub(crate) fn run_datefmt_get_datetype(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<DateFormatterState>(native_context)?;
    set_global_error_code(native_context, U_ZERO_ERROR);
    let date_type = intl_target.borrow_state().date_type;
    Ok(PhpValue::Int(date_type))
}

/// `IntlDateFormatter::getTimeType(): int|false`
pub(crate) fn run_datefmt_get_timetype(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<DateFormatterState>(native_context)?;
    set_global_error_code(native_context, U_ZERO_ERROR);
    let time_type = intl_target.borrow_state().time_type;
    Ok(PhpValue::Int(time_type))
}

/// `IntlDateFormatter::getCalendar(): int|false`
pub(crate) fn run_datefmt_get_calendar(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<DateFormatterState>(native_context)?;
    let calendar_type = intl_target.borrow_state().calendar_type;
    if calendar_type == -1 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Int(calendar_type))
}

/// The formatter calendar's zone ID.
fn read_zone_id(format_pointer: *const UDateFormat) -> Result<Vec<u16>, UErrorCode> {
    fill_uchar_buffer(64, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open; its calendar stays alive.
        unsafe {
            nphp_icu_sys::ucal_getTimeZoneID(
                nphp_icu_sys::udat_getCalendar(format_pointer),
                result_buffer,
                result_capacity,
                error_code,
            )
        }
    })
}

/// `IntlDateFormatter::setCalendar(IntlCalendar|int|null $calendar): bool`
pub(crate) fn run_datefmt_set_calendar(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let calendar_value = native_context.read_argument(argument_offset);
    let calendar_type = match calendar_value {
        PhpValue::Null => UCAL_GREGORIAN,
        PhpValue::Int(calendar_type)
            if calendar_type == UCAL_TRADITIONAL || calendar_type == UCAL_GREGORIAN =>
        {
            calendar_type
        }
        _ => {
            intl_target.set_both_error(
                native_context,
                U_ILLEGAL_ARGUMENT_ERROR,
                "Invalid value for calendar type; it must be one of IntlDateFormatter::TRADITIONAL (locale's default calendar) or IntlDateFormatter::GREGORIAN. Alternatively, it can be an IntlCalendar object",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let format_pointer = get_format_pointer(&intl_target);
    let zone_items = read_zone_id(format_pointer).unwrap_or_default();
    let locale_text = make_c_text(&intl_target.borrow_state().requested_locale);
    let calendar_handle = match open_calendar(calendar_type, &locale_text, &zone_items) {
        Ok(calendar_handle) => calendar_handle,
        Err(_) => {
            intl_target.set_both_error(
                native_context,
                U_ILLEGAL_ARGUMENT_ERROR,
                "Failure instantiating calendar",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    // SAFETY: the formatter and calendar are open; the formatter copies it.
    unsafe { nphp_icu_sys::udat_setCalendar(format_pointer, calendar_handle.0) };
    intl_target.borrow_state().calendar_type = calendar_type;
    Ok(PhpValue::Bool(true))
}

/// `IntlDateFormatter::getTimeZoneId(): string|false`
pub(crate) fn run_datefmt_get_timezone_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<DateFormatterState>(native_context)?;
    let format_pointer = get_format_pointer(&intl_target);
    match read_zone_id(format_pointer).and_then(|zone_items| convert_utf16_to_utf8(&zone_items)) {
        Ok(zone_bytes) => {
            set_global_error_code(native_context, U_ZERO_ERROR);
            Ok(make_string_value(&zone_bytes))
        }
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Could not convert time zone id to UTF-8");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `IntlDateFormatter::setTimeZone(IntlTimeZone|DateTimeZone|string|null $timezone): bool`
pub(crate) fn run_datefmt_set_timezone(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let zone_value = native_context.read_argument(argument_offset);
    let zone_items = match process_zone_argument(native_context, &zone_value)? {
        ZoneOutcome::Found(zone_items) => zone_items,
        ZoneOutcome::Failed(error_code, error_text) => {
            intl_target.set_both_error(native_context, error_code, &error_text);
            return Ok(PhpValue::Bool(false));
        }
    };
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the formatter is open; its calendar adopts the zone.
    unsafe {
        nphp_icu_sys::ucal_setTimeZone(
            nphp_icu_sys::udat_getCalendar(format_pointer) as *mut UCalendar,
            zone_items.as_ptr(),
            get_icu_length(&zone_items),
            &mut error_code,
        )
    };
    Ok(PhpValue::Bool(true))
}

/// `IntlDateFormatter::getPattern(): string|false`
pub(crate) fn run_datefmt_get_pattern(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<DateFormatterState>(native_context)?;
    let format_pointer = get_format_pointer(&intl_target);
    let pattern_result = fill_uchar_buffer(64, |result_buffer, result_capacity, error_code| {
        // SAFETY: the formatter is open.
        unsafe {
            nphp_icu_sys::udat_toPattern(
                format_pointer,
                0,
                result_buffer,
                result_capacity,
                error_code,
            )
        }
    });
    match pattern_result {
        Ok(pattern_items) => {
            set_global_error_code(native_context, U_ZERO_ERROR);
            return_utf8_text(native_context, &intl_target, &pattern_items)
        }
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error getting formatter pattern");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `IntlDateFormatter::setPattern(string $pattern): bool`
pub(crate) fn run_datefmt_set_pattern(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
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
    // SAFETY: the formatter is open; the pattern stays alive.
    unsafe {
        nphp_icu_sys::udat_applyPattern(
            format_pointer,
            0,
            pattern_items.as_ptr(),
            get_icu_length(&pattern_items),
        )
    };
    set_global_error_code(native_context, U_ZERO_ERROR);
    Ok(PhpValue::Bool(true))
}

/// `IntlDateFormatter::getLocale(int $type = ULOC_ACTUAL_LOCALE): string|false`
pub(crate) fn run_datefmt_get_locale(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let locale_type = native_context.read_int_argument(argument_offset) as c_int;
    let format_pointer = get_format_pointer(&intl_target);
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the formatter is open.
    let locale_pointer =
        unsafe { nphp_icu_sys::udat_getLocaleByType(format_pointer, locale_type, &mut error_code) };
    intl_target.set_error_code(error_code);
    if intl_target.check_status(native_context, "Error getting locale") {
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_string_value(&read_c_text(locale_pointer)))
}

/// `IntlDateFormatter::isLenient(): bool`
pub(crate) fn run_datefmt_is_lenient(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<DateFormatterState>(native_context)?;
    let format_pointer = get_format_pointer(&intl_target);
    // SAFETY: the formatter is open.
    Ok(PhpValue::Bool(
        unsafe { nphp_icu_sys::udat_isLenient(format_pointer) } != 0,
    ))
}

/// `IntlDateFormatter::setLenient(bool $lenient): void`
pub(crate) fn run_datefmt_set_lenient(native_context: &mut dyn NativeContext) -> NativeResult {
    let (intl_target, argument_offset) =
        fetch_constructed_target::<DateFormatterState>(native_context)?;
    let is_lenient = native_context.read_bool_argument(argument_offset);
    let format_pointer = get_format_pointer(&intl_target);
    // SAFETY: the formatter is open.
    unsafe { nphp_icu_sys::udat_setLenient(format_pointer, i8::from(is_lenient)) };
    Ok(PhpValue::Null)
}

/// `IntlDateFormatter::getErrorCode(): int`
pub(crate) fn run_datefmt_get_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let error_code = DateFormatterTarget::find_target(&object_handle)
        .map(|intl_target| intl_target.get_error_code())
        .unwrap_or(0);
    Ok(PhpValue::Int(i64::from(error_code)))
}

/// `IntlDateFormatter::getErrorMessage(): string`
pub(crate) fn run_datefmt_get_error_message(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let error_message = DateFormatterTarget::find_target(&object_handle)
        .map(|intl_target| intl_target.borrow_state().object_error.get_error_message())
        .unwrap_or_default();
    Ok(make_string_value(error_message.as_bytes()))
}
