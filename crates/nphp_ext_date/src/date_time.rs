//! `DateTime`, `DateTimeImmutable` and their procedural aliases
//! (`date_create()`, `date_format()`, `date_modify()`, ...), following
//! php-src's `php_date.c`.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult,
    ObjectHandle, ObjectPayload, PhpArray, PhpValue, RuntimeDiagnostic, make_string_value,
};
use nphp_timelib_sys::{
    TIMELIB_NO_CLONE, TIMELIB_OVERRIDE_TIME, TIMELIB_UNSET, TIMELIB_ZONETYPE_ABBR,
    TIMELIB_ZONETYPE_ID, TIMELIB_ZONETYPE_OFFSET,
};

use crate::date_format::{SHOWN_DATE_FORMAT, find_time_offset, format_date, make_offset_text};
use crate::date_interval::{IntervalState, create_interval_object, read_interval_state};
use crate::time_zone::{create_zone_object, read_zone_value};
use crate::timelib_bridge::{
    IntervalFieldSet, TimeHolder, ZoneInfo, find_day_from_week, parse_time_text,
};
use crate::{
    DATE_CLASS, DateState, IMMUTABLE_CLASS, INVALID_OPERATION_EXCEPTION_CLASS,
    MALFORMED_STRING_EXCEPTION_CLASS, RANGE_ERROR_CLASS, ZoneValue, add_common_properties,
    add_message_entries, copy_object_properties, describe_first_error, find_created_class,
    find_default_zone, make_c_style_text, make_text_key, make_uninitialized_error,
    read_current_time, read_object_argument, read_subject_object, restore_custom_properties,
    set_string_entry, update_last_messages,
};

pub(crate) const DATE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("date_create", run_date_create),
    ("date_create_immutable", run_date_create_immutable),
    ("date_create_from_format", run_create_from_format),
    (
        "date_create_immutable_from_format",
        run_create_immutable_from_format,
    ),
    ("date_get_last_errors", run_get_last_errors),
    ("date_format", run_date_format),
    ("date_modify", run_date_modify),
    ("date_add", run_date_add),
    ("date_sub", run_date_sub),
    ("date_timezone_get", run_timezone_get),
    ("date_timezone_set", run_timezone_set),
    ("date_offset_get", run_offset_get),
    ("date_diff", run_date_diff),
    ("date_time_set", run_time_set),
    ("date_date_set", run_date_set),
    ("date_isodate_set", run_isodate_set),
    ("date_timestamp_set", run_timestamp_set),
    ("date_timestamp_get", run_timestamp_get),
];

pub(crate) const DATE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (DATE_CLASS, "__construct", run_date_construct),
    (DATE_CLASS, "__serialize", run_date_serialize),
    (DATE_CLASS, "__unserialize", run_date_unserialize),
    (DATE_CLASS, "__wakeup", run_date_wakeup),
    (DATE_CLASS, "__set_state", run_date_set_state),
    (DATE_CLASS, "createFromImmutable", run_create_from_other),
    (DATE_CLASS, "createFromInterface", run_create_from_other),
    (DATE_CLASS, "createFromFormat", run_create_from_format),
    (DATE_CLASS, "createFromTimestamp", run_create_from_timestamp),
    (DATE_CLASS, "getLastErrors", run_get_last_errors),
    (DATE_CLASS, "format", run_date_format),
    (DATE_CLASS, "modify", run_mutable_modify),
    (DATE_CLASS, "add", run_date_add),
    (DATE_CLASS, "sub", run_mutable_sub),
    (DATE_CLASS, "getTimezone", run_timezone_get),
    (DATE_CLASS, "setTimezone", run_timezone_set),
    (DATE_CLASS, "getOffset", run_offset_get),
    (DATE_CLASS, "getMicrosecond", run_get_microsecond),
    (DATE_CLASS, "setTime", run_time_set),
    (DATE_CLASS, "setDate", run_date_set),
    (DATE_CLASS, "setISODate", run_isodate_set),
    (DATE_CLASS, "setTimestamp", run_timestamp_set),
    (DATE_CLASS, "setMicrosecond", run_set_microsecond),
    (DATE_CLASS, "getTimestamp", run_timestamp_get),
    (DATE_CLASS, "diff", run_date_diff),
    (IMMUTABLE_CLASS, "__construct", run_date_construct),
    (IMMUTABLE_CLASS, "__serialize", run_date_serialize),
    (IMMUTABLE_CLASS, "__unserialize", run_date_unserialize),
    (IMMUTABLE_CLASS, "__wakeup", run_date_wakeup),
    (IMMUTABLE_CLASS, "__set_state", run_immutable_set_state),
    (
        IMMUTABLE_CLASS,
        "createFromFormat",
        run_create_immutable_from_format,
    ),
    (
        IMMUTABLE_CLASS,
        "createFromTimestamp",
        run_create_immutable_from_timestamp,
    ),
    (IMMUTABLE_CLASS, "getLastErrors", run_get_last_errors),
    (IMMUTABLE_CLASS, "format", run_date_format),
    (IMMUTABLE_CLASS, "getTimezone", run_timezone_get),
    (IMMUTABLE_CLASS, "getOffset", run_offset_get),
    (IMMUTABLE_CLASS, "getTimestamp", run_timestamp_get),
    (IMMUTABLE_CLASS, "getMicrosecond", run_get_microsecond),
    (IMMUTABLE_CLASS, "diff", run_date_diff),
    (IMMUTABLE_CLASS, "modify", run_immutable_modify),
    (IMMUTABLE_CLASS, "add", run_immutable_add),
    (IMMUTABLE_CLASS, "sub", run_immutable_sub),
    (IMMUTABLE_CLASS, "setTimezone", run_immutable_timezone_set),
    (IMMUTABLE_CLASS, "setTime", run_immutable_time_set),
    (IMMUTABLE_CLASS, "setDate", run_immutable_date_set),
    (IMMUTABLE_CLASS, "setISODate", run_immutable_isodate_set),
    (IMMUTABLE_CLASS, "setTimestamp", run_immutable_timestamp_set),
    (IMMUTABLE_CLASS, "setMicrosecond", run_set_microsecond),
    (IMMUTABLE_CLASS, "createFromMutable", run_create_from_other),
    (
        IMMUTABLE_CLASS,
        "createFromInterface",
        run_create_from_other,
    ),
];

/// php-src's `PHP_DATE_INIT_CTOR` and `PHP_DATE_INIT_FORMAT`.
const INIT_FROM_CONSTRUCTOR: u32 = 0x01;
const INIT_FROM_FORMAT: u32 = 0x02;

/// The keys `__serialize()` writes for the time itself.
const DATE_INTERNAL_KEY_ITEMS: &[&str] = &["date", "timezone_type", "timezone"];

/// The Rust data of a `DateTime` or `DateTimeImmutable` (php-src's
/// `php_date_obj`): no time until the constructor ran.
pub(crate) struct DatePayload {
    pub(crate) time_cell: RefCell<Option<TimeHolder>>,
}

impl ObjectPayload for DatePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(DatePayload {
            time_cell: RefCell::new(self.time_cell.borrow().as_ref().map(TimeHolder::clone_time)),
        }))
    }

    fn collect_added_property_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        match self.time_cell.borrow().as_ref() {
            Some(time_holder) => collect_date_entry_items(time_holder),
            None => Vec::new(),
        }
    }

    /// php-src's `date_object_compare_date()`.
    fn compare_payload(
        &self,
        other_payload: &dyn ObjectPayload,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<i32> {
        let other_date = other_payload.as_any().downcast_ref::<DatePayload>()?;
        let (Ok(mut left_guard), Ok(mut right_guard)) = (
            self.time_cell.try_borrow_mut(),
            other_date.time_cell.try_borrow_mut(),
        ) else {
            return Some(1);
        };
        let (Some(left_time), Some(right_time)) = (left_guard.as_mut(), right_guard.as_mut())
        else {
            // php-src throws "Trying to compare an incomplete DateTime or
            // DateTimeImmutable object"; a comparison can't throw here.
            return Some(1);
        };
        for compared_time in [&mut *left_time, &mut *right_time] {
            if compared_time.read_fields().sse_uptodate == 0 {
                let zone_info = compared_time.read_zone();
                compared_time.update_timestamp(zone_info);
            }
        }
        Some(left_time.compare_time(right_time))
    }
}

pub(crate) fn create_date_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(DatePayload {
        time_cell: RefCell::new(None),
    })
}

/// php-src's `date_object_to_hash()`: `date`, and for a local time
/// `timezone_type` and `timezone`.
pub(crate) fn collect_date_entry_items(time_holder: &TimeHolder) -> Vec<(ArrayKey, PhpValue)> {
    let mut entry_items: Vec<(ArrayKey, PhpValue)> = vec![(
        make_text_key("date"),
        make_string_value(&format_date(SHOWN_DATE_FORMAT, time_holder, true)),
    )];
    let field_set = time_holder.read_fields();
    if field_set.is_localtime != 0 {
        entry_items.push((
            make_text_key("timezone_type"),
            PhpValue::Int(i64::from(field_set.zone_type)),
        ));
        let zone_text = match field_set.zone_type {
            TIMELIB_ZONETYPE_ID => time_holder
                .read_zone()
                .map(|zone_info| zone_info.get_zone_name())
                .unwrap_or_default(),
            TIMELIB_ZONETYPE_OFFSET => make_offset_text(i64::from(field_set.utc_offset)),
            TIMELIB_ZONETYPE_ABBR => time_holder.read_abbr().unwrap_or_default(),
            _ => String::new(),
        };
        entry_items.push((
            make_text_key("timezone"),
            make_string_value(zone_text.as_bytes()),
        ));
    }
    entry_items
}

/// The date data of an object, if it is a `DateTime` or
/// `DateTimeImmutable`.
pub(crate) fn read_date_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<DatePayload>())
}

fn downcast_date(native_payload: &Rc<dyn ObjectPayload>) -> &DatePayload {
    native_payload
        .as_any()
        .downcast_ref::<DatePayload>()
        .expect("read_date_payload keeps only date payloads")
}

/// A copy of an object's time, `None` when it has none.
pub(crate) fn clone_object_time(object_handle: &ObjectHandle) -> Option<TimeHolder> {
    let native_payload = read_date_payload(object_handle)?;
    let time_guard = downcast_date(&native_payload).time_cell.borrow();
    time_guard.as_ref().map(TimeHolder::clone_time)
}

/// Runs `use_time` on the object's time; php-src's
/// `DATE_CHECK_INITIALIZED` error when it has none.
pub(crate) fn with_object_time<ResultType>(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    use_time: impl FnOnce(&mut TimeHolder) -> ResultType,
) -> Result<ResultType, NativeError> {
    let native_payload = read_date_payload(object_handle);
    if let Some(native_payload) = &native_payload {
        let mut time_guard = downcast_date(native_payload).time_cell.borrow_mut();
        if let Some(time_holder) = time_guard.as_mut() {
            return Ok(use_time(time_holder));
        }
    }
    Err(make_uninitialized_error(
        native_context,
        &object_handle.get_class_name().convert_to_lossy_text(),
    ))
}

/// Replaces the object's time.
pub(crate) fn store_object_time(object_handle: &ObjectHandle, new_time: Option<TimeHolder>) {
    match read_date_payload(object_handle) {
        Some(native_payload) => {
            *downcast_date(&native_payload).time_cell.borrow_mut() = new_time;
        }
        None => object_handle.set_native_payload(Rc::new(DatePayload {
            time_cell: RefCell::new(new_time),
        })),
    }
}

/// A new object of `class_name` holding `new_time`.
pub(crate) fn create_date_object(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    new_time: Option<TimeHolder>,
) -> Result<ObjectHandle, NativeError> {
    let date_object = native_context.create_bare_object(class_name)?;
    store_object_time(&date_object, new_time);
    Ok(date_object)
}

/// php-src's `date_clone_immutable()`: the object's clone handler, which
/// copies the properties and the time without calling `__clone()`.
fn clone_date_object(
    native_context: &mut dyn NativeContext,
    source_object: &ObjectHandle,
) -> Result<ObjectHandle, NativeError> {
    let class_name = source_object.get_class_name().convert_to_lossy_text();
    let new_object = native_context.create_bare_object(&class_name)?;
    copy_object_properties(source_object, &new_object);
    store_object_time(&new_object, clone_object_time(source_object));
    Ok(new_object)
}

/// php-src's `php_date_initialize()`: parses `time_text` (with `format_text`
/// for `createFromFormat()`) into the object's time. False when it fails;
/// a constructor throws instead.
pub(crate) fn initialize_date(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    time_text: &[u8],
    format_text: Option<&[u8]>,
    zone_value: Option<ZoneValue>,
    init_flags: u32,
) -> Result<bool, NativeError> {
    store_object_time(date_object, None);
    let parsed_text: &[u8] = if format_text.is_none() && time_text.is_empty() {
        b"now"
    } else {
        time_text
    };
    let (mut parsed_time, message_set) = parse_time_text(parsed_text, format_text);
    update_last_messages(native_context, Some(&message_set));
    if !message_set.error_items.is_empty() {
        if init_flags & INIT_FROM_CONSTRUCTOR != 0 {
            let (error_position, error_char, error_text) = describe_first_error(&message_set);
            return Err(NativeError::create_throw(
                MALFORMED_STRING_EXCEPTION_CLASS,
                format!(
                    "Failed to parse time string ({}) at position {error_position} ({error_char}): {error_text}",
                    make_c_style_text(parsed_text)
                ),
            ));
        }
        return Ok(false);
    }
    let mut zone_info: Option<ZoneInfo> = None;
    let mut new_offset: i64 = 0;
    let mut new_dst: i32 = 0;
    let mut new_abbr: Option<String> = None;
    let zone_type = match &zone_value {
        Some(ZoneValue::Id(object_zone)) => {
            zone_info = Some(*object_zone);
            TIMELIB_ZONETYPE_ID
        }
        Some(ZoneValue::Offset(utc_offset)) => {
            new_offset = *utc_offset;
            TIMELIB_ZONETYPE_OFFSET
        }
        Some(ZoneValue::Abbr {
            utc_offset,
            dst_flag,
            zone_abbr,
        }) => {
            new_offset = *utc_offset;
            new_dst = *dst_flag;
            new_abbr = Some(zone_abbr.clone());
            TIMELIB_ZONETYPE_ABBR
        }
        None => {
            zone_info = match parsed_time.read_zone() {
                Some(parsed_zone) => Some(parsed_zone),
                None => Some(find_default_zone(native_context)?),
            };
            TIMELIB_ZONETYPE_ID
        }
    };
    let mut now_time = TimeHolder::create_empty();
    now_time.update_fields(|field_set| field_set.zone_type = zone_type);
    match zone_type {
        TIMELIB_ZONETYPE_ID => now_time.write_zone(zone_info),
        TIMELIB_ZONETYPE_OFFSET => {
            now_time.update_fields(|field_set| field_set.utc_offset = new_offset as i32);
        }
        _ => {
            now_time.update_fields(|field_set| {
                field_set.utc_offset = new_offset as i32;
                field_set.dst_flag = new_dst;
            });
            now_time.write_abbr(new_abbr.as_deref());
        }
    }
    let (current_second, current_microsecond) = read_current_time();
    now_time.set_local_timestamp(current_second);
    now_time.update_fields(|field_set| field_set.microsecond_number = current_microsecond);
    if format_text.is_none() && parsed_text == b"now" {
        store_object_time(date_object, Some(now_time));
        return Ok(true);
    }
    let mut fill_option = TIMELIB_NO_CLONE;
    if init_flags & INIT_FROM_FORMAT != 0 {
        fill_option |= TIMELIB_OVERRIDE_TIME;
    }
    parsed_time.fill_holes(&now_time, fill_option);
    parsed_time.update_timestamp(zone_info);
    parsed_time.update_from_timestamp();
    parsed_time.update_fields(|field_set| field_set.have_relative = 0);
    store_object_time(date_object, Some(parsed_time));
    Ok(true)
}

/// The zone of an optional `?DateTimeZone` argument: php-src's error when
/// the object was never constructed.
fn read_zone_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Option<ZoneValue>, NativeError> {
    match read_object_argument(native_context, parameter_index) {
        Some(zone_object) => match read_zone_value(&zone_object) {
            Some(zone_value) => Ok(Some(zone_value)),
            None => Err(NativeError::create_throw(
                "Error",
                "The DateTimeZone object has not been correctly initialized by its constructor",
            )),
        },
        None => Ok(None),
    }
}

/// `DateTime::__construct()` and `DateTimeImmutable::__construct()`.
fn run_date_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let time_text = native_context.read_string_argument(0);
    let zone_value = read_zone_argument(native_context, 1)?;
    initialize_date(
        native_context,
        &this_object,
        time_text.get_byte_slice(),
        None,
        zone_value,
        INIT_FROM_CONSTRUCTOR,
    )?;
    Ok(PhpValue::Null)
}

fn create_parsed_date(native_context: &mut dyn NativeContext, class_name: &str) -> NativeResult {
    let time_text = native_context.read_string_argument(0);
    let zone_value = read_zone_argument(native_context, 1)?;
    let date_object = create_date_object(native_context, class_name, None)?;
    if !initialize_date(
        native_context,
        &date_object,
        time_text.get_byte_slice(),
        None,
        zone_value,
        0,
    )? {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Object(date_object))
}

/// `date_create($datetime = "now", $timezone = null)`.
fn run_date_create(native_context: &mut dyn NativeContext) -> NativeResult {
    create_parsed_date(native_context, DATE_CLASS)
}

/// `date_create_immutable($datetime = "now", $timezone = null)`.
fn run_date_create_immutable(native_context: &mut dyn NativeContext) -> NativeResult {
    create_parsed_date(native_context, IMMUTABLE_CLASS)
}

fn create_formatted_date(
    native_context: &mut dyn NativeContext,
    default_class: &str,
) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    let time_text = native_context.read_string_argument(1);
    if time_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "datetime",
            "must not contain any null bytes",
        ));
    }
    let zone_value = read_zone_argument(native_context, 2)?;
    let class_name = find_created_class(native_context, default_class);
    let date_object = create_date_object(native_context, &class_name, None)?;
    if !initialize_date(
        native_context,
        &date_object,
        time_text.get_byte_slice(),
        Some(format_text.get_byte_slice()),
        zone_value,
        INIT_FROM_FORMAT,
    )? {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Object(date_object))
}

/// `date_create_from_format()` and `DateTime::createFromFormat()`.
fn run_create_from_format(native_context: &mut dyn NativeContext) -> NativeResult {
    create_formatted_date(native_context, DATE_CLASS)
}

/// `date_create_immutable_from_format()` and
/// `DateTimeImmutable::createFromFormat()`.
fn run_create_immutable_from_format(native_context: &mut dyn NativeContext) -> NativeResult {
    create_formatted_date(native_context, IMMUTABLE_CLASS)
}

/// `DateTime::createFromImmutable()`, `DateTime::createFromInterface()`,
/// `DateTimeImmutable::createFromMutable()` and
/// `DateTimeImmutable::createFromInterface()`: a new object of the called
/// class with the other object's time.
fn run_create_from_other(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_object = read_object_argument(native_context, 0)
        .ok_or_else(|| NativeError::create_type_error("Expected an object"))?;
    let new_time = with_object_time(native_context, &source_object, |time_holder| {
        time_holder.clone_time()
    })?;
    let class_name = find_created_class(native_context, DATE_CLASS);
    let date_object = create_date_object(native_context, &class_name, Some(new_time))?;
    Ok(PhpValue::Object(date_object))
}

/// php-src's `php_date_initialize_from_ts_long()`.
fn make_timestamp_time(timestamp_value: i64, microsecond_value: i64) -> TimeHolder {
    let mut new_time = TimeHolder::create_empty();
    new_time.update_fields(|field_set| field_set.zone_type = TIMELIB_ZONETYPE_OFFSET);
    new_time.set_gmt_timestamp(timestamp_value);
    new_time.update_timestamp(None);
    new_time.update_fields(|field_set| field_set.microsecond_number = microsecond_value);
    new_time
}

/// php-src's `php_date_initialize_from_ts_double()`.
fn make_float_timestamp_time(
    native_context: &mut dyn NativeContext,
    timestamp_value: f64,
) -> Result<TimeHolder, NativeError> {
    let range_error = |native_context: &mut dyn NativeContext| {
        native_context.create_argument_error(
            RANGE_ERROR_CLASS,
            1,
            "timestamp",
            &format!(
                "must be a finite number between {} and {}.999999, {} given",
                i64::MIN,
                i64::MAX,
                format_general_float(timestamp_value)
            ),
        )
    };
    let whole_seconds = timestamp_value.trunc();
    if whole_seconds.is_nan() || whole_seconds >= i64::MAX as f64 || whole_seconds < i64::MIN as f64
    {
        return Err(range_error(native_context));
    }
    let mut second_value = whole_seconds as i64;
    let mut microsecond_value = ((timestamp_value % 1.0) * 1_000_000.0).round() as i64;
    if microsecond_value.abs() == 1_000_000 {
        second_value += if microsecond_value > 0 { 1 } else { -1 };
        microsecond_value = 0;
    }
    if microsecond_value < 0 {
        if second_value == i64::MIN {
            return Err(range_error(native_context));
        }
        second_value -= 1;
        microsecond_value += 1_000_000;
    }
    Ok(make_timestamp_time(second_value, microsecond_value))
}

/// php-src's `%g` (`zend_spprintf()`): C's, with `NAN` and `INF`.
pub(crate) fn format_general_float(float_value: f64) -> String {
    if float_value.is_nan() {
        return "NAN".to_string();
    }
    if float_value.is_infinite() {
        return if float_value > 0.0 { "INF" } else { "-INF" }.to_string();
    }
    if float_value == 0.0 {
        return if float_value.is_sign_negative() {
            "-0"
        } else {
            "0"
        }
        .to_string();
    }
    let exponent_value = float_value.abs().log10().floor() as i32;
    let scientific_text = format!("{float_value:.5e}");
    let (mantissa_text, exponent_text) = scientific_text
        .split_once('e')
        .unwrap_or((scientific_text.as_str(), "0"));
    let real_exponent: i32 = exponent_text.parse().unwrap_or(exponent_value);
    if !(-4..6).contains(&real_exponent) {
        let trimmed_mantissa = trim_float_zeros(mantissa_text);
        format!(
            "{trimmed_mantissa}e{}{:02}",
            if real_exponent < 0 { '-' } else { '+' },
            real_exponent.abs()
        )
    } else {
        let decimal_count = usize::try_from(5 - real_exponent).unwrap_or(0);
        trim_float_zeros(&format!("{float_value:.decimal_count$}"))
    }
}

fn trim_float_zeros(number_text: &str) -> String {
    if !number_text.contains('.') {
        return number_text.to_string();
    }
    number_text
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn create_from_timestamp(
    native_context: &mut dyn NativeContext,
    default_class: &str,
) -> NativeResult {
    let class_name = find_created_class(native_context, default_class);
    let date_object = create_date_object(native_context, &class_name, None)?;
    let new_time = match native_context.read_argument(0) {
        PhpValue::Float(float_value) => make_float_timestamp_time(native_context, float_value)?,
        other_value => make_timestamp_time(native_context.convert_to_int(&other_value), 0),
    };
    store_object_time(&date_object, Some(new_time));
    Ok(PhpValue::Object(date_object))
}

/// `DateTime::createFromTimestamp(int|float $timestamp)`.
fn run_create_from_timestamp(native_context: &mut dyn NativeContext) -> NativeResult {
    create_from_timestamp(native_context, DATE_CLASS)
}

/// `DateTimeImmutable::createFromTimestamp(int|float $timestamp)`.
fn run_create_immutable_from_timestamp(native_context: &mut dyn NativeContext) -> NativeResult {
    create_from_timestamp(native_context, IMMUTABLE_CLASS)
}

/// php-src's `php_date_initialize_from_hash()`.
fn initialize_from_array(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    source_array: &PhpArray,
) -> Result<bool, NativeError> {
    let read_entry = |entry_key: &str| {
        source_array
            .get_value(&make_text_key(entry_key))
            .map(PhpValue::resolve_reference)
    };
    let Some(PhpValue::String(date_text)) = read_entry("date") else {
        return Ok(false);
    };
    let Some(PhpValue::Int(zone_type)) = read_entry("timezone_type") else {
        return Ok(false);
    };
    let Some(PhpValue::String(zone_text)) = read_entry("timezone") else {
        return Ok(false);
    };
    match zone_type {
        1 | 2 => {
            let mut joined_text = date_text.get_byte_slice().to_vec();
            joined_text.push(b' ');
            joined_text.extend_from_slice(zone_text.get_byte_slice());
            initialize_date(native_context, date_object, &joined_text, None, None, 0)
        }
        3 => {
            let Some(zone_info) = ZoneInfo::find_zone(zone_text.get_byte_slice()) else {
                return Ok(false);
            };
            initialize_date(
                native_context,
                date_object,
                date_text.get_byte_slice(),
                None,
                Some(ZoneValue::Id(zone_info)),
                0,
            )
        }
        _ => Ok(false),
    }
}

fn make_invalid_data_error(class_name: &str) -> NativeError {
    NativeError::create_throw(
        "Error",
        format!("Invalid serialization data for {class_name} object"),
    )
}

fn run_set_state_for(native_context: &mut dyn NativeContext, class_name: &str) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let date_object = create_date_object(native_context, class_name, None)?;
    if !initialize_from_array(native_context, &date_object, &source_array)? {
        return Err(make_invalid_data_error(class_name));
    }
    Ok(PhpValue::Object(date_object))
}

/// `DateTime::__set_state(array $array)`.
fn run_date_set_state(native_context: &mut dyn NativeContext) -> NativeResult {
    run_set_state_for(native_context, DATE_CLASS)
}

/// `DateTimeImmutable::__set_state(array $array)`.
fn run_immutable_set_state(native_context: &mut dyn NativeContext) -> NativeResult {
    run_set_state_for(native_context, IMMUTABLE_CLASS)
}

/// The base class name for messages: `DateTime` or `DateTimeImmutable`.
fn find_base_class_name(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
) -> &'static str {
    if native_context.is_instance_of(object_handle, IMMUTABLE_CLASS) {
        IMMUTABLE_CLASS
    } else {
        DATE_CLASS
    }
}

/// `__serialize()`: the time's entries, then the properties.
fn run_date_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let entry_items = with_object_time(native_context, &this_object, |time_holder| {
        collect_date_entry_items(time_holder)
    })?;
    let mut result_array = PhpArray::create_empty();
    for (entry_key, entry_value) in entry_items {
        result_array.set_value(entry_key, entry_value);
    }
    add_common_properties(&mut result_array, &this_object);
    Ok(PhpValue::Array(result_array))
}

/// `__unserialize(array $data)`.
fn run_date_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let source_array = native_context.read_array_argument(0);
    if !initialize_from_array(native_context, &this_object, &source_array)? {
        let class_name = find_base_class_name(native_context, &this_object);
        return Err(make_invalid_data_error(class_name));
    }
    restore_custom_properties(
        native_context,
        &this_object,
        &source_array,
        DATE_INTERNAL_KEY_ITEMS,
    )?;
    Ok(PhpValue::Null)
}

/// `__wakeup()`: the time from the properties (an old serialization).
fn run_date_wakeup(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let property_table = this_object.get_property_table();
    if !initialize_from_array(native_context, &this_object, &property_table)? {
        let class_name = find_base_class_name(native_context, &this_object);
        return Err(make_invalid_data_error(class_name));
    }
    Ok(PhpValue::Null)
}

/// `date_get_last_errors()` and `getLastErrors()`.
fn run_get_last_errors(native_context: &mut dyn NativeContext) -> NativeResult {
    let date_state = native_context
        .get_extension_state()
        .get_state::<DateState>();
    match &date_state.last_message_set {
        Some(message_set) => {
            let mut result_array = PhpArray::create_empty();
            add_message_entries(&mut result_array, message_set);
            Ok(PhpValue::Array(result_array))
        }
        None => Ok(PhpValue::Bool(false)),
    }
}

/// `date_format()` and `format()`.
fn run_date_format(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, argument_offset) = read_subject_object(native_context)?;
    let format_text = native_context.read_string_argument(argument_offset);
    let formatted_bytes = with_object_time(native_context, &date_object, |time_holder| {
        let is_localtime = time_holder.read_fields().is_localtime != 0;
        format_date(format_text.get_byte_slice(), time_holder, is_localtime)
    })?;
    Ok(make_string_value(&formatted_bytes))
}

/// php-src's `php_date_modify()`: `Err` for an uninitialized object,
/// `Ok(Some(message))` when the string doesn't parse.
fn modify_date(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    modify_text: &[u8],
) -> Result<Option<String>, NativeError> {
    with_object_time(native_context, date_object, |_| ())?;
    let (parsed_time, message_set) = parse_time_text(modify_text, None);
    update_last_messages(native_context, Some(&message_set));
    if !message_set.error_items.is_empty() {
        let (error_position, error_char, error_text) = describe_first_error(&message_set);
        return Ok(Some(format!(
            "Failed to parse time string ({}) at position {error_position} ({error_char}): {error_text}",
            make_c_style_text(modify_text)
        )));
    }
    with_object_time(native_context, date_object, |time_holder| {
        let parsed_fields = parsed_time.read_fields();
        time_holder.write_relative(&parsed_time.read_relative());
        time_holder.update_fields(|field_set| {
            field_set.have_relative = parsed_fields.have_relative;
            field_set.sse_uptodate = 0;
            if parsed_fields.year_number != TIMELIB_UNSET {
                field_set.year_number = parsed_fields.year_number;
            }
            if parsed_fields.month_number != TIMELIB_UNSET {
                field_set.month_number = parsed_fields.month_number;
            }
            if parsed_fields.day_number != TIMELIB_UNSET {
                field_set.day_number = parsed_fields.day_number;
            }
            if parsed_fields.hour_number != TIMELIB_UNSET {
                field_set.hour_number = parsed_fields.hour_number;
                if parsed_fields.minute_number != TIMELIB_UNSET {
                    field_set.minute_number = parsed_fields.minute_number;
                    field_set.second_number = if parsed_fields.second_number != TIMELIB_UNSET {
                        parsed_fields.second_number
                    } else {
                        0
                    };
                } else {
                    field_set.minute_number = 0;
                    field_set.second_number = 0;
                }
            }
            if parsed_fields.microsecond_number != TIMELIB_UNSET {
                field_set.microsecond_number = parsed_fields.microsecond_number;
            }
        });
        if parsed_fields.year_number == 1970
            && parsed_fields.month_number == 1
            && parsed_fields.day_number == 1
            && parsed_fields.hour_number == 0
            && parsed_fields.minute_number == 0
            && parsed_fields.second_number == 0
            && parsed_fields.microsecond_number == 0
            && parsed_fields.have_zone != 0
            && parsed_fields.zone_type == TIMELIB_ZONETYPE_OFFSET
            && parsed_fields.utc_offset == 0
            && parsed_fields.dst_flag == 0
        {
            time_holder.set_zone_offset(0);
        }
        time_holder.update_timestamp(None);
        time_holder.update_from_timestamp();
        time_holder.update_fields(|field_set| field_set.have_relative = 0);
        time_holder.write_relative(&IntervalFieldSet::default());
    })?;
    Ok(None)
}

/// `date_modify($object, $modifier)`: a warning and false when the string
/// doesn't parse.
fn run_date_modify(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, argument_offset) = read_subject_object(native_context)?;
    let modify_text = native_context.read_string_argument(argument_offset);
    if let Some(warning_text) =
        modify_date(native_context, &date_object, modify_text.get_byte_slice())?
    {
        native_context.report_warning(&warning_text);
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Object(date_object))
}

/// The exception a method throws where the procedural function warns
/// (php-src's `EH_THROW`): the message keeps the function's name.
fn make_method_exception(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    warning_text: &str,
) -> NativeError {
    NativeError::create_throw(
        class_name,
        format!("{}(): {warning_text}", native_context.get_function_name()),
    )
}

/// `DateTime::modify()`: `DateMalformedStringException` when the string
/// doesn't parse.
fn run_mutable_modify(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, _) = read_subject_object(native_context)?;
    let modify_text = native_context.read_string_argument(0);
    if let Some(warning_text) =
        modify_date(native_context, &date_object, modify_text.get_byte_slice())?
    {
        return Err(make_method_exception(
            native_context,
            MALFORMED_STRING_EXCEPTION_CLASS,
            &warning_text,
        ));
    }
    Ok(PhpValue::Object(date_object))
}

/// `DateTimeImmutable::modify()`.
fn run_immutable_modify(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let modify_text = native_context.read_string_argument(0);
    let new_object = clone_date_object(native_context, &this_object)?;
    if let Some(warning_text) =
        modify_date(native_context, &new_object, modify_text.get_byte_slice())?
    {
        return Err(make_method_exception(
            native_context,
            MALFORMED_STRING_EXCEPTION_CLASS,
            &warning_text,
        ));
    }
    Ok(PhpValue::Object(new_object))
}

/// The interval of an argument; php-src's error when it was never
/// constructed.
fn read_interval_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<IntervalState, NativeError> {
    let interval_object = read_object_argument(native_context, parameter_index)
        .ok_or_else(|| NativeError::create_type_error("Expected a DateInterval"))?;
    match read_interval_state(native_context, &interval_object) {
        Some(interval_state) => Ok(interval_state),
        None => Err(make_uninitialized_error(
            native_context,
            &interval_object.get_class_name().convert_to_lossy_text(),
        )),
    }
}

/// php-src's `php_date_add()`.
fn add_interval(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    interval_index: usize,
) -> Result<(), NativeError> {
    with_object_time(native_context, date_object, |_| ())?;
    let interval_state = read_interval_argument(native_context, interval_index)?;
    let new_time = with_object_time(native_context, date_object, |time_holder| {
        time_holder.apply_interval(
            &interval_state.interval_fields,
            false,
            interval_state.is_wall_interval(),
        )
    })?;
    store_object_time(date_object, Some(new_time));
    Ok(())
}

/// php-src's `php_date_sub()`: `Ok(Some(message))` for an interval it
/// can't subtract.
fn sub_interval(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    interval_index: usize,
) -> Result<Option<&'static str>, NativeError> {
    with_object_time(native_context, date_object, |_| ())?;
    let interval_state = read_interval_argument(native_context, interval_index)?;
    let interval_fields = &interval_state.interval_fields;
    if interval_fields.have_weekday_relative != 0 || interval_fields.have_special_relative != 0 {
        return Ok(Some(
            "Only non-special relative time specifications are supported for subtraction",
        ));
    }
    let new_time = with_object_time(native_context, date_object, |time_holder| {
        time_holder.apply_interval(interval_fields, true, interval_state.is_wall_interval())
    })?;
    store_object_time(date_object, Some(new_time));
    Ok(None)
}

/// `date_add()` and `DateTime::add()`.
fn run_date_add(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, argument_offset) = read_subject_object(native_context)?;
    add_interval(native_context, &date_object, argument_offset)?;
    Ok(PhpValue::Object(date_object))
}

/// `DateTimeImmutable::add()`.
fn run_immutable_add(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let new_object = clone_date_object(native_context, &this_object)?;
    add_interval(native_context, &new_object, 0)?;
    Ok(PhpValue::Object(new_object))
}

/// `date_sub()`: a warning for an interval it can't subtract.
fn run_date_sub(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, argument_offset) = read_subject_object(native_context)?;
    if let Some(warning_text) = sub_interval(native_context, &date_object, argument_offset)? {
        native_context.report_warning(warning_text);
    }
    Ok(PhpValue::Object(date_object))
}

/// `DateTime::sub()`: `DateInvalidOperationException` for an interval it
/// can't subtract.
fn run_mutable_sub(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, _) = read_subject_object(native_context)?;
    if let Some(warning_text) = sub_interval(native_context, &date_object, 0)? {
        return Err(make_method_exception(
            native_context,
            INVALID_OPERATION_EXCEPTION_CLASS,
            warning_text,
        ));
    }
    Ok(PhpValue::Object(date_object))
}

/// `DateTimeImmutable::sub()`.
fn run_immutable_sub(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let new_object = clone_date_object(native_context, &this_object)?;
    if let Some(warning_text) = sub_interval(native_context, &new_object, 0)? {
        return Err(make_method_exception(
            native_context,
            INVALID_OPERATION_EXCEPTION_CLASS,
            warning_text,
        ));
    }
    Ok(PhpValue::Object(new_object))
}

/// php-src's `set_timezone_from_timelib_time()`: the time's zone as a
/// `DateTimeZone` value.
pub(crate) fn read_time_zone_value(time_holder: &TimeHolder) -> Option<ZoneValue> {
    let field_set = time_holder.read_fields();
    match field_set.zone_type {
        TIMELIB_ZONETYPE_ID => time_holder.read_zone().map(ZoneValue::Id),
        TIMELIB_ZONETYPE_OFFSET => Some(ZoneValue::Offset(i64::from(field_set.utc_offset))),
        TIMELIB_ZONETYPE_ABBR => Some(ZoneValue::Abbr {
            utc_offset: i64::from(field_set.utc_offset),
            dst_flag: field_set.dst_flag,
            zone_abbr: time_holder.read_abbr().unwrap_or_default(),
        }),
        _ => None,
    }
}

/// `date_timezone_get()` and `getTimezone()`: false for a time without a
/// zone.
fn run_timezone_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, _) = read_subject_object(native_context)?;
    let zone_value = with_object_time(native_context, &date_object, |time_holder| {
        if time_holder.read_fields().is_localtime != 0 {
            read_time_zone_value(time_holder)
        } else {
            None
        }
    })?;
    match zone_value {
        Some(zone_value) => Ok(PhpValue::Object(create_zone_object(
            native_context,
            zone_value,
        )?)),
        None => Ok(PhpValue::Bool(false)),
    }
}

/// php-src's `php_date_timezone_set()`.
fn set_object_zone(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    zone_index: usize,
) -> Result<(), NativeError> {
    with_object_time(native_context, date_object, |_| ())?;
    let zone_value = read_object_argument(native_context, zone_index)
        .and_then(|zone_object| read_zone_value(&zone_object));
    with_object_time(native_context, date_object, |time_holder| {
        match &zone_value {
            Some(ZoneValue::Offset(utc_offset)) => time_holder.set_zone_offset(*utc_offset),
            Some(ZoneValue::Abbr {
                utc_offset,
                dst_flag,
                zone_abbr,
            }) => time_holder.set_zone_abbr(*utc_offset, *dst_flag, zone_abbr),
            Some(ZoneValue::Id(zone_info)) => time_holder.set_zone_info(*zone_info),
            None => {}
        }
        let epoch_second = time_holder.read_fields().epoch_second;
        time_holder.set_local_timestamp(epoch_second);
    })
}

/// `date_timezone_set()` and `DateTime::setTimezone()`.
fn run_timezone_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, argument_offset) = read_subject_object(native_context)?;
    set_object_zone(native_context, &date_object, argument_offset)?;
    Ok(PhpValue::Object(date_object))
}

/// `DateTimeImmutable::setTimezone()`.
fn run_immutable_timezone_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let new_object = clone_date_object(native_context, &this_object)?;
    set_object_zone(native_context, &new_object, 0)?;
    Ok(PhpValue::Object(new_object))
}

/// `date_offset_get()` and `getOffset()`.
fn run_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, _) = read_subject_object(native_context)?;
    with_object_time(native_context, &date_object, |time_holder| {
        let field_set = time_holder.read_fields();
        if field_set.is_localtime == 0 {
            return PhpValue::Int(0);
        }
        match field_set.zone_type {
            TIMELIB_ZONETYPE_ID => {
                PhpValue::Int(i64::from(find_time_offset(time_holder).utc_offset))
            }
            TIMELIB_ZONETYPE_OFFSET => PhpValue::Int(i64::from(field_set.utc_offset)),
            TIMELIB_ZONETYPE_ABBR => PhpValue::Int(
                i64::from(field_set.utc_offset) + 3600 * i64::from(field_set.dst_flag),
            ),
            _ => PhpValue::Null,
        }
    })
}

/// `getMicrosecond()`.
fn run_get_microsecond(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, _) = read_subject_object(native_context)?;
    with_object_time(native_context, &date_object, |time_holder| {
        PhpValue::Int(time_holder.read_fields().microsecond_number)
    })
}

/// Runs `change_time` on `$this` (the method), its argument (the
/// procedural alias), or a clone of `$this` (`DateTimeImmutable`), and
/// returns that object.
fn change_date(
    native_context: &mut dyn NativeContext,
    is_immutable: bool,
    change_time: impl FnOnce(&mut dyn NativeContext, &ObjectHandle, usize) -> Result<(), NativeError>,
) -> NativeResult {
    let (subject_object, argument_offset) = read_subject_object(native_context)?;
    let date_object = if is_immutable {
        clone_date_object(native_context, &subject_object)?
    } else {
        subject_object
    };
    change_time(native_context, &date_object, argument_offset)?;
    Ok(PhpValue::Object(date_object))
}

/// php-src's `php_date_time_set()`.
fn set_object_time(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    argument_offset: usize,
) -> Result<(), NativeError> {
    let hour_number = native_context.read_int_argument(argument_offset);
    let minute_number = native_context.read_int_argument(argument_offset + 1);
    let second_number = native_context.read_int_argument(argument_offset + 2);
    let microsecond_number = native_context.read_int_argument(argument_offset + 3);
    with_object_time(native_context, date_object, |time_holder| {
        time_holder.update_fields(|field_set| {
            field_set.hour_number = hour_number;
            field_set.minute_number = minute_number;
            field_set.second_number = second_number;
            field_set.microsecond_number = microsecond_number;
        });
        time_holder.update_timestamp(None);
        time_holder.update_from_timestamp();
    })
}

fn run_time_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, false, set_object_time)
}

fn run_immutable_time_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, true, set_object_time)
}

/// php-src's `php_date_date_set()`.
fn set_object_date(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    argument_offset: usize,
) -> Result<(), NativeError> {
    let year_number = native_context.read_int_argument(argument_offset);
    let month_number = native_context.read_int_argument(argument_offset + 1);
    let day_number = native_context.read_int_argument(argument_offset + 2);
    with_object_time(native_context, date_object, |time_holder| {
        time_holder.update_fields(|field_set| {
            field_set.year_number = year_number;
            field_set.month_number = month_number;
            field_set.day_number = day_number;
        });
        time_holder.update_timestamp(None);
    })
}

fn run_date_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, false, set_object_date)
}

fn run_immutable_date_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, true, set_object_date)
}

/// php-src's `php_date_isodate_set()`.
fn set_object_isodate(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    argument_offset: usize,
) -> Result<(), NativeError> {
    let year_number = native_context.read_int_argument(argument_offset);
    let week_number = native_context.read_int_argument(argument_offset + 1);
    let day_number = native_context.read_int_argument(argument_offset + 2);
    with_object_time(native_context, date_object, |time_holder| {
        time_holder.update_fields(|field_set| {
            field_set.year_number = year_number;
            field_set.month_number = 1;
            field_set.day_number = 1;
            field_set.have_relative = 1;
        });
        time_holder.write_relative(&IntervalFieldSet {
            day_number: find_day_from_week(year_number, week_number, day_number),
            ..IntervalFieldSet::default()
        });
        time_holder.update_timestamp(None);
    })
}

fn run_isodate_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, false, set_object_isodate)
}

fn run_immutable_isodate_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, true, set_object_isodate)
}

/// php-src's `php_date_timestamp_set()`.
fn set_object_timestamp(
    native_context: &mut dyn NativeContext,
    date_object: &ObjectHandle,
    argument_offset: usize,
) -> Result<(), NativeError> {
    let timestamp_value = native_context.read_int_argument(argument_offset);
    with_object_time(native_context, date_object, |time_holder| {
        time_holder.set_local_timestamp(timestamp_value);
        time_holder.update_timestamp(None);
        time_holder.update_fields(|field_set| field_set.microsecond_number = 0);
    })
}

fn run_timestamp_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, false, set_object_timestamp)
}

fn run_immutable_timestamp_set(native_context: &mut dyn NativeContext) -> NativeResult {
    change_date(native_context, true, set_object_timestamp)
}

/// `setMicrosecond(int $microsecond)` of both classes.
fn run_set_microsecond(native_context: &mut dyn NativeContext) -> NativeResult {
    let microsecond_value = native_context.read_int_argument(0);
    if !(0..=999_999).contains(&microsecond_value) {
        return Err(native_context.create_argument_error(
            RANGE_ERROR_CLASS,
            1,
            "microsecond",
            &format!("must be between 0 and 999999, {microsecond_value} given"),
        ));
    }
    let (this_object, _) = read_subject_object(native_context)?;
    with_object_time(native_context, &this_object, |_| ())?;
    let is_immutable = native_context.is_instance_of(&this_object, IMMUTABLE_CLASS);
    let date_object = if is_immutable {
        clone_date_object(native_context, &this_object)?
    } else {
        this_object
    };
    with_object_time(native_context, &date_object, |time_holder| {
        time_holder.update_fields(|field_set| field_set.microsecond_number = microsecond_value);
    })?;
    Ok(PhpValue::Object(date_object))
}

/// `date_timestamp_get()` and `getTimestamp()`.
fn run_timestamp_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (date_object, _) = read_subject_object(native_context)?;
    let timestamp_value = with_object_time(native_context, &date_object, |time_holder| {
        if time_holder.read_fields().sse_uptodate == 0 {
            time_holder.update_timestamp(None);
        }
        time_holder.convert_to_int()
    })?;
    match timestamp_value {
        Some(timestamp_value) => Ok(PhpValue::Int(timestamp_value)),
        None => Err(NativeError::create_throw(
            RANGE_ERROR_CLASS,
            "Epoch doesn't fit in a PHP integer",
        )),
    }
}

/// `date_diff()` and `diff()`.
fn run_date_diff(native_context: &mut dyn NativeContext) -> NativeResult {
    let (base_object, argument_offset) = read_subject_object(native_context)?;
    let target_object = read_object_argument(native_context, argument_offset)
        .ok_or_else(|| NativeError::create_type_error("Expected a DateTimeInterface"))?;
    let is_absolute = native_context.read_bool_argument(argument_offset + 1);
    let base_time = with_object_time(native_context, &base_object, |time_holder| {
        time_holder.clone_time()
    })?;
    let target_time = with_object_time(native_context, &target_object, |time_holder| {
        time_holder.clone_time()
    })?;
    let mut interval_fields = base_time.diff_time(&target_time);
    if is_absolute {
        interval_fields.invert_flag = 0;
    }
    let interval_object =
        create_interval_object(native_context, IntervalState::create_civil(interval_fields))?;
    Ok(PhpValue::Object(interval_object))
}

/// A string entry for an array.
pub(crate) fn set_text_entry(target_array: &mut PhpArray, entry_key: &str, entry_text: &str) {
    set_string_entry(
        target_array,
        entry_key,
        make_string_value(entry_text.as_bytes()),
    );
}
