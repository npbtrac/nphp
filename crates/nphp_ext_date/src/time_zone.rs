//! `DateTimeZone` and the `timezone_*()` functions, following php-src's
//! `php_date.c`.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult,
    ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue, RuntimeDiagnostic,
    make_string_value,
};
use nphp_timelib_sys::{TIMELIB_ZONETYPE_ABBR, TIMELIB_ZONETYPE_ID, TIMELIB_ZONETYPE_OFFSET};

use crate::date_format::format_date;
use crate::date_time::{set_text_entry, with_object_time};
use crate::timelib_bridge::{
    TimeHolder, ZoneParseResult, collect_abbreviations, collect_timezone_ids,
    find_timezone_id_from_abbr, parse_zone_text, read_tzdb_version,
};
use crate::{
    INVALID_ZONE_EXCEPTION_CLASS, ZONE_CLASS, ZoneValue, add_common_properties, make_text_key,
    make_uninitialized_error, read_object_argument, read_subject_object, restore_custom_properties,
    set_string_entry,
};

pub(crate) const ZONE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("timezone_open", run_timezone_open),
    ("timezone_name_get", run_name_get),
    ("timezone_name_from_abbr", run_name_from_abbr),
    ("timezone_offset_get", run_offset_get),
    ("timezone_transitions_get", run_transitions_get),
    ("timezone_location_get", run_location_get),
    ("timezone_identifiers_list", run_identifiers_list),
    ("timezone_abbreviations_list", run_abbreviations_list),
    ("timezone_version_get", run_version_get),
];

pub(crate) const ZONE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (ZONE_CLASS, "__construct", run_zone_construct),
    (ZONE_CLASS, "getName", run_name_get),
    (ZONE_CLASS, "getOffset", run_offset_get),
    (ZONE_CLASS, "getTransitions", run_transitions_get),
    (ZONE_CLASS, "getLocation", run_location_get),
    (ZONE_CLASS, "listAbbreviations", run_abbreviations_list),
    (ZONE_CLASS, "listIdentifiers", run_identifiers_list),
    (ZONE_CLASS, "__serialize", run_zone_serialize),
    (ZONE_CLASS, "__unserialize", run_zone_unserialize),
    (ZONE_CLASS, "__wakeup", run_zone_wakeup),
    (ZONE_CLASS, "__set_state", run_zone_set_state),
];

/// php-src's `PHP_DATE_TIMEZONE_GROUP_*` and `PHP_DATE_TIMEZONE_PER_COUNTRY`.
const GROUP_PREFIX_ITEMS: &[(i64, &str)] = &[
    (0x0001, "Africa/"),
    (0x0002, "America/"),
    (0x0004, "Antarctica/"),
    (0x0008, "Arctic/"),
    (0x0010, "Asia/"),
    (0x0020, "Atlantic/"),
    (0x0040, "Australia/"),
    (0x0080, "Europe/"),
    (0x0100, "Indian/"),
    (0x0200, "Pacific/"),
    (0x0400, "UTC"),
];
const GROUP_ALL_WITH_BC: i64 = 0x0FFF;
const GROUP_PER_COUNTRY: i64 = 0x1000;

/// `DATE_FORMAT_ISO8601_LARGE_YEAR`, the format of a transition's `time`.
const TRANSITION_TIME_FORMAT: &[u8] = b"x-m-d\\TH:i:sP";

/// The keys `__serialize()` writes for the zone itself.
const ZONE_INTERNAL_KEY_ITEMS: &[&str] = &["timezone_type", "timezone"];

/// The Rust data of a `DateTimeZone` (php-src's `php_timezone_obj`): no
/// zone until the constructor ran.
pub(crate) struct ZonePayload {
    zone_cell: RefCell<Option<ZoneValue>>,
}

impl ObjectPayload for ZonePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(ZonePayload {
            zone_cell: RefCell::new(self.zone_cell.borrow().clone()),
        }))
    }

    fn collect_added_property_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        match self.zone_cell.borrow().as_ref() {
            Some(zone_value) => collect_zone_entry_items(zone_value),
            None => Vec::new(),
        }
    }

    /// php-src's `date_object_compare_timezone()`: equal or not.
    fn compare_payload(
        &self,
        other_payload: &dyn ObjectPayload,
        _diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<i32> {
        let other_zone = other_payload.as_any().downcast_ref::<ZonePayload>()?;
        let left_guard = self.zone_cell.borrow();
        let right_guard = other_zone.zone_cell.borrow();
        // php-src throws for an uninitialized zone and for two kinds of
        // zone; a comparison can't throw here, so they are uncomparable.
        let (Some(left_zone), Some(right_zone)) = (left_guard.as_ref(), right_guard.as_ref())
        else {
            return Some(1);
        };
        Some(match (left_zone, right_zone) {
            (ZoneValue::Offset(left_offset), ZoneValue::Offset(right_offset)) => {
                i32::from(left_offset != right_offset)
            }
            (
                ZoneValue::Abbr {
                    zone_abbr: left_abbr,
                    ..
                },
                ZoneValue::Abbr {
                    zone_abbr: right_abbr,
                    ..
                },
            ) => i32::from(left_abbr != right_abbr),
            (ZoneValue::Id(left_info), ZoneValue::Id(right_info)) => {
                i32::from(left_info.get_zone_name() != right_info.get_zone_name())
            }
            _ => 1,
        })
    }
}

pub(crate) fn create_zone_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(ZonePayload {
        zone_cell: RefCell::new(None),
    })
}

/// php-src's `date_timezone_object_to_hash()`.
fn collect_zone_entry_items(zone_value: &ZoneValue) -> Vec<(ArrayKey, PhpValue)> {
    vec![
        (
            make_text_key("timezone_type"),
            PhpValue::Int(zone_value.get_zone_type()),
        ),
        (
            make_text_key("timezone"),
            make_string_value(zone_value.get_zone_text().as_bytes()),
        ),
    ]
}

/// The zone of a `DateTimeZone`, `None` when it was never constructed.
pub(crate) fn read_zone_value(object_handle: &ObjectHandle) -> Option<ZoneValue> {
    let native_payload = object_handle.get_native_payload()?;
    let zone_payload = native_payload.as_any().downcast_ref::<ZonePayload>()?;
    zone_payload.zone_cell.borrow().clone()
}

fn store_zone_value(object_handle: &ObjectHandle, zone_value: Option<ZoneValue>) {
    match object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<ZonePayload>())
    {
        Some(native_payload) => {
            let zone_payload = native_payload
                .as_any()
                .downcast_ref::<ZonePayload>()
                .expect("filtered to zone payloads");
            *zone_payload.zone_cell.borrow_mut() = zone_value;
        }
        None => object_handle.set_native_payload(Rc::new(ZonePayload {
            zone_cell: RefCell::new(zone_value),
        })),
    }
}

/// A new `DateTimeZone` holding `zone_value`.
pub(crate) fn create_zone_object(
    native_context: &mut dyn NativeContext,
    zone_value: ZoneValue,
) -> Result<ObjectHandle, NativeError> {
    let zone_object = native_context.create_bare_object(ZONE_CLASS)?;
    store_zone_value(&zone_object, Some(zone_value));
    Ok(zone_object)
}

/// php-src's `timezone_initialize()`: the zone, or the warning text.
pub(crate) fn initialize_zone(zone_text: &[u8]) -> Result<ZoneValue, String> {
    let shown_text = String::from_utf8_lossy(zone_text);
    match parse_zone_text(zone_text) {
        ZoneParseResult::OutOfRange => {
            Err(format!("Timezone offset is out of range ({shown_text})"))
        }
        ZoneParseResult::UnknownZone => Err(format!("Unknown or bad timezone ({shown_text})")),
        ZoneParseResult::Parsed {
            zone_type,
            utc_offset,
            dst_flag,
            zone_info,
            zone_abbr,
        } => match zone_type {
            TIMELIB_ZONETYPE_ID => zone_info
                .map(ZoneValue::Id)
                .ok_or_else(|| format!("Unknown or bad timezone ({shown_text})")),
            TIMELIB_ZONETYPE_OFFSET => Ok(ZoneValue::Offset(utc_offset)),
            TIMELIB_ZONETYPE_ABBR => Ok(ZoneValue::Abbr {
                utc_offset,
                dst_flag,
                zone_abbr,
            }),
            _ => Err(format!("Unknown or bad timezone ({shown_text})")),
        },
    }
}

/// The zone of `$this` or of the procedural function's first argument;
/// php-src's error when it was never constructed.
fn read_subject_zone(
    native_context: &mut dyn NativeContext,
) -> Result<(ZoneValue, usize), NativeError> {
    let (zone_object, argument_offset) = read_subject_object(native_context)?;
    match read_zone_value(&zone_object) {
        Some(zone_value) => Ok((zone_value, argument_offset)),
        None => Err(make_uninitialized_error(
            native_context,
            &zone_object.get_class_name().convert_to_lossy_text(),
        )),
    }
}

/// `timezone_open(string $timezone)`: a warning and false for an unknown
/// zone.
fn run_timezone_open(native_context: &mut dyn NativeContext) -> NativeResult {
    let zone_text = native_context.read_string_argument(0);
    if zone_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "timezone",
            "must not contain any null bytes",
        ));
    }
    let zone_object = native_context.create_bare_object(ZONE_CLASS)?;
    match initialize_zone(zone_text.get_byte_slice()) {
        Ok(zone_value) => {
            store_zone_value(&zone_object, Some(zone_value));
            Ok(PhpValue::Object(zone_object))
        }
        Err(warning_text) => {
            native_context.report_warning(&warning_text);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `DateTimeZone::__construct(string $timezone)`.
fn run_zone_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let zone_text = native_context.read_string_argument(0);
    if zone_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "timezone",
            "must not contain any null bytes",
        ));
    }
    let (this_object, _) = read_subject_object(native_context)?;
    match initialize_zone(zone_text.get_byte_slice()) {
        Ok(zone_value) => {
            store_zone_value(&this_object, Some(zone_value));
            Ok(PhpValue::Null)
        }
        Err(exception_text) => Err(NativeError::create_throw(
            INVALID_ZONE_EXCEPTION_CLASS,
            format!("DateTimeZone::__construct(): {exception_text}"),
        )),
    }
}

/// php-src's `php_date_timezone_initialize_from_hash()`.
fn initialize_zone_from_array(source_array: &PhpArray) -> Option<ZoneValue> {
    let zone_type = source_array
        .get_value(&make_text_key("timezone_type"))?
        .resolve_reference();
    let zone_text = source_array
        .get_value(&make_text_key("timezone"))?
        .resolve_reference();
    let PhpValue::Int(zone_type) = zone_type else {
        return None;
    };
    if !(1..=3).contains(&zone_type) {
        return None;
    }
    let PhpValue::String(zone_text) = zone_text else {
        return None;
    };
    if zone_text.get_byte_slice().contains(&0) {
        return None;
    }
    initialize_zone(zone_text.get_byte_slice()).ok()
}

fn make_invalid_zone_data_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "Invalid serialization data for DateTimeZone object",
    )
}

/// `DateTimeZone::__set_state(array $array)`.
fn run_zone_set_state(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let zone_object = native_context.create_bare_object(ZONE_CLASS)?;
    let zone_value =
        initialize_zone_from_array(&source_array).ok_or_else(make_invalid_zone_data_error)?;
    store_zone_value(&zone_object, Some(zone_value));
    Ok(PhpValue::Object(zone_object))
}

/// `DateTimeZone::__wakeup()`.
fn run_zone_wakeup(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let zone_value = initialize_zone_from_array(&this_object.get_property_table())
        .ok_or_else(make_invalid_zone_data_error)?;
    store_zone_value(&this_object, Some(zone_value));
    Ok(PhpValue::Null)
}

/// `DateTimeZone::__serialize()`.
fn run_zone_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let (zone_value, _) = read_subject_zone(native_context)?;
    let mut result_array = PhpArray::create_empty();
    for (entry_key, entry_value) in collect_zone_entry_items(&zone_value) {
        result_array.set_value(entry_key, entry_value);
    }
    add_common_properties(&mut result_array, &this_object);
    Ok(PhpValue::Array(result_array))
}

/// `DateTimeZone::__unserialize(array $data)`.
fn run_zone_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let source_array = native_context.read_array_argument(0);
    let zone_value =
        initialize_zone_from_array(&source_array).ok_or_else(make_invalid_zone_data_error)?;
    store_zone_value(&this_object, Some(zone_value));
    restore_custom_properties(
        native_context,
        &this_object,
        &source_array,
        ZONE_INTERNAL_KEY_ITEMS,
    )?;
    Ok(PhpValue::Null)
}

/// `timezone_name_get()` and `getName()`.
fn run_name_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (zone_value, _) = read_subject_zone(native_context)?;
    Ok(make_string_value(zone_value.get_zone_text().as_bytes()))
}

/// `timezone_name_from_abbr($abbr, $utcOffset = -1, $isDST = -1)`.
fn run_name_from_abbr(native_context: &mut dyn NativeContext) -> NativeResult {
    let zone_abbr = native_context.read_string_argument(0);
    let utc_offset = native_context.read_int_argument(1);
    let is_dst = native_context.read_int_argument(2);
    match find_timezone_id_from_abbr(zone_abbr.get_byte_slice(), utc_offset, is_dst) {
        Some(zone_name) => Ok(make_string_value(zone_name.as_bytes())),
        None => Ok(PhpValue::Bool(false)),
    }
}

/// `timezone_offset_get()` and `getOffset()`.
fn run_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (zone_value, argument_offset) = read_subject_zone(native_context)?;
    let date_object = read_object_argument(native_context, argument_offset)
        .ok_or_else(|| NativeError::create_type_error("Expected a DateTimeInterface"))?;
    let epoch_second = with_object_time(native_context, &date_object, |time_holder| {
        time_holder.read_fields().epoch_second
    })?;
    Ok(PhpValue::Int(match zone_value {
        ZoneValue::Id(zone_info) => i64::from(zone_info.find_offset(epoch_second).utc_offset),
        ZoneValue::Offset(utc_offset) => utc_offset,
        ZoneValue::Abbr {
            utc_offset,
            dst_flag,
            ..
        } => utc_offset + i64::from(dst_flag) * 3600,
    }))
}

/// php-src's `php_format_date()` in GMT.
fn format_gmt_timestamp(format_bytes: &[u8], timestamp_value: i64) -> Vec<u8> {
    let mut time_holder = TimeHolder::create_empty();
    time_holder.set_gmt_timestamp(timestamp_value);
    format_date(format_bytes, &time_holder, false)
}

/// `timezone_transitions_get()` and `getTransitions()`.
fn run_transitions_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (zone_value, argument_offset) = read_subject_zone(native_context)?;
    let timestamp_begin = native_context.read_int_argument(argument_offset);
    let timestamp_end = native_context.read_int_argument(argument_offset + 1);
    let ZoneValue::Id(zone_info) = zone_value else {
        return Ok(PhpValue::Bool(false));
    };
    let transition_items =
        zone_info.collect_transitions(timestamp_begin, timestamp_end, timestamp_begin == i64::MIN);
    let mut result_array = PhpArray::create_empty();
    for (transition_time, utc_offset, is_dst, zone_abbr) in transition_items {
        let mut transition_array = PhpArray::create_empty();
        set_string_entry(&mut transition_array, "ts", PhpValue::Int(transition_time));
        set_string_entry(
            &mut transition_array,
            "time",
            make_string_value(&format_gmt_timestamp(
                TRANSITION_TIME_FORMAT,
                transition_time,
            )),
        );
        set_string_entry(
            &mut transition_array,
            "offset",
            PhpValue::Int(i64::from(utc_offset)),
        );
        set_string_entry(&mut transition_array, "isdst", PhpValue::Bool(is_dst));
        set_text_entry(&mut transition_array, "abbr", &zone_abbr);
        let _ = result_array.push_value(PhpValue::Array(transition_array));
    }
    Ok(PhpValue::Array(result_array))
}

/// `timezone_location_get()` and `getLocation()`.
fn run_location_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let (zone_value, _) = read_subject_zone(native_context)?;
    let ZoneValue::Id(zone_info) = zone_value else {
        return Ok(PhpValue::Bool(false));
    };
    let (country_code, latitude_value, longitude_value, comment_text) = zone_info.read_location();
    let mut result_array = PhpArray::create_empty();
    set_text_entry(&mut result_array, "country_code", &country_code);
    set_string_entry(
        &mut result_array,
        "latitude",
        PhpValue::Float(latitude_value),
    );
    set_string_entry(
        &mut result_array,
        "longitude",
        PhpValue::Float(longitude_value),
    );
    set_text_entry(&mut result_array, "comments", &comment_text);
    Ok(PhpValue::Array(result_array))
}

/// `timezone_identifiers_list($timezoneGroup = DateTimeZone::ALL,
/// $countryCode = null)` and `listIdentifiers()`.
fn run_identifiers_list(native_context: &mut dyn NativeContext) -> NativeResult {
    let group_mask = native_context.read_int_argument(0);
    let country_code = native_context.read_optional_string_argument(1);
    let country_bytes = country_code
        .as_ref()
        .map_or(&[][..], |country_text| country_text.get_byte_slice());
    if group_mask == GROUP_PER_COUNTRY && country_bytes.len() != 2 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "countryCode",
            "must be a two-letter ISO 3166-1 compatible country code when argument #1 ($timezoneGroup) is DateTimeZone::PER_COUNTRY",
        ));
    }
    let mut result_array = PhpArray::create_empty();
    for (zone_name, is_current, zone_country) in collect_timezone_ids() {
        let is_listed = if group_mask == GROUP_PER_COUNTRY {
            zone_country[0] == country_bytes[0] && zone_country[1] == country_bytes[1]
        } else {
            group_mask == GROUP_ALL_WITH_BC
                || (is_current
                    && GROUP_PREFIX_ITEMS.iter().any(|(group_bit, group_prefix)| {
                        group_mask & group_bit != 0
                            && zone_name.len() >= group_prefix.len()
                            && zone_name.as_bytes()[..group_prefix.len()]
                                .eq_ignore_ascii_case(group_prefix.as_bytes())
                    }))
        };
        if is_listed {
            let _ = result_array.push_value(make_string_value(zone_name.as_bytes()));
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `timezone_abbreviations_list()` and `listAbbreviations()`.
fn run_abbreviations_list(_native_context: &mut dyn NativeContext) -> NativeResult {
    let mut result_array = PhpArray::create_empty();
    for (abbr_name, is_dst, gmt_offset, full_name) in collect_abbreviations() {
        let mut entry_array = PhpArray::create_empty();
        set_string_entry(&mut entry_array, "dst", PhpValue::Bool(is_dst));
        set_string_entry(&mut entry_array, "offset", PhpValue::Int(gmt_offset as i64));
        set_string_entry(
            &mut entry_array,
            "timezone_id",
            match full_name {
                Some(full_name) => make_string_value(full_name.as_bytes()),
                None => PhpValue::Null,
            },
        );
        let abbr_key: ArrayKey = ArrayKey::create_from_string(PhpString::from(abbr_name.as_str()));
        let mut abbr_array = match result_array.get_value(&abbr_key) {
            Some(PhpValue::Array(abbr_array)) => abbr_array.clone(),
            _ => PhpArray::create_empty(),
        };
        let _ = abbr_array.push_value(PhpValue::Array(entry_array));
        result_array.set_value(abbr_key, PhpValue::Array(abbr_array));
    }
    Ok(PhpValue::Array(result_array))
}

/// `timezone_version_get()`.
fn run_version_get(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(make_string_value(read_tzdb_version().as_bytes()))
}
