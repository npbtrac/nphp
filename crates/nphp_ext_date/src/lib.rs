//! PHP's `date` extension, ported from php-src's `ext/date/php_date.c` on
//! timelib, the date library PHP bundles (`nphp_timelib_sys`, with its
//! built-in time zone database): the date functions (`date()`,
//! `strtotime()`, `mktime()`, ...), `DateTime`, `DateTimeImmutable`,
//! `DateTimeZone`, `DateInterval`, `DatePeriod` and the date exceptions.
//! Parsing, arithmetic and time zone rules are timelib's own, so they
//! give PHP's results; formatting follows php-src character for
//! character.
//!
//! Each class lives in its own module: `date_time` (`DateTime`,
//! `DateTimeImmutable` and their procedural aliases), `time_zone`,
//! `date_interval` and `date_period`; `date_function` has the functions
//! that take no object, and `date_format` the formatting.

mod date_format;
mod date_function;
mod date_interval;
mod date_period;
mod date_time;
mod time_zone;
mod timelib_bridge;

use std::time::{SystemTime, UNIX_EPOCH};

use nphp_ext_api::{
    ExtensionModule, IniEntry, NativeClass, NativeContext, NativeError, NativeHandler,
    ObjectHandle, PhpArray, PhpString, PhpValue, make_string_value,
};

use crate::timelib_bridge::{ParseMessageSet, ZoneInfo, check_timezone_id};

/// The `date` extension.
pub static DATE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "date",
    extension_version: "8.5.13",
    stub_source: include_str!("date.stub.php"),
    function_items: &DATE_FUNCTION_ITEMS,
    method_items: &DATE_METHOD_ITEMS,
    class_items: DATE_CLASS_ITEMS,
    constant_items: None,
    ini_items: DATE_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

pub(crate) const DATE_CLASS: &str = "DateTime";
pub(crate) const IMMUTABLE_CLASS: &str = "DateTimeImmutable";
pub(crate) const INTERFACE_CLASS: &str = "DateTimeInterface";
pub(crate) const ZONE_CLASS: &str = "DateTimeZone";
pub(crate) const INTERVAL_CLASS: &str = "DateInterval";
pub(crate) const PERIOD_CLASS: &str = "DatePeriod";
pub(crate) const DATE_ERROR_CLASS: &str = "DateError";
pub(crate) const OBJECT_ERROR_CLASS: &str = "DateObjectError";
pub(crate) const RANGE_ERROR_CLASS: &str = "DateRangeError";
pub(crate) const INVALID_ZONE_EXCEPTION_CLASS: &str = "DateInvalidTimeZoneException";
pub(crate) const INVALID_OPERATION_EXCEPTION_CLASS: &str = "DateInvalidOperationException";
pub(crate) const MALFORMED_STRING_EXCEPTION_CLASS: &str = "DateMalformedStringException";
pub(crate) const MALFORMED_INTERVAL_EXCEPTION_CLASS: &str = "DateMalformedIntervalStringException";
pub(crate) const MALFORMED_PERIOD_EXCEPTION_CLASS: &str = "DateMalformedPeriodStringException";

/// The classes php-src defines in C, for the "not correctly initialized"
/// messages.
const INTERNAL_CLASS_ITEMS: &[&str] = &[
    DATE_CLASS,
    IMMUTABLE_CLASS,
    INTERFACE_CLASS,
    ZONE_CLASS,
    INTERVAL_CLASS,
    PERIOD_CLASS,
];

const DATE_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "date.timezone",
        default_value: "UTC",
        check_value: Some(check_timezone_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "date.default_latitude",
        default_value: "31.7667",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "date.default_longitude",
        default_value: "35.2333",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "date.sunset_zenith",
        default_value: "90.833333",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "date.sunrise_zenith",
        default_value: "90.833333",
        check_value: None,
        setting_deprecation: None,
    },
];

/// php-src's `OnUpdate_date_timezone`.
fn check_timezone_setting(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    if check_timezone_id(new_value.get_byte_slice()) {
        return Ok(());
    }
    Err(format!(
        "Invalid date.timezone value '{}', using '{}' instead",
        make_c_style_text(new_value.get_byte_slice()),
        make_c_style_text(current_value.get_byte_slice())
    ))
}

const DATE_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: DATE_CLASS,
        create_payload: Some(date_time::create_date_payload),
    },
    NativeClass {
        class_name: IMMUTABLE_CLASS,
        create_payload: Some(date_time::create_date_payload),
    },
    NativeClass {
        class_name: ZONE_CLASS,
        create_payload: Some(time_zone::create_zone_payload),
    },
    NativeClass {
        class_name: INTERVAL_CLASS,
        create_payload: Some(date_interval::create_interval_payload),
    },
    NativeClass {
        class_name: PERIOD_CLASS,
        create_payload: Some(date_period::create_period_payload),
    },
];

const FUNCTION_PART_ITEMS: &[&[(&str, NativeHandler)]] = &[
    date_function::PLAIN_FUNCTION_ITEMS,
    date_time::DATE_FUNCTION_ITEMS,
    time_zone::ZONE_FUNCTION_ITEMS,
    date_interval::INTERVAL_FUNCTION_ITEMS,
];

const DATE_FUNCTION_ITEMS: [(&str, NativeHandler); count_part_items(FUNCTION_PART_ITEMS)] =
    join_part_items(FUNCTION_PART_ITEMS);

const METHOD_PART_ITEMS: &[&[(&str, &str, NativeHandler)]] = &[
    date_time::DATE_METHOD_ITEMS,
    time_zone::ZONE_METHOD_ITEMS,
    date_interval::INTERVAL_METHOD_ITEMS,
    date_period::PERIOD_METHOD_ITEMS,
];

const DATE_METHOD_ITEMS: [(&str, &str, NativeHandler); count_part_items(METHOD_PART_ITEMS)] =
    join_part_items(METHOD_PART_ITEMS);

/// How many items the parts hold together.
const fn count_part_items<ItemType>(part_items: &[&[ItemType]]) -> usize {
    let mut item_count = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        item_count += part_items[part_index].len();
        part_index += 1;
    }
    item_count
}

/// The parts' items in one array, so each module keeps its own list.
const fn join_part_items<ItemType: Copy, const ITEM_COUNT: usize>(
    part_items: &[&[ItemType]],
) -> [ItemType; ITEM_COUNT] {
    let mut joined_items = [part_items[0][0]; ITEM_COUNT];
    let mut joined_index = 0;
    let mut part_index = 0;
    while part_index < part_items.len() {
        let mut item_index = 0;
        while item_index < part_items[part_index].len() {
            joined_items[joined_index] = part_items[part_index][item_index];
            joined_index += 1;
            item_index += 1;
        }
        part_index += 1;
    }
    joined_items
}

/// The extension's per-request data (php-src's `DATEG()` globals).
#[derive(Default)]
pub(crate) struct DateState {
    /// `date_default_timezone_set()`'s zone.
    pub(crate) default_zone_name: Option<String>,
    /// The warnings and errors of the last parse that had any.
    pub(crate) last_message_set: Option<ParseMessageSet>,
}

/// A time zone as a `DateTimeZone` holds it (php-src's
/// `php_timezone_obj`'s `type` and `tzi`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ZoneValue {
    /// `TIMELIB_ZONETYPE_OFFSET`: seconds east of UTC.
    Offset(i64),
    /// `TIMELIB_ZONETYPE_ABBR`.
    Abbr {
        utc_offset: i64,
        dst_flag: i32,
        zone_abbr: String,
    },
    /// `TIMELIB_ZONETYPE_ID`.
    Id(ZoneInfo),
}

impl ZoneValue {
    /// The `timezone_type` php-src shows.
    pub(crate) fn get_zone_type(&self) -> i64 {
        match self {
            ZoneValue::Offset(_) => 1,
            ZoneValue::Abbr { .. } => 2,
            ZoneValue::Id(_) => 3,
        }
    }

    /// php-src's `php_timezone_to_string()`.
    pub(crate) fn get_zone_text(&self) -> String {
        match self {
            ZoneValue::Offset(utc_offset) => date_format::make_offset_text(*utc_offset),
            ZoneValue::Abbr { zone_abbr, .. } => zone_abbr.clone(),
            ZoneValue::Id(zone_info) => zone_info.get_zone_name(),
        }
    }
}

/// The current time: seconds and microseconds since the epoch (php-src's
/// `gettimeofday()`).
pub(crate) fn read_current_time() -> (i64, i64) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed_time) => (
            i64::try_from(elapsed_time.as_secs()).unwrap_or(i64::MAX),
            i64::from(elapsed_time.subsec_micros()),
        ),
        Err(time_error) => {
            let before_epoch = time_error.duration();
            let whole_second = i64::try_from(before_epoch.as_secs()).unwrap_or(i64::MAX);
            let micro_part = i64::from(before_epoch.subsec_micros());
            if micro_part == 0 {
                (-whole_second, 0)
            } else {
                (-whole_second - 1, 1_000_000 - micro_part)
            }
        }
    }
}

/// php-src's `guess_timezone()`: `date_default_timezone_set()`'s zone,
/// else `date.timezone` when it is valid, else UTC.
pub(crate) fn guess_zone_name(native_context: &mut dyn NativeContext) -> String {
    if let Some(zone_name) = &native_context
        .get_extension_state()
        .get_state::<DateState>()
        .default_zone_name
        && !zone_name.is_empty()
    {
        return zone_name.clone();
    }
    if let Some(ini_value) = native_context.read_ini_value("date.timezone")
        && !ini_value.is_empty()
        && check_timezone_id(ini_value.get_byte_slice())
    {
        return ini_value.convert_to_lossy_text();
    }
    "UTC".to_string()
}

/// php-src's `get_timezone_info()`: the default time zone.
pub(crate) fn find_default_zone(
    native_context: &mut dyn NativeContext,
) -> Result<ZoneInfo, NativeError> {
    let zone_name = guess_zone_name(native_context);
    ZoneInfo::find_zone(zone_name.as_bytes()).ok_or_else(|| {
        NativeError::create_throw(
            DATE_ERROR_CLASS,
            "Timezone database is corrupt. Please file a bug report as this should never happen",
        )
    })
}

/// php-src's `update_errors_warnings()`: keeps the parse's messages when
/// it had any.
pub(crate) fn update_last_messages(
    native_context: &mut dyn NativeContext,
    message_set: Option<&ParseMessageSet>,
) {
    let date_state = native_context
        .get_extension_state()
        .get_state::<DateState>();
    date_state.last_message_set = message_set
        .filter(|message_set| {
            !message_set.warning_items.is_empty() || !message_set.error_items.is_empty()
        })
        .cloned();
}

/// php-src's `zval_from_error_container()`: the counts and messages by
/// position, added to `target_array`.
pub(crate) fn add_message_entries(target_array: &mut PhpArray, message_set: &ParseMessageSet) {
    for (count_key, list_key, message_items) in [
        ("warning_count", "warnings", &message_set.warning_items),
        ("error_count", "errors", &message_set.error_items),
    ] {
        target_array.set_value(
            make_text_key(count_key),
            PhpValue::Int(message_items.len() as i64),
        );
        let mut message_array = PhpArray::create_empty();
        for parse_message in message_items {
            message_array.set_value(
                i64::from(parse_message.message_position).into(),
                make_string_value(parse_message.message_text.as_bytes()),
            );
        }
        target_array.set_value(make_text_key(list_key), PhpValue::Array(message_array));
    }
}

/// The text a C `%s` prints for a PHP string: up to its first NUL byte.
pub(crate) fn make_c_style_text(input_bytes: &[u8]) -> String {
    let end_index = input_bytes
        .iter()
        .position(|input_byte| *input_byte == 0)
        .unwrap_or(input_bytes.len());
    String::from_utf8_lossy(&input_bytes[..end_index]).into_owned()
}

/// The first error's position, character (a space for none) and
/// message.
pub(crate) fn describe_first_error(message_set: &ParseMessageSet) -> (i32, char, String) {
    match message_set.error_items.first() {
        Some(parse_message) => (
            parse_message.message_position,
            if parse_message.message_character == 0 {
                ' '
            } else {
                char::from(parse_message.message_character)
            },
            parse_message.message_text.clone(),
        ),
        None => (0, ' ', String::new()),
    }
}

/// php-src's `date_throw_uninitialized_error()`.
pub(crate) fn make_uninitialized_error(
    native_context: &mut dyn NativeContext,
    class_name: &str,
) -> NativeError {
    if INTERNAL_CLASS_ITEMS
        .iter()
        .any(|internal_name| internal_name.eq_ignore_ascii_case(class_name))
    {
        return NativeError::create_throw(
            OBJECT_ERROR_CLASS,
            format!(
                "Object of type {class_name} has not been correctly initialized by calling parent::__construct() in its constructor"
            ),
        );
    }
    let internal_parent = native_context
        .get_engine_inspector()
        .find_class_relation(class_name)
        .and_then(|class_relation| {
            class_relation
                .parent_name_items
                .into_iter()
                .find(|parent_name| {
                    INTERNAL_CLASS_ITEMS.iter().any(|internal_name| {
                        internal_name
                            .as_bytes()
                            .eq_ignore_ascii_case(parent_name.get_byte_slice())
                    })
                })
        });
    match internal_parent {
        Some(parent_name) => NativeError::create_throw(
            OBJECT_ERROR_CLASS,
            format!(
                "Object of type {class_name} (inheriting {}) has not been correctly initialized by calling parent::__construct() in its constructor",
                parent_name.convert_to_lossy_text()
            ),
        ),
        None => NativeError::create_throw(
            OBJECT_ERROR_CLASS,
            format!(
                "Object of type {class_name} not been correctly initialized by calling parent::__construct() in its constructor"
            ),
        ),
    }
}

/// The object a function or method works on, and the index of its first
/// other argument: `$this` for a method, the first argument for its
/// procedural alias (`date_format($object, ...)`).
pub(crate) fn read_subject_object(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, usize), NativeError> {
    if let Some(this_object) = native_context.get_this_object() {
        return Ok((this_object, 0));
    }
    match native_context.read_argument(0).resolve_reference() {
        PhpValue::Object(object_handle) => Ok((object_handle, 1)),
        _ => Err(NativeError::create_throw(
            "Error",
            "Using $this when not in object context",
        )),
    }
}

/// An object argument (already type-checked by the stub).
pub(crate) fn read_object_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Option<ObjectHandle> {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Object(object_handle) => Some(object_handle),
        _ => None,
    }
}

/// The class a static factory creates: the called class (`static`), or
/// `default_class` for the procedural function.
pub(crate) fn find_created_class(
    native_context: &mut dyn NativeContext,
    default_class: &str,
) -> String {
    native_context.get_called_class_name().map_or_else(
        || default_class.to_string(),
        |class_name| class_name.convert_to_lossy_text(),
    )
}

/// Copies the properties of `source_object` into `target_object`, as
/// php-src's `zend_objects_clone_members()` does for a clone.
pub(crate) fn copy_object_properties(source_object: &ObjectHandle, target_object: &ObjectHandle) {
    let source_table = source_object.get_property_table();
    target_object.update_property_table(|target_table| {
        for (property_key, property_value) in source_table.iterate_entry_items() {
            target_table.set_value(property_key, property_value.resolve_reference());
        }
    });
}

/// The string-keyed entries of `source_array` that `__unserialize()`
/// restores as properties, leaving out the class's own keys and
/// references (php-src's `restore_custom_*_properties()`).
pub(crate) fn restore_custom_properties(
    native_context: &mut dyn NativeContext,
    target_object: &ObjectHandle,
    source_array: &PhpArray,
    internal_key_items: &[&str],
) -> Result<(), NativeError> {
    let mut custom_array = PhpArray::create_empty();
    for (property_key, property_value) in source_array.iterate_entry_items() {
        let nphp_ext_api::ArrayKey::String(key_text) = &property_key else {
            continue;
        };
        // php-src skips references; nphp's `unserialize()` hands
        // `__unserialize()` every value as a reference, so they are read
        // through instead.
        if internal_key_items
            .iter()
            .any(|internal_key| internal_key.as_bytes() == key_text.get_byte_slice())
        {
            continue;
        }
        // php-src's `update_property()`: a private property of a class
        // that doesn't exist is dropped.
        let key_bytes = key_text.get_byte_slice();
        if key_bytes.first() == Some(&0) {
            let class_part = key_bytes[1..]
                .split(|key_byte| *key_byte == 0)
                .next()
                .unwrap_or_default();
            if class_part != b"*"
                && native_context
                    .find_class_name(&String::from_utf8_lossy(class_part), true)
                    .is_none()
            {
                continue;
            }
        }
        custom_array.set_value(property_key.clone(), property_value.resolve_reference());
    }
    if custom_array.is_empty() {
        return Ok(());
    }
    native_context.load_object_properties(target_object, &custom_array)
}

/// A string array key (property names are never numeric).
pub(crate) fn make_text_key(key_text: &str) -> nphp_ext_api::ArrayKey {
    nphp_ext_api::ArrayKey::String(PhpString::from(key_text))
}

/// `$name => $value` entries for a PHP array with string keys.
pub(crate) fn set_string_entry(
    target_array: &mut PhpArray,
    entry_key: &str,
    entry_value: PhpValue,
) {
    target_array.set_value(make_text_key(entry_key), entry_value);
}

/// php-src's `add_common_properties()`: the object's properties not
/// already in `target_array`.
pub(crate) fn add_common_properties(target_array: &mut PhpArray, source_object: &ObjectHandle) {
    for (property_key, property_value) in source_object.get_property_table().iterate_entry_items() {
        if matches!(property_value, PhpValue::Uninitialized)
            || target_array.contains_key(&property_key)
        {
            continue;
        }
        target_array.set_value(property_key, property_value.clone());
    }
}
