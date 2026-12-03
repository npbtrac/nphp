//! The date functions that take no object: `time()`, `date()`,
//! `strtotime()`, `mktime()`, `date_parse()`, the default time zone, the
//! sun functions, ... (php-src's `php_date.c`).

use nphp_ext_api::{
    DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, PhpArray, PhpValue, make_string_value,
};
use nphp_timelib_sys::{
    TIMELIB_NO_CLONE, TIMELIB_SPECIAL_FIRST_DAY_OF_MONTH, TIMELIB_SPECIAL_WEEKDAY, TIMELIB_UNSET,
    TIMELIB_ZONETYPE_ABBR, TIMELIB_ZONETYPE_ID, TIMELIB_ZONETYPE_OFFSET,
};

use crate::date_format::{compute_idate, format_date, get_full_day_name, get_month_name};
use crate::date_time::set_text_entry;
use crate::timelib_bridge::{
    TimeHolder, ZoneInfo, check_timezone_id, format_strftime, get_day_of_week, get_day_of_year,
    is_valid_date, parse_time_text,
};
use crate::{
    DateState, add_message_entries, find_default_zone, make_c_style_text, read_current_time,
    set_string_entry,
};

pub(crate) const PLAIN_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("strtotime", run_strtotime),
    ("date", run_date),
    ("idate", run_idate),
    ("gmdate", run_gmdate),
    ("mktime", run_mktime),
    ("gmmktime", run_gmmktime),
    ("checkdate", run_checkdate),
    ("strftime", run_strftime),
    ("gmstrftime", run_gmstrftime),
    ("time", run_time),
    ("localtime", run_localtime),
    ("getdate", run_getdate),
    ("date_parse", run_date_parse),
    ("date_parse_from_format", run_date_parse_from_format),
    ("date_default_timezone_set", run_default_timezone_set),
    ("date_default_timezone_get", run_default_timezone_get),
    ("date_sunrise", run_date_sunrise),
    ("date_sunset", run_date_sunset),
    ("date_sun_info", run_date_sun_info),
];

/// php-src's `SUNFUNCS_RET_*`.
const SUN_RETURN_TIMESTAMP: i64 = 0;
const SUN_RETURN_STRING: i64 = 1;
const SUN_RETURN_DOUBLE: i64 = 2;

/// An optional timestamp argument, the current time when it is null.
fn read_timestamp_argument(native_context: &mut dyn NativeContext, parameter_index: usize) -> i64 {
    native_context
        .read_optional_int_argument(parameter_index)
        .unwrap_or_else(|| read_current_time().0)
}

/// A time at `timestamp_value` in the default time zone.
fn make_local_time(
    native_context: &mut dyn NativeContext,
    timestamp_value: i64,
) -> Result<(TimeHolder, ZoneInfo), NativeError> {
    let zone_info = find_default_zone(native_context)?;
    let mut local_time = TimeHolder::create_empty();
    local_time.write_zone(Some(zone_info));
    local_time.update_fields(|field_set| field_set.zone_type = TIMELIB_ZONETYPE_ID);
    local_time.set_local_timestamp(timestamp_value);
    Ok((local_time, zone_info))
}

/// php-src's `php_format_date()`.
fn format_timestamp(
    native_context: &mut dyn NativeContext,
    format_bytes: &[u8],
    timestamp_value: i64,
    is_localtime: bool,
) -> Result<Vec<u8>, NativeError> {
    if is_localtime {
        let (local_time, _) = make_local_time(native_context, timestamp_value)?;
        Ok(format_date(format_bytes, &local_time, true))
    } else {
        let mut gmt_time = TimeHolder::create_empty();
        gmt_time.set_gmt_timestamp(timestamp_value);
        Ok(format_date(format_bytes, &gmt_time, false))
    }
}

fn run_date(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    let timestamp_value = read_timestamp_argument(native_context, 1);
    let formatted_bytes = format_timestamp(
        native_context,
        format_text.get_byte_slice(),
        timestamp_value,
        true,
    )?;
    Ok(make_string_value(&formatted_bytes))
}

fn run_gmdate(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    let timestamp_value = read_timestamp_argument(native_context, 1);
    let formatted_bytes = format_timestamp(
        native_context,
        format_text.get_byte_slice(),
        timestamp_value,
        false,
    )?;
    Ok(make_string_value(&formatted_bytes))
}

/// `idate(string $format, ?int $timestamp = null)`.
fn run_idate(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    if format_text.get_length() != 1 {
        native_context.report_warning("idate format is one char");
        return Ok(PhpValue::Bool(false));
    }
    let timestamp_value = read_timestamp_argument(native_context, 1);
    let (local_time, _) = make_local_time(native_context, timestamp_value)?;
    match compute_idate(format_text.get_byte_slice()[0], &local_time) {
        Some(result_value) => Ok(PhpValue::Int(result_value)),
        None => {
            native_context.report_warning("Unrecognized date format token");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `strtotime(string $datetime, ?int $baseTimestamp = null)`.
fn run_strtotime(native_context: &mut dyn NativeContext) -> NativeResult {
    let time_text = native_context.read_string_argument(0);
    let base_timestamp = native_context.read_optional_int_argument(1);
    if time_text.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let (now_time, zone_info) = make_local_time(
        native_context,
        base_timestamp.unwrap_or_else(|| read_current_time().0),
    )?;
    let (mut parsed_time, message_set) = parse_time_text(time_text.get_byte_slice(), None);
    if !message_set.error_items.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    parsed_time.fill_holes(&now_time, TIMELIB_NO_CLONE);
    parsed_time.update_timestamp(Some(zone_info));
    match parsed_time.convert_to_int() {
        Some(timestamp_value) => Ok(PhpValue::Int(timestamp_value)),
        None => {
            native_context.report_warning("Epoch doesn't fit in a PHP integer");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// php-src's `php_mktime()`.
fn make_timestamp(native_context: &mut dyn NativeContext, is_gmt: bool) -> NativeResult {
    let hour_number = native_context.read_int_argument(0);
    let minute_number = native_context.read_optional_int_argument(1);
    let second_number = native_context.read_optional_int_argument(2);
    let month_number = native_context.read_optional_int_argument(3);
    let day_number = native_context.read_optional_int_argument(4);
    let year_number = native_context.read_optional_int_argument(5);
    let current_second = read_current_time().0;
    let (mut now_time, zone_info) = if is_gmt {
        let mut gmt_time = TimeHolder::create_empty();
        gmt_time.set_gmt_timestamp(current_second);
        (gmt_time, None)
    } else {
        let (local_time, zone_info) = make_local_time(native_context, current_second)?;
        (local_time, Some(zone_info))
    };
    now_time.update_fields(|field_set| {
        field_set.hour_number = hour_number;
        if let Some(minute_number) = minute_number {
            field_set.minute_number = minute_number;
        }
        if let Some(second_number) = second_number {
            field_set.second_number = second_number;
        }
        if let Some(month_number) = month_number {
            field_set.month_number = month_number;
        }
        if let Some(day_number) = day_number {
            field_set.day_number = day_number;
        }
        if let Some(mut year_number) = year_number {
            if (0..70).contains(&year_number) {
                year_number += 2000;
            } else if (70..=100).contains(&year_number) {
                year_number += 1900;
            }
            field_set.year_number = year_number;
        }
    });
    now_time.update_timestamp(zone_info);
    match now_time.convert_to_int() {
        Some(timestamp_value) => Ok(PhpValue::Int(timestamp_value)),
        None => {
            native_context.report_warning("Epoch doesn't fit in a PHP integer");
            Ok(PhpValue::Bool(false))
        }
    }
}

fn run_mktime(native_context: &mut dyn NativeContext) -> NativeResult {
    make_timestamp(native_context, false)
}

fn run_gmmktime(native_context: &mut dyn NativeContext) -> NativeResult {
    make_timestamp(native_context, true)
}

/// `checkdate(int $month, int $day, int $year)`.
fn run_checkdate(native_context: &mut dyn NativeContext) -> NativeResult {
    let month_number = native_context.read_int_argument(0);
    let day_number = native_context.read_int_argument(1);
    let year_number = native_context.read_int_argument(2);
    Ok(PhpValue::Bool(
        (1..=32767).contains(&year_number) && is_valid_date(year_number, month_number, day_number),
    ))
}

/// php-src's `php_strftime()`.
fn format_with_strftime(native_context: &mut dyn NativeContext, is_gmt: bool) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    if format_text.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let timestamp_value = read_timestamp_argument(native_context, 1);
    let (time_holder, gmt_offset, is_dst, zone_abbr) = if is_gmt {
        let mut gmt_time = TimeHolder::create_empty();
        gmt_time.set_gmt_timestamp(timestamp_value);
        (gmt_time, 0, false, "GMT".to_string())
    } else {
        let (local_time, zone_info) = make_local_time(native_context, timestamp_value)?;
        let zone_offset = zone_info.find_offset(timestamp_value);
        (
            local_time,
            i64::from(zone_offset.utc_offset),
            zone_offset.is_dst,
            zone_offset.zone_abbr,
        )
    };
    let field_set = time_holder.read_fields();
    let tm_field_items = [
        field_set.second_number,
        field_set.minute_number,
        field_set.hour_number,
        field_set.day_number,
        field_set.month_number - 1,
        field_set.year_number - 1900,
        get_day_of_week(
            field_set.year_number,
            field_set.month_number,
            field_set.day_number,
        ),
        get_day_of_year(
            field_set.year_number,
            field_set.month_number,
            field_set.day_number,
        ),
        i64::from(is_dst),
    ];
    match format_strftime(
        format_text.get_byte_slice(),
        &tm_field_items,
        gmt_offset,
        &zone_abbr,
    ) {
        Some(formatted_bytes) => Ok(make_string_value(&formatted_bytes)),
        None => Ok(PhpValue::Bool(false)),
    }
}

fn run_strftime(native_context: &mut dyn NativeContext) -> NativeResult {
    format_with_strftime(native_context, false)
}

fn run_gmstrftime(native_context: &mut dyn NativeContext) -> NativeResult {
    format_with_strftime(native_context, true)
}

/// `time()`.
fn run_time(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_current_time().0))
}

/// `localtime(?int $timestamp = null, bool $associative = false)`.
fn run_localtime(native_context: &mut dyn NativeContext) -> NativeResult {
    let timestamp_value = read_timestamp_argument(native_context, 0);
    let is_associative = native_context.read_bool_argument(1);
    let (local_time, _) = make_local_time(native_context, timestamp_value)?;
    let field_set = local_time.read_fields();
    let value_items = [
        ("tm_sec", field_set.second_number),
        ("tm_min", field_set.minute_number),
        ("tm_hour", field_set.hour_number),
        ("tm_mday", field_set.day_number),
        ("tm_mon", field_set.month_number - 1),
        ("tm_year", field_set.year_number - 1900),
        (
            "tm_wday",
            get_day_of_week(
                field_set.year_number,
                field_set.month_number,
                field_set.day_number,
            ),
        ),
        (
            "tm_yday",
            get_day_of_year(
                field_set.year_number,
                field_set.month_number,
                field_set.day_number,
            ),
        ),
        ("tm_isdst", i64::from(field_set.dst_flag)),
    ];
    let mut result_array = PhpArray::create_empty();
    for (entry_key, entry_value) in value_items {
        if is_associative {
            set_string_entry(&mut result_array, entry_key, PhpValue::Int(entry_value));
        } else {
            let _ = result_array.push_value(PhpValue::Int(entry_value));
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `getdate(?int $timestamp = null)`.
fn run_getdate(native_context: &mut dyn NativeContext) -> NativeResult {
    let timestamp_value = read_timestamp_argument(native_context, 0);
    let (local_time, _) = make_local_time(native_context, timestamp_value)?;
    let field_set = local_time.read_fields();
    let (year_number, month_number, day_number) = (
        field_set.year_number,
        field_set.month_number,
        field_set.day_number,
    );
    let mut result_array = PhpArray::create_empty();
    for (entry_key, entry_value) in [
        ("seconds", field_set.second_number),
        ("minutes", field_set.minute_number),
        ("hours", field_set.hour_number),
        ("mday", day_number),
        (
            "wday",
            get_day_of_week(year_number, month_number, day_number),
        ),
        ("mon", month_number),
        ("year", year_number),
        (
            "yday",
            get_day_of_year(year_number, month_number, day_number),
        ),
    ] {
        set_string_entry(&mut result_array, entry_key, PhpValue::Int(entry_value));
    }
    set_text_entry(
        &mut result_array,
        "weekday",
        get_full_day_name(year_number, month_number, day_number),
    );
    set_text_entry(
        &mut result_array,
        "month",
        get_month_name(month_number, true),
    );
    result_array.set_value(0.into(), PhpValue::Int(timestamp_value));
    Ok(PhpValue::Array(result_array))
}

/// php-src's `php_date_do_return_parsed_time()`.
fn describe_parsed_time(
    parsed_time: &TimeHolder,
    message_set: &crate::timelib_bridge::ParseMessageSet,
) -> PhpArray {
    let field_set = parsed_time.read_fields();
    let make_field_value = |field_value: i64| {
        if field_value == TIMELIB_UNSET {
            PhpValue::Bool(false)
        } else {
            PhpValue::Int(field_value)
        }
    };
    let mut result_array = PhpArray::create_empty();
    for (entry_key, field_value) in [
        ("year", field_set.year_number),
        ("month", field_set.month_number),
        ("day", field_set.day_number),
        ("hour", field_set.hour_number),
        ("minute", field_set.minute_number),
        ("second", field_set.second_number),
    ] {
        set_string_entry(&mut result_array, entry_key, make_field_value(field_value));
    }
    set_string_entry(
        &mut result_array,
        "fraction",
        if field_set.microsecond_number == TIMELIB_UNSET {
            PhpValue::Bool(false)
        } else {
            PhpValue::Float(field_set.microsecond_number as f64 / 1_000_000.0)
        },
    );
    add_message_entries(&mut result_array, message_set);
    set_string_entry(
        &mut result_array,
        "is_localtime",
        PhpValue::Bool(field_set.is_localtime != 0),
    );
    if field_set.is_localtime != 0 {
        set_string_entry(
            &mut result_array,
            "zone_type",
            PhpValue::Int(i64::from(field_set.zone_type)),
        );
        match field_set.zone_type {
            TIMELIB_ZONETYPE_OFFSET => {
                set_string_entry(
                    &mut result_array,
                    "zone",
                    make_field_value(i64::from(field_set.utc_offset)),
                );
                set_string_entry(
                    &mut result_array,
                    "is_dst",
                    PhpValue::Bool(field_set.dst_flag != 0),
                );
            }
            TIMELIB_ZONETYPE_ID => {
                if let Some(zone_abbr) = parsed_time.read_abbr() {
                    set_text_entry(&mut result_array, "tz_abbr", &zone_abbr);
                }
                if let Some(zone_info) = parsed_time.read_zone() {
                    set_text_entry(&mut result_array, "tz_id", &zone_info.get_zone_name());
                }
            }
            TIMELIB_ZONETYPE_ABBR => {
                set_string_entry(
                    &mut result_array,
                    "zone",
                    make_field_value(i64::from(field_set.utc_offset)),
                );
                set_string_entry(
                    &mut result_array,
                    "is_dst",
                    PhpValue::Bool(field_set.dst_flag != 0),
                );
                set_text_entry(
                    &mut result_array,
                    "tz_abbr",
                    &parsed_time.read_abbr().unwrap_or_default(),
                );
            }
            _ => {}
        }
    }
    if field_set.have_relative != 0 {
        let relative_fields = parsed_time.read_relative();
        let mut relative_array = PhpArray::create_empty();
        for (entry_key, field_value) in [
            ("year", relative_fields.year_number),
            ("month", relative_fields.month_number),
            ("day", relative_fields.day_number),
            ("hour", relative_fields.hour_number),
            ("minute", relative_fields.minute_number),
            ("second", relative_fields.second_number),
        ] {
            set_string_entry(&mut relative_array, entry_key, PhpValue::Int(field_value));
        }
        if relative_fields.have_weekday_relative != 0 {
            set_string_entry(
                &mut relative_array,
                "weekday",
                PhpValue::Int(i64::from(relative_fields.weekday_number)),
            );
        }
        if relative_fields.have_special_relative != 0
            && relative_fields.special_type == TIMELIB_SPECIAL_WEEKDAY
        {
            set_string_entry(
                &mut relative_array,
                "weekdays",
                PhpValue::Int(relative_fields.special_amount),
            );
        }
        if relative_fields.first_last_day_of != 0 {
            set_string_entry(
                &mut relative_array,
                if relative_fields.first_last_day_of == TIMELIB_SPECIAL_FIRST_DAY_OF_MONTH {
                    "first_day_of_month"
                } else {
                    "last_day_of_month"
                },
                PhpValue::Bool(true),
            );
        }
        set_string_entry(
            &mut result_array,
            "relative",
            PhpValue::Array(relative_array),
        );
    }
    result_array
}

/// `date_parse(string $datetime)`.
fn run_date_parse(native_context: &mut dyn NativeContext) -> NativeResult {
    let time_text = native_context.read_string_argument(0);
    let (parsed_time, message_set) = parse_time_text(time_text.get_byte_slice(), None);
    Ok(PhpValue::Array(describe_parsed_time(
        &parsed_time,
        &message_set,
    )))
}

/// `date_parse_from_format(string $format, string $datetime)`.
fn run_date_parse_from_format(native_context: &mut dyn NativeContext) -> NativeResult {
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
    let (parsed_time, message_set) = parse_time_text(
        time_text.get_byte_slice(),
        Some(format_text.get_byte_slice()),
    );
    Ok(PhpValue::Array(describe_parsed_time(
        &parsed_time,
        &message_set,
    )))
}

/// `date_default_timezone_set(string $timezoneId)`.
fn run_default_timezone_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let zone_text = native_context.read_string_argument(0);
    let zone_name = make_c_style_text(zone_text.get_byte_slice());
    if !check_timezone_id(zone_name.as_bytes()) {
        native_context.report_diagnostic(
            DiagnosticLevel::Notice,
            format!(
                "{}(): Timezone ID '{zone_name}' is invalid",
                native_context.get_function_name()
            ),
        );
        return Ok(PhpValue::Bool(false));
    }
    native_context
        .get_extension_state()
        .get_state::<DateState>()
        .default_zone_name = Some(zone_name);
    Ok(PhpValue::Bool(true))
}

/// `date_default_timezone_get()`.
fn run_default_timezone_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let zone_info = find_default_zone(native_context)?;
    Ok(make_string_value(zone_info.get_zone_name().as_bytes()))
}

/// An INI setting read as a float (php-src's `INI_FLT()`, `strtod()`).
fn read_ini_float(native_context: &mut dyn NativeContext, setting_name: &str) -> f64 {
    let setting_text = native_context
        .read_ini_value(setting_name)
        .map(|setting_value| setting_value.convert_to_lossy_text())
        .unwrap_or_default();
    parse_leading_float(setting_text.trim_start())
}

/// The longest prefix of `number_text` that is a decimal float, as
/// `strtod()` reads it; 0 when there is none.
fn parse_leading_float(number_text: &str) -> f64 {
    let number_bytes = number_text.as_bytes();
    let mut end_index = 0;
    if end_index < number_bytes.len() && matches!(number_bytes[end_index], b'+' | b'-') {
        end_index += 1;
    }
    while end_index < number_bytes.len() && number_bytes[end_index].is_ascii_digit() {
        end_index += 1;
    }
    if end_index < number_bytes.len() && number_bytes[end_index] == b'.' {
        end_index += 1;
        while end_index < number_bytes.len() && number_bytes[end_index].is_ascii_digit() {
            end_index += 1;
        }
    }
    let mantissa_end = end_index;
    if end_index < number_bytes.len() && matches!(number_bytes[end_index], b'e' | b'E') {
        let mut exponent_index = end_index + 1;
        if exponent_index < number_bytes.len()
            && matches!(number_bytes[exponent_index], b'+' | b'-')
        {
            exponent_index += 1;
        }
        let digit_start = exponent_index;
        while exponent_index < number_bytes.len() && number_bytes[exponent_index].is_ascii_digit() {
            exponent_index += 1;
        }
        if exponent_index > digit_start {
            end_index = exponent_index;
        }
    }
    number_text[..end_index]
        .parse::<f64>()
        .or_else(|_| number_text[..mantissa_end].parse::<f64>())
        .unwrap_or(0.0)
}

/// php-src's `php_do_date_sunrise_sunset()`.
fn compute_sunrise_sunset(native_context: &mut dyn NativeContext, is_sunset: bool) -> NativeResult {
    let timestamp_value = native_context.read_int_argument(0);
    let return_format = native_context.read_int_argument(1);
    let latitude_value = match native_context.read_argument(2) {
        PhpValue::Null => read_ini_float(native_context, "date.default_latitude"),
        _ => native_context.read_float_argument(2),
    };
    let longitude_value = match native_context.read_argument(3) {
        PhpValue::Null => read_ini_float(native_context, "date.default_longitude"),
        _ => native_context.read_float_argument(3),
    };
    let zenith_value = match native_context.read_argument(4) {
        PhpValue::Null => read_ini_float(
            native_context,
            if is_sunset {
                "date.sunset_zenith"
            } else {
                "date.sunrise_zenith"
            },
        ),
        _ => native_context.read_float_argument(4),
    };
    let given_offset = match native_context.read_argument(5) {
        PhpValue::Null => None,
        _ => Some(native_context.read_float_argument(5)),
    };
    if !matches!(
        return_format,
        SUN_RETURN_TIMESTAMP | SUN_RETURN_STRING | SUN_RETURN_DOUBLE
    ) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "returnFormat",
            "must be one of SUNFUNCS_RET_TIMESTAMP, SUNFUNCS_RET_STRING, or SUNFUNCS_RET_DOUBLE",
        ));
    }
    let altitude_value = 90.0 - zenith_value;
    if !latitude_value.is_finite() || !longitude_value.is_finite() {
        return Ok(PhpValue::Bool(false));
    }
    let zone_info = find_default_zone(native_context)?;
    let mut sun_time = TimeHolder::create_empty();
    sun_time.write_zone(Some(zone_info));
    sun_time.update_fields(|field_set| field_set.zone_type = TIMELIB_ZONETYPE_ID);
    let gmt_offset = given_offset.unwrap_or_else(|| sun_time.get_current_offset() as f64 / 3600.0);
    sun_time.set_local_timestamp(timestamp_value);
    let (rise_result, hour_rise, hour_set, timestamp_rise, timestamp_set, _) =
        sun_time.compute_rise_set(longitude_value, latitude_value, altitude_value, true);
    if rise_result != 0 {
        return Ok(PhpValue::Bool(false));
    }
    if return_format == SUN_RETURN_TIMESTAMP {
        return Ok(PhpValue::Int(if is_sunset {
            timestamp_set
        } else {
            timestamp_rise
        }));
    }
    let mut hour_value = (if is_sunset { hour_set } else { hour_rise }) + gmt_offset;
    if !(0.0..=24.0).contains(&hour_value) {
        hour_value -= (hour_value / 24.0).floor() * 24.0;
    }
    if !(0.0..=24.0).contains(&hour_value) {
        return Ok(PhpValue::Bool(false));
    }
    if return_format == SUN_RETURN_STRING {
        let whole_hour = hour_value as i32;
        let minute_part = (60.0 * (hour_value - f64::from(whole_hour))) as i32;
        return Ok(make_string_value(
            format!("{whole_hour:02}:{minute_part:02}").as_bytes(),
        ));
    }
    Ok(PhpValue::Float(hour_value))
}

fn run_date_sunrise(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_sunrise_sunset(native_context, false)
}

fn run_date_sunset(native_context: &mut dyn NativeContext) -> NativeResult {
    compute_sunrise_sunset(native_context, true)
}

/// `date_sun_info(int $timestamp, float $latitude, float $longitude)`.
fn run_date_sun_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let timestamp_value = native_context.read_int_argument(0);
    let latitude_value = native_context.read_float_argument(1);
    let longitude_value = native_context.read_float_argument(2);
    if !latitude_value.is_finite() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "latitude",
            "must be finite",
        ));
    }
    if !longitude_value.is_finite() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "longitude",
            "must be finite",
        ));
    }
    let (mut sun_time, _) = make_local_time(native_context, timestamp_value)?;
    let mut result_array = PhpArray::create_empty();
    let (rise_result, _, _, timestamp_rise, timestamp_set, timestamp_transit) =
        sun_time.compute_rise_set(longitude_value, latitude_value, -35.0 / 60.0, true);
    add_sun_pair(
        &mut result_array,
        ("sunrise", "sunset"),
        rise_result,
        timestamp_rise,
        timestamp_set,
    );
    set_string_entry(
        &mut result_array,
        "transit",
        PhpValue::Int(timestamp_transit),
    );
    for (altitude_value, key_pair) in [
        (-6.0, ("civil_twilight_begin", "civil_twilight_end")),
        (-12.0, ("nautical_twilight_begin", "nautical_twilight_end")),
        (
            -18.0,
            ("astronomical_twilight_begin", "astronomical_twilight_end"),
        ),
    ] {
        let (rise_result, _, _, timestamp_rise, timestamp_set, _) =
            sun_time.compute_rise_set(longitude_value, latitude_value, altitude_value, false);
        add_sun_pair(
            &mut result_array,
            key_pair,
            rise_result,
            timestamp_rise,
            timestamp_set,
        );
    }
    Ok(PhpValue::Array(result_array))
}

/// A rise/set pair of `date_sun_info()`: true or false when the sun never
/// crosses the altitude, the timestamps otherwise.
fn add_sun_pair(
    result_array: &mut PhpArray,
    key_pair: (&str, &str),
    rise_result: i32,
    timestamp_rise: i64,
    timestamp_set: i64,
) {
    let (rise_value, set_value) = match rise_result {
        -1 => (PhpValue::Bool(false), PhpValue::Bool(false)),
        1 => (PhpValue::Bool(true), PhpValue::Bool(true)),
        _ => (PhpValue::Int(timestamp_rise), PhpValue::Int(timestamp_set)),
    };
    set_string_entry(result_array, key_pair.0, rise_value);
    set_string_entry(result_array, key_pair.1, set_value);
}
