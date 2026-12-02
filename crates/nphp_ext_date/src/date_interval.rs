//! `DateInterval` and `date_interval_*()`, following php-src's
//! `php_date.c`.
//!
//! php-src computes the properties `y`, `m`, `d`, `h`, `i`, `s`, `f`,
//! `invert` and `days` from the interval in its property handlers. nphp
//! keeps them in the property table instead, written whenever the
//! interval changes, and reads back the ones PHP code changed before the
//! interval is used.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult,
    ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue, RuntimeDiagnostic,
    make_string_value,
};
use nphp_timelib_sys::TIMELIB_UNSET;

use crate::date_format::format_interval;
use crate::timelib_bridge::{IntervalFieldSet, parse_interval_text, parse_time_text};
use crate::{
    INTERVAL_CLASS, MALFORMED_INTERVAL_EXCEPTION_CLASS, add_common_properties,
    describe_first_error, make_c_style_text, make_text_key, make_uninitialized_error,
    read_subject_object, restore_custom_properties,
};

pub(crate) const INTERVAL_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    (
        "date_interval_create_from_date_string",
        run_create_from_date_string_function,
    ),
    ("date_interval_format", run_interval_format),
];

pub(crate) const INTERVAL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (INTERVAL_CLASS, "__construct", run_interval_construct),
    (
        INTERVAL_CLASS,
        "createFromDateString",
        run_create_from_date_string_method,
    ),
    (INTERVAL_CLASS, "format", run_interval_format),
    (INTERVAL_CLASS, "__serialize", run_interval_serialize),
    (INTERVAL_CLASS, "__unserialize", run_interval_unserialize),
    (INTERVAL_CLASS, "__wakeup", run_interval_wakeup),
    (INTERVAL_CLASS, "__set_state", run_interval_set_state),
];

/// php-src's `PHP_DATE_CIVIL` and `PHP_DATE_WALL`.
pub(crate) const CIVIL_INTERVAL: i64 = 1;
const WALL_INTERVAL: i64 = 2;

/// The keys of the interval itself (php-src's
/// `date_interval_is_internal_property()`).
const INTERVAL_INTERNAL_KEY_ITEMS: &[&str] = &[
    "date_string",
    "from_string",
    "y",
    "m",
    "d",
    "h",
    "i",
    "s",
    "f",
    "invert",
    "days",
];

/// An initialized interval (php-src's `php_interval_obj` without the
/// object).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct IntervalState {
    pub(crate) interval_fields: IntervalFieldSet,
    pub(crate) civil_or_wall: i64,
    pub(crate) from_string: bool,
    pub(crate) date_string: Option<PhpString>,
}

impl IntervalState {
    pub(crate) fn create_civil(interval_fields: IntervalFieldSet) -> IntervalState {
        IntervalState {
            interval_fields,
            civil_or_wall: CIVIL_INTERVAL,
            from_string: false,
            date_string: None,
        }
    }

    /// An interval made outside `DateInterval`'s own code (`DatePeriod`'s),
    /// whose kind php-src leaves at zero.
    pub(crate) fn create_plain(interval_fields: IntervalFieldSet) -> IntervalState {
        IntervalState {
            interval_fields,
            civil_or_wall: 0,
            from_string: false,
            date_string: None,
        }
    }

    pub(crate) fn is_wall_interval(&self) -> bool {
        self.civil_or_wall == WALL_INTERVAL
    }

    /// php-src's `date_interval_object_to_hash()`.
    fn collect_entry_items(&self) -> Vec<(&'static str, PhpValue)> {
        if self.from_string {
            return vec![
                ("from_string", PhpValue::Bool(true)),
                (
                    "date_string",
                    PhpValue::String(self.date_string.clone().unwrap_or_default()),
                ),
            ];
        }
        let interval_fields = &self.interval_fields;
        vec![
            ("y", PhpValue::Int(interval_fields.year_number)),
            ("m", PhpValue::Int(interval_fields.month_number)),
            ("d", PhpValue::Int(interval_fields.day_number)),
            ("h", PhpValue::Int(interval_fields.hour_number)),
            ("i", PhpValue::Int(interval_fields.minute_number)),
            ("s", PhpValue::Int(interval_fields.second_number)),
            (
                "f",
                PhpValue::Float(interval_fields.microsecond_number as f64 / 1_000_000.0),
            ),
            (
                "invert",
                PhpValue::Int(i64::from(interval_fields.invert_flag)),
            ),
            (
                "days",
                if interval_fields.day_total != TIMELIB_UNSET {
                    PhpValue::Int(interval_fields.day_total)
                } else {
                    PhpValue::Bool(false)
                },
            ),
            ("from_string", PhpValue::Bool(false)),
        ]
    }
}

/// The Rust data of a `DateInterval`: no interval until the constructor
/// ran.
pub(crate) struct IntervalPayload {
    state_cell: RefCell<Option<IntervalState>>,
}

impl ObjectPayload for IntervalPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(IntervalPayload {
            state_cell: RefCell::new(self.state_cell.borrow().clone()),
        }))
    }

    /// php-src's `date_interval_read_property()` for the fields an
    /// interval made from a string doesn't show.
    fn read_missing_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        let state_guard = self.state_cell.borrow();
        let interval_state = state_guard.as_ref()?;
        let interval_fields = &interval_state.interval_fields;
        let field_value = match property_name.get_byte_slice() {
            b"y" => interval_fields.year_number,
            b"m" => interval_fields.month_number,
            b"d" => interval_fields.day_number,
            b"h" => interval_fields.hour_number,
            b"i" => interval_fields.minute_number,
            b"s" => interval_fields.second_number,
            b"f" => {
                return Some(PhpValue::Float(
                    interval_fields.microsecond_number as f64 / 1_000_000.0,
                ));
            }
            b"invert" => i64::from(interval_fields.invert_flag),
            b"days" => interval_fields.day_total,
            _ => return None,
        };
        Some(if field_value == TIMELIB_UNSET {
            PhpValue::Bool(false)
        } else {
            PhpValue::Int(field_value)
        })
    }

    /// php-src's `date_interval_compare_objects()`: intervals don't
    /// compare.
    fn compare_payload(
        &self,
        other_payload: &dyn ObjectPayload,
        diagnostic_items: &mut Vec<RuntimeDiagnostic>,
    ) -> Option<i32> {
        other_payload.as_any().downcast_ref::<IntervalPayload>()?;
        diagnostic_items.push(RuntimeDiagnostic::create_warning(
            "Cannot compare DateInterval objects",
        ));
        Some(1)
    }
}

pub(crate) fn create_interval_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(IntervalPayload {
        state_cell: RefCell::new(None),
    })
}

fn read_interval_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<IntervalPayload>())
}

fn downcast_interval(native_payload: &Rc<dyn ObjectPayload>) -> &IntervalPayload {
    native_payload
        .as_any()
        .downcast_ref::<IntervalPayload>()
        .expect("read_interval_payload keeps only interval payloads")
}

/// Stores the interval and writes its properties.
pub(crate) fn store_interval_state(object_handle: &ObjectHandle, interval_state: IntervalState) {
    let entry_items = interval_state.collect_entry_items();
    match read_interval_payload(object_handle) {
        Some(native_payload) => {
            *downcast_interval(&native_payload).state_cell.borrow_mut() = Some(interval_state);
        }
        None => object_handle.set_native_payload(Rc::new(IntervalPayload {
            state_cell: RefCell::new(Some(interval_state)),
        })),
    }
    object_handle.update_property_table(|property_table| {
        // The entries of the other kind of interval go away.
        for stale_key in INTERVAL_INTERNAL_KEY_ITEMS {
            if !entry_items
                .iter()
                .any(|(entry_key, _)| entry_key == stale_key)
            {
                property_table.remove_value(&make_text_key(stale_key));
            }
        }
        for (entry_key, entry_value) in entry_items {
            property_table.set_value(make_text_key(entry_key), entry_value);
        }
    });
}

/// The interval of an object, with the property changes PHP code made
/// (php-src's `write_property` handler); `None` when it was never
/// constructed.
pub(crate) fn read_interval_state(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
) -> Option<IntervalState> {
    let native_payload = read_interval_payload(object_handle)?;
    let mut interval_state = downcast_interval(&native_payload)
        .state_cell
        .borrow()
        .clone()?;
    if interval_state.from_string {
        return Some(interval_state);
    }
    let property_table = object_handle.get_property_table();
    let read_property = |property_name: &str| {
        property_table
            .get_value(&make_text_key(property_name))
            .map(PhpValue::resolve_reference)
    };
    let interval_fields = &mut interval_state.interval_fields;
    for (property_name, field_slot) in [
        ("y", &mut interval_fields.year_number),
        ("m", &mut interval_fields.month_number),
        ("d", &mut interval_fields.day_number),
        ("h", &mut interval_fields.hour_number),
        ("i", &mut interval_fields.minute_number),
        ("s", &mut interval_fields.second_number),
    ] {
        match read_property(property_name) {
            Some(PhpValue::Int(int_value)) => *field_slot = int_value,
            Some(other_value) => *field_slot = native_context.convert_to_int(&other_value),
            None => {}
        }
    }
    match read_property("f") {
        Some(PhpValue::Float(float_value))
            if float_value == interval_fields.microsecond_number as f64 / 1_000_000.0 => {}
        Some(other_value) => {
            let float_value = native_context.convert_to_float(&other_value);
            interval_fields.microsecond_number =
                native_context.convert_to_int(&PhpValue::Float(float_value * 1_000_000.0));
        }
        None => {}
    }
    match read_property("invert") {
        Some(PhpValue::Int(int_value)) => interval_fields.invert_flag = int_value as i32,
        Some(other_value) => {
            interval_fields.invert_flag = native_context.convert_to_int(&other_value) as i32;
        }
        None => {}
    }
    Some(interval_state)
}

/// A new `DateInterval` holding `interval_state`.
pub(crate) fn create_interval_object(
    native_context: &mut dyn NativeContext,
    interval_state: IntervalState,
) -> Result<ObjectHandle, NativeError> {
    let interval_object = native_context.create_bare_object(INTERVAL_CLASS)?;
    store_interval_state(&interval_object, interval_state);
    Ok(interval_object)
}

/// The interval of `$this` or of the procedural function's first
/// argument; php-src's error when it was never constructed.
fn read_subject_interval(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, IntervalState, usize), NativeError> {
    let (interval_object, argument_offset) = read_subject_object(native_context)?;
    match read_interval_state(native_context, &interval_object) {
        Some(interval_state) => Ok((interval_object, interval_state, argument_offset)),
        None => Err(make_uninitialized_error(
            native_context,
            &interval_object.get_class_name().convert_to_lossy_text(),
        )),
    }
}

/// `DateInterval::__construct(string $duration)` (php-src's
/// `date_interval_initialize()`).
fn run_interval_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let duration_text = native_context.read_string_argument(0);
    let shown_text = make_c_style_text(duration_text.get_byte_slice());
    let mut parse_result = parse_interval_text(duration_text.get_byte_slice());
    if !parse_result.message_set.error_items.is_empty() {
        return Err(NativeError::create_throw(
            MALFORMED_INTERVAL_EXCEPTION_CLASS,
            format!("Unknown or bad format ({shown_text})"),
        ));
    }
    let interval_fields = match (
        parse_result.period_fields,
        parse_result.begin_time.as_mut(),
        parse_result.end_time.as_mut(),
    ) {
        (Some(period_fields), _, _) => period_fields,
        (None, Some(begin_time), Some(end_time)) => {
            begin_time.update_timestamp(None);
            end_time.update_timestamp(None);
            begin_time.diff_time(end_time)
        }
        _ => {
            return Err(NativeError::create_throw(
                MALFORMED_INTERVAL_EXCEPTION_CLASS,
                format!("Failed to parse interval ({shown_text})"),
            ));
        }
    };
    store_interval_state(
        &this_object,
        IntervalState {
            interval_fields,
            civil_or_wall: WALL_INTERVAL,
            from_string: false,
            date_string: None,
        },
    );
    Ok(PhpValue::Null)
}

/// php-src's `date_interval_create_from_date_string()` and
/// `DateInterval::createFromDateString()`: the interval, or the message.
fn create_from_date_string(
    native_context: &mut dyn NativeContext,
) -> Result<Result<ObjectHandle, String>, NativeError> {
    let time_text = native_context.read_string_argument(0);
    let shown_text = make_c_style_text(time_text.get_byte_slice());
    let (parsed_time, message_set) = parse_time_text(time_text.get_byte_slice(), None);
    if !message_set.error_items.is_empty() {
        let (error_position, error_char, error_text) = describe_first_error(&message_set);
        return Ok(Err(format!(
            "Unknown or bad format ({shown_text}) at position {error_position} ({error_char}): {error_text}"
        )));
    }
    let field_set = parsed_time.read_fields();
    if field_set.have_date != 0 || field_set.have_time != 0 || field_set.have_zone != 0 {
        return Ok(Err(format!(
            "String '{shown_text}' contains non-relative elements"
        )));
    }
    let interval_object = create_interval_object(
        native_context,
        IntervalState {
            interval_fields: parsed_time.read_relative(),
            civil_or_wall: CIVIL_INTERVAL,
            from_string: true,
            date_string: Some(time_text),
        },
    )?;
    Ok(Ok(interval_object))
}

/// `date_interval_create_from_date_string()`: a warning and false for a
/// bad string.
fn run_create_from_date_string_function(native_context: &mut dyn NativeContext) -> NativeResult {
    match create_from_date_string(native_context)? {
        Ok(interval_object) => Ok(PhpValue::Object(interval_object)),
        Err(warning_text) => {
            native_context.report_warning(&warning_text);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `DateInterval::createFromDateString()`.
fn run_create_from_date_string_method(native_context: &mut dyn NativeContext) -> NativeResult {
    match create_from_date_string(native_context)? {
        Ok(interval_object) => Ok(PhpValue::Object(interval_object)),
        Err(exception_text) => Err(NativeError::create_throw(
            MALFORMED_INTERVAL_EXCEPTION_CLASS,
            exception_text,
        )),
    }
}

/// `date_interval_format()` and `format()`.
fn run_interval_format(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, interval_state, argument_offset) = read_subject_interval(native_context)?;
    let format_text = native_context.read_string_argument(argument_offset);
    Ok(make_string_value(&format_interval(
        format_text.get_byte_slice(),
        &interval_state.interval_fields,
    )))
}

/// `DateInterval::__serialize()`.
fn run_interval_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, interval_state, _) = read_subject_interval(native_context)?;
    let mut result_array = PhpArray::create_empty();
    for (entry_key, entry_value) in interval_state.collect_entry_items() {
        result_array.set_value(make_text_key(entry_key), entry_value);
    }
    add_common_properties(&mut result_array, &this_object);
    Ok(PhpValue::Array(result_array))
}

/// C's `strtoll(text, NULL, 10)`: leading space, a sign and digits,
/// saturating.
fn parse_leading_integer(input_bytes: &[u8]) -> i64 {
    let mut byte_index = 0;
    while byte_index < input_bytes.len()
        && matches!(
            input_bytes[byte_index],
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c
        )
    {
        byte_index += 1;
    }
    let mut is_negative = false;
    if byte_index < input_bytes.len() && matches!(input_bytes[byte_index], b'+' | b'-') {
        is_negative = input_bytes[byte_index] == b'-';
        byte_index += 1;
    }
    let mut parsed_value: i128 = 0;
    while byte_index < input_bytes.len() && input_bytes[byte_index].is_ascii_digit() {
        parsed_value = (parsed_value * 10 + i128::from(input_bytes[byte_index] - b'0'))
            .min(i128::from(i64::MAX) + 1);
        byte_index += 1;
    }
    if is_negative {
        parsed_value = -parsed_value;
    }
    parsed_value.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// Whether a value is a scalar or null (`Z_TYPE_P(z) <= IS_STRING`).
fn is_scalar_entry(entry_value: &PhpValue) -> bool {
    matches!(
        entry_value,
        PhpValue::Null
            | PhpValue::Bool(_)
            | PhpValue::Int(_)
            | PhpValue::Float(_)
            | PhpValue::String(_)
    )
}

/// php-src's `php_date_interval_initialize_from_hash()`.
fn initialize_from_array(
    native_context: &mut dyn NativeContext,
    source_array: &PhpArray,
) -> Result<IntervalState, NativeError> {
    let read_entry = |entry_key: &str| {
        source_array
            .get_value(&ArrayKey::create_from_string(PhpString::from(entry_key)))
            .map(PhpValue::resolve_reference)
    };
    if let Some(PhpValue::String(date_text)) = read_entry("date_string") {
        let (parsed_time, message_set) = parse_time_text(date_text.get_byte_slice(), None);
        if !message_set.error_items.is_empty() {
            let (error_position, error_char, error_text) = describe_first_error(&message_set);
            return Err(NativeError::create_throw(
                "Error",
                format!(
                    "Unknown or bad format ({}) at position {error_position} ({error_char}) while unserializing: {error_text}",
                    make_c_style_text(date_text.get_byte_slice())
                ),
            ));
        }
        return Ok(IntervalState {
            interval_fields: parsed_time.read_relative(),
            civil_or_wall: CIVIL_INTERVAL,
            from_string: true,
            date_string: Some(date_text),
        });
    }
    let read_long_entry =
        |native_context: &mut dyn NativeContext, entry_key: &str, default_value: i64| {
            match read_entry(entry_key) {
                Some(entry_value) if is_scalar_entry(&entry_value) => {
                    native_context.convert_to_int(&entry_value)
                }
                _ => default_value,
            }
        };
    let mut interval_fields = IntervalFieldSet {
        year_number: read_long_entry(native_context, "y", -1),
        month_number: read_long_entry(native_context, "m", -1),
        day_number: read_long_entry(native_context, "d", -1),
        hour_number: read_long_entry(native_context, "h", -1),
        minute_number: read_long_entry(native_context, "i", -1),
        second_number: read_long_entry(native_context, "s", -1),
        ..IntervalFieldSet::default()
    };
    if let Some(entry_value) = read_entry("f") {
        let float_value = native_context.convert_to_float(&entry_value);
        interval_fields.microsecond_number =
            native_context.convert_to_int(&PhpValue::Float(float_value * 1_000_000.0));
    }
    interval_fields.weekday_number = read_long_entry(native_context, "weekday", -1) as i32;
    interval_fields.weekday_behavior =
        read_long_entry(native_context, "weekday_behavior", -1) as i32;
    interval_fields.first_last_day_of =
        read_long_entry(native_context, "first_last_day_of", -1) as i32;
    interval_fields.invert_flag = read_long_entry(native_context, "invert", 0) as i32;
    let read_long_text = |native_context: &mut dyn NativeContext, entry_value: &PhpValue| {
        native_context
            .convert_to_string(entry_value)
            .map(|entry_text| parse_leading_integer(entry_text.get_byte_slice()))
    };
    interval_fields.day_total = match read_entry("days") {
        Some(PhpValue::Bool(false)) => TIMELIB_UNSET,
        Some(entry_value) if is_scalar_entry(&entry_value) => {
            read_long_text(native_context, &entry_value)?
        }
        _ => -1,
    };
    interval_fields.special_type = read_long_entry(native_context, "special_type", 0) as u32;
    interval_fields.special_amount = match read_entry("special_amount") {
        Some(entry_value) if is_scalar_entry(&entry_value) => {
            read_long_text(native_context, &entry_value)?
        }
        _ => -1,
    };
    interval_fields.have_weekday_relative =
        read_long_entry(native_context, "have_weekday_relative", 0) as u32;
    interval_fields.have_special_relative =
        read_long_entry(native_context, "have_special_relative", 0) as u32;
    let civil_or_wall = match read_entry("civil_or_wall") {
        Some(entry_value) => native_context.convert_to_int(&entry_value),
        None => CIVIL_INTERVAL,
    };
    Ok(IntervalState {
        interval_fields,
        civil_or_wall,
        from_string: false,
        date_string: None,
    })
}

/// `DateInterval::__set_state(array $array)`.
fn run_interval_set_state(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let interval_object = native_context.create_bare_object(INTERVAL_CLASS)?;
    let interval_state = initialize_from_array(native_context, &source_array)?;
    store_interval_state(&interval_object, interval_state);
    Ok(PhpValue::Object(interval_object))
}

/// `DateInterval::__unserialize(array $data)`.
fn run_interval_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let source_array = native_context.read_array_argument(0);
    let interval_state = initialize_from_array(native_context, &source_array)?;
    store_interval_state(&this_object, interval_state);
    restore_custom_properties(
        native_context,
        &this_object,
        &source_array,
        INTERVAL_INTERNAL_KEY_ITEMS,
    )?;
    Ok(PhpValue::Null)
}

/// `DateInterval::__wakeup()`.
fn run_interval_wakeup(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let property_table = this_object.get_property_table();
    let interval_state = initialize_from_array(native_context, &property_table)?;
    store_interval_state(&this_object, interval_state);
    Ok(PhpValue::Null)
}
