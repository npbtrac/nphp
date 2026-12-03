//! `DatePeriod`, following php-src's `php_date.c`: its constructors, its
//! iteration (php-src's `date_period_it_*`) and its serialization.
//!
//! php-src computes the properties (`start`, `current`, `end`, ...) in its
//! property handlers, making new objects at each read; so does nphp,
//! through the payload's `read_missing_property()` and
//! `collect_added_property_items()`.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, InternalIteratorPayload, IterationCursor, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpString, PhpValue, create_internal_iterator,
};

use crate::date_interval::{
    IntervalState, create_interval_object, read_interval_state, store_interval_state,
};
use crate::date_time::{clone_object_time, create_date_object, store_object_time};
use crate::timelib_bridge::{IntervalFieldSet, TimeHolder, parse_interval_text};
use crate::{
    DATE_CLASS, IMMUTABLE_CLASS, INTERFACE_CLASS, INTERVAL_CLASS, MALFORMED_PERIOD_EXCEPTION_CLASS,
    MALFORMED_STRING_EXCEPTION_CLASS, PERIOD_CLASS, add_common_properties, find_created_class,
    make_c_style_text, make_text_key, make_uninitialized_error, read_subject_object,
    restore_custom_properties,
};

pub(crate) const PERIOD_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        PERIOD_CLASS,
        "createFromISO8601String",
        run_create_from_iso_string,
    ),
    (PERIOD_CLASS, "__construct", run_period_construct),
    (PERIOD_CLASS, "getStartDate", run_get_start_date),
    (PERIOD_CLASS, "getEndDate", run_get_end_date),
    (PERIOD_CLASS, "getDateInterval", run_get_date_interval),
    (PERIOD_CLASS, "getRecurrences", run_get_recurrences),
    (PERIOD_CLASS, "__serialize", run_period_serialize),
    (PERIOD_CLASS, "__unserialize", run_period_unserialize),
    (PERIOD_CLASS, "__wakeup", run_period_wakeup),
    (PERIOD_CLASS, "__set_state", run_period_set_state),
    (PERIOD_CLASS, "getIterator", run_get_iterator),
];

/// php-src's `PHP_DATE_PERIOD_EXCLUDE_START_DATE` and
/// `PHP_DATE_PERIOD_INCLUDE_END_DATE`.
const EXCLUDE_START_OPTION: i64 = 0x0001;
const INCLUDE_END_OPTION: i64 = 0x0002;

/// `INT_MAX - 8`.
const MAX_RECURRENCE_COUNT: i64 = i32::MAX as i64 - 8;

/// The properties of the period itself.
const PERIOD_INTERNAL_KEY_ITEMS: &[&str] = &[
    "start",
    "current",
    "end",
    "interval",
    "recurrences",
    "include_start_date",
    "include_end_date",
];

/// php-src's `php_period_obj`.
#[derive(Default)]
struct PeriodState {
    start_time: Option<TimeHolder>,
    start_class: Option<String>,
    current_time: Option<TimeHolder>,
    end_time: Option<TimeHolder>,
    interval_fields: Option<IntervalFieldSet>,
    recurrence_count: i64,
    is_initialized: bool,
    include_start_date: bool,
    include_end_date: bool,
}

impl PeriodState {
    fn clone_state(&self) -> PeriodState {
        PeriodState {
            start_time: self.start_time.as_ref().map(TimeHolder::clone_time),
            start_class: self.start_class.clone(),
            current_time: self.current_time.as_ref().map(TimeHolder::clone_time),
            end_time: self.end_time.as_ref().map(TimeHolder::clone_time),
            interval_fields: self.interval_fields,
            recurrence_count: self.recurrence_count,
            is_initialized: self.is_initialized,
            include_start_date: self.include_start_date,
            include_end_date: self.include_end_date,
        }
    }
}

/// The Rust data of a `DatePeriod`.
pub(crate) struct PeriodPayload {
    state_cell: RefCell<PeriodState>,
}

impl ObjectPayload for PeriodPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        Some(Rc::new(PeriodPayload {
            state_cell: RefCell::new(self.state_cell.borrow().clone_state()),
        }))
    }

    fn collect_added_property_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        let period_state = self.state_cell.borrow();
        if !period_state.is_initialized {
            return Vec::new();
        }
        collect_period_entry_items(&period_state)
    }

    fn read_missing_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        let period_state = self.state_cell.try_borrow().ok()?;
        read_period_property(&period_state, property_name.get_byte_slice())
    }

    /// php-src's `date_period_write_property()`,
    /// `date_period_get_property_ptr_ptr()` and
    /// `date_period_unset_property()`.
    fn describe_property_write_error(
        &self,
        property_name: &PhpString,
        is_unset: bool,
        class_name: &str,
    ) -> Option<String> {
        let name_text = property_name.convert_to_lossy_text();
        if !PERIOD_INTERNAL_KEY_ITEMS.contains(&name_text.as_str()) {
            return None;
        }
        Some(if is_unset {
            format!("Cannot unset {class_name}::${name_text}")
        } else {
            format!("Cannot modify readonly property DatePeriod::${name_text}")
        })
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(InternalIteratorPayload::create_payload(Box::new(
            PeriodCursor {
                period_object: object_handle.clone(),
                current_index: 0,
            },
        )))
    }
}

pub(crate) fn create_period_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(PeriodPayload {
        state_cell: RefCell::new(PeriodState::default()),
    })
}

/// Runs `use_state` on the period's state.
fn with_period_state<ResultType>(
    period_object: &ObjectHandle,
    use_state: impl FnOnce(&mut PeriodState) -> ResultType,
) -> ResultType {
    let native_payload = match period_object
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<PeriodPayload>())
    {
        Some(native_payload) => native_payload,
        None => {
            let new_payload = create_period_payload();
            period_object.set_native_payload(new_payload.clone());
            new_payload
        }
    };
    let period_payload = native_payload
        .as_any()
        .downcast_ref::<PeriodPayload>()
        .expect("filtered to period payloads");
    let mut state_guard = period_payload.state_cell.borrow_mut();
    use_state(&mut state_guard)
}

/// php-src's `date_period_advance()`.
fn advance_period_time(period_time: &mut TimeHolder, interval_fields: &IntervalFieldSet) {
    period_time.update_fields(|field_set| {
        field_set.have_relative = 1;
        field_set.sse_uptodate = 0;
    });
    period_time.write_relative(interval_fields);
    period_time.update_timestamp(None);
    period_time.update_from_timestamp();
}

/// php-src's `get_base_date_class()`: `DateTime` or `DateTimeImmutable`
/// for the start date's class.
fn find_base_date_class(native_context: &mut dyn NativeContext, start_class: &str) -> String {
    for base_class in [DATE_CLASS, IMMUTABLE_CLASS] {
        if start_class.eq_ignore_ascii_case(base_class) {
            return base_class.to_string();
        }
    }
    let parent_name_items = native_context
        .get_engine_inspector()
        .find_class_relation(start_class)
        .map(|class_relation| class_relation.parent_name_items)
        .unwrap_or_default();
    for parent_name in parent_name_items {
        for base_class in [DATE_CLASS, IMMUTABLE_CLASS] {
            if parent_name
                .get_byte_slice()
                .eq_ignore_ascii_case(base_class.as_bytes())
            {
                return base_class.to_string();
            }
        }
    }
    start_class.to_string()
}

/// A new object of `class_name` holding a copy of `period_time`, made
/// the way php-src's `create_date_period_datetime()` makes one each time a
/// property is read (no constructor, no default properties).
fn make_period_date_value(class_name: &str, period_time: Option<&TimeHolder>) -> PhpValue {
    match period_time {
        Some(period_time) => {
            let date_object = ObjectHandle::create_object(PhpString::from(class_name), false);
            store_object_time(&date_object, Some(period_time.clone_time()));
            PhpValue::Object(date_object)
        }
        None => PhpValue::Null,
    }
}

/// php-src's `create_date_period_interval()`.
fn make_period_interval_value(interval_fields: Option<&IntervalFieldSet>) -> PhpValue {
    match interval_fields {
        Some(interval_fields) => {
            let interval_object =
                ObjectHandle::create_object(PhpString::from(INTERVAL_CLASS), false);
            store_interval_state(
                &interval_object,
                IntervalState::create_plain(*interval_fields),
            );
            PhpValue::Object(interval_object)
        }
        None => PhpValue::Null,
    }
}

/// One of the period's properties (php-src's
/// `date_period_read_property()`), `None` for any other name.
fn read_period_property(period_state: &PeriodState, property_name: &[u8]) -> Option<PhpValue> {
    let date_class = period_state.start_class.as_deref().unwrap_or(DATE_CLASS);
    Some(match property_name {
        b"start" => make_period_date_value(date_class, period_state.start_time.as_ref()),
        b"current" => make_period_date_value(date_class, period_state.current_time.as_ref()),
        b"end" => make_period_date_value(date_class, period_state.end_time.as_ref()),
        b"interval" => make_period_interval_value(period_state.interval_fields.as_ref()),
        b"recurrences" => PhpValue::Int(period_state.recurrence_count),
        b"include_start_date" => PhpValue::Bool(period_state.include_start_date),
        b"include_end_date" => PhpValue::Bool(period_state.include_end_date),
        _ => return None,
    })
}

/// php-src's `date_period_object_to_hash()`.
fn collect_period_entry_items(period_state: &PeriodState) -> Vec<(ArrayKey, PhpValue)> {
    PERIOD_INTERNAL_KEY_ITEMS
        .iter()
        .filter_map(|property_name| {
            read_period_property(period_state, property_name.as_bytes())
                .map(|property_value| (make_text_key(property_name), property_value))
        })
        .collect()
}

/// php-src's `date_period_init_iso8601_string()`.
fn initialize_from_iso_string(
    native_context: &mut dyn NativeContext,
    period_object: &ObjectHandle,
    base_class: &str,
    iso_text: &[u8],
) -> Result<i64, NativeError> {
    let shown_text = make_c_style_text(iso_text);
    let parse_result = parse_interval_text(iso_text);
    if !parse_result.message_set.error_items.is_empty() {
        return Err(NativeError::create_throw(
            MALFORMED_PERIOD_EXCEPTION_CLASS,
            format!("Unknown or bad format ({shown_text})"),
        ));
    }
    let function_name = native_context.get_function_name();
    let missing_part = if parse_result.begin_time.is_none() {
        Some("a start date")
    } else if parse_result.period_fields.is_none() {
        Some("an interval")
    } else if parse_result.end_time.is_none() && parse_result.recurrence_count == 0 {
        Some("an end date or a recurrence count")
    } else {
        None
    };
    if let Some(missing_part) = missing_part {
        return Err(NativeError::create_throw(
            MALFORMED_PERIOD_EXCEPTION_CLASS,
            format!(
                "{function_name}(): ISO interval must contain {missing_part}, \"{shown_text}\" given"
            ),
        ));
    }
    let mut start_time = parse_result.begin_time;
    let mut end_time = parse_result.end_time;
    if let Some(start_time) = start_time.as_mut() {
        start_time.update_timestamp(None);
    }
    if let Some(end_time) = end_time.as_mut() {
        end_time.update_timestamp(None);
    }
    with_period_state(period_object, |period_state| {
        period_state.start_time = start_time;
        period_state.end_time = end_time;
        period_state.interval_fields = parse_result.period_fields;
        period_state.start_class = Some(base_class.to_string());
    });
    Ok(i64::from(parse_result.recurrence_count))
}

/// php-src's `date_period_init_finish()`.
fn finish_initialization(
    native_context: &mut dyn NativeContext,
    period_object: &ObjectHandle,
    option_flags: i64,
    recurrence_count: i64,
) -> Result<(), NativeError> {
    let function_name = native_context.get_function_name();
    let has_end = with_period_state(period_object, |period_state| {
        period_state.end_time.is_some()
    });
    if !has_end && !(1..=MAX_RECURRENCE_COUNT).contains(&recurrence_count) {
        return Err(NativeError::create_throw(
            MALFORMED_PERIOD_EXCEPTION_CLASS,
            format!(
                "{function_name}(): Recurrence count must be greater or equal to 1 and lower than {}",
                MAX_RECURRENCE_COUNT + 1
            ),
        ));
    }
    let include_start_date = option_flags & EXCLUDE_START_OPTION == 0;
    let include_end_date = option_flags & INCLUDE_END_OPTION != 0;
    let total_count =
        recurrence_count + i64::from(include_start_date) + i64::from(include_end_date);
    if total_count > MAX_RECURRENCE_COUNT {
        return Err(NativeError::create_throw(
            MALFORMED_STRING_EXCEPTION_CLASS,
            format!(
                "{function_name}(): Recurrence count must be greater or equal to 1 and lower than {} (including options)",
                MAX_RECURRENCE_COUNT + 1
            ),
        ));
    }
    with_period_state(period_object, |period_state| {
        period_state.include_start_date = include_start_date;
        period_state.include_end_date = include_end_date;
        period_state.recurrence_count = i64::from(total_count as i32);
        period_state.is_initialized = true;
    });
    Ok(())
}

/// `DatePeriod::createFromISO8601String(string $specification, int
/// $options = 0)`.
fn run_create_from_iso_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let iso_text = native_context.read_string_argument(0);
    let option_flags = native_context.read_int_argument(1);
    let class_name = find_created_class(native_context, PERIOD_CLASS);
    let period_object = native_context.create_bare_object(&class_name)?;
    let recurrence_count = initialize_from_iso_string(
        native_context,
        &period_object,
        IMMUTABLE_CLASS,
        iso_text.get_byte_slice(),
    )?;
    finish_initialization(
        native_context,
        &period_object,
        option_flags,
        recurrence_count,
    )?;
    Ok(PhpValue::Object(period_object))
}

/// How `DatePeriod::__construct()` was called (php-src tries three
/// parameter lists in turn).
enum ConstructForm {
    Recurrences(ObjectHandle, ObjectHandle, i64, i64),
    EndDate(ObjectHandle, ObjectHandle, ObjectHandle, i64),
    IsoString(PhpString, i64),
}

/// An argument as zpp's `l` reads it quietly: `None` when it isn't an
/// int.
fn read_quiet_int(argument_value: &PhpValue) -> Option<i64> {
    match argument_value.resolve_reference() {
        PhpValue::Int(int_value) => Some(int_value),
        PhpValue::Bool(bool_value) => Some(i64::from(bool_value)),
        PhpValue::Float(float_value) if float_value.is_finite() && float_value.fract() == 0.0 => {
            Some(float_value as i64)
        }
        PhpValue::String(string_value) => std::str::from_utf8(string_value.get_byte_slice())
            .ok()
            .and_then(|text_value| text_value.trim_start().parse::<i64>().ok()),
        _ => None,
    }
}

fn read_construct_form(native_context: &mut dyn NativeContext) -> Option<ConstructForm> {
    let argument_count = native_context.get_argument_count();
    let argument_items: Vec<PhpValue> = (0..argument_count.min(4))
        .map(|argument_index| {
            native_context
                .read_argument(argument_index)
                .resolve_reference()
        })
        .collect();
    let read_instance = |native_context: &mut dyn NativeContext,
                         argument_value: Option<&PhpValue>,
                         class_name: &str| {
        match argument_value {
            Some(PhpValue::Object(object_handle))
                if native_context.is_instance_of(object_handle, class_name) =>
            {
                Some(object_handle.clone())
            }
            _ => None,
        }
    };
    let option_flags = match argument_items.get(3) {
        Some(option_value) => read_quiet_int(option_value),
        None => Some(0),
    };
    if (3..=4).contains(&argument_count)
        && let (Some(start_object), Some(interval_object), Some(option_flags)) = (
            read_instance(native_context, argument_items.first(), INTERFACE_CLASS),
            read_instance(native_context, argument_items.get(1), INTERVAL_CLASS),
            option_flags,
        )
    {
        if let Some(recurrence_count) = argument_items.get(2).and_then(read_quiet_int) {
            return Some(ConstructForm::Recurrences(
                start_object,
                interval_object,
                recurrence_count,
                option_flags,
            ));
        }
        if let Some(end_object) =
            read_instance(native_context, argument_items.get(2), INTERFACE_CLASS)
        {
            return Some(ConstructForm::EndDate(
                start_object,
                interval_object,
                end_object,
                option_flags,
            ));
        }
    }
    if (1..=2).contains(&argument_count) {
        let option_flags = match argument_items.get(1) {
            Some(option_value) => read_quiet_int(option_value)?,
            None => 0,
        };
        let iso_text = match argument_items.first() {
            Some(PhpValue::String(string_value)) => string_value.clone(),
            Some(PhpValue::Null) => {
                native_context.report_diagnostic(
                    DiagnosticLevel::Deprecated,
                    format!(
                        "{}(): Passing null to parameter #1 ($start) of type string is deprecated",
                        native_context.get_function_name()
                    ),
                );
                PhpString::create_empty()
            }
            Some(PhpValue::Bool(bool_value)) => PhpString::from(if *bool_value { "1" } else { "" }),
            Some(PhpValue::Int(int_value)) => PhpString::from(int_value.to_string()),
            Some(PhpValue::Float(float_value)) => PhpString::from(float_value.to_string()),
            _ => return None,
        };
        return Some(ConstructForm::IsoString(iso_text, option_flags));
    }
    None
}

/// `DatePeriod::__construct()`.
fn run_period_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let Some(construct_form) = read_construct_form(native_context) else {
        return Err(NativeError::create_type_error(
            "DatePeriod::__construct() accepts (DateTimeInterface, DateInterval, int [, int]), or (DateTimeInterface, DateInterval, DateTime [, int]), or (string [, int]) as arguments",
        ));
    };
    with_period_state(&this_object, |period_state| {
        *period_state = PeriodState::default()
    });
    let (option_flags, recurrence_count) = match construct_form {
        ConstructForm::IsoString(iso_text, option_flags) => {
            native_context.report_diagnostic(
                DiagnosticLevel::Deprecated,
                "Calling DatePeriod::__construct(string $isostr, int $options = 0) is deprecated, use DatePeriod::createFromISO8601String() instead".to_string(),
            );
            let recurrence_count = initialize_from_iso_string(
                native_context,
                &this_object,
                DATE_CLASS,
                iso_text.get_byte_slice(),
            )?;
            (option_flags, recurrence_count)
        }
        ConstructForm::Recurrences(
            start_object,
            interval_object,
            recurrence_count,
            option_flags,
        ) => {
            initialize_from_objects(
                native_context,
                &this_object,
                &start_object,
                &interval_object,
                None,
            )?;
            (option_flags, recurrence_count)
        }
        ConstructForm::EndDate(start_object, interval_object, end_object, option_flags) => {
            initialize_from_objects(
                native_context,
                &this_object,
                &start_object,
                &interval_object,
                Some(&end_object),
            )?;
            (option_flags, 0)
        }
    };
    finish_initialization(native_context, &this_object, option_flags, recurrence_count)?;
    Ok(PhpValue::Null)
}

/// The start, interval and end of `DatePeriod::__construct()`'s object
/// forms.
fn initialize_from_objects(
    native_context: &mut dyn NativeContext,
    period_object: &ObjectHandle,
    start_object: &ObjectHandle,
    interval_object: &ObjectHandle,
    end_object: Option<&ObjectHandle>,
) -> Result<(), NativeError> {
    let Some(start_time) = clone_object_time(start_object) else {
        return Err(make_uninitialized_error(native_context, INTERFACE_CLASS));
    };
    let end_time = match end_object {
        Some(end_object) => match clone_object_time(end_object) {
            Some(end_time) => Some(end_time),
            None => return Err(make_uninitialized_error(native_context, INTERFACE_CLASS)),
        },
        None => None,
    };
    let Some(interval_state) = read_interval_state(native_context, interval_object) else {
        return Err(make_uninitialized_error(
            native_context,
            &interval_object.get_class_name().convert_to_lossy_text(),
        ));
    };
    let start_class = start_object.get_class_name().convert_to_lossy_text();
    with_period_state(period_object, |period_state| {
        period_state.start_time = Some(start_time);
        period_state.start_class = Some(start_class);
        period_state.interval_fields = Some(interval_state.interval_fields);
        period_state.end_time = end_time;
    });
    Ok(())
}

/// A new object of the start date's class holding a copy of a time.
fn create_period_date(
    native_context: &mut dyn NativeContext,
    period_object: &ObjectHandle,
    select_time: fn(&PeriodState) -> Option<&TimeHolder>,
) -> NativeResult {
    let (start_class, period_time) = with_period_state(period_object, |period_state| {
        (
            period_state.start_class.clone(),
            select_time(period_state).map(TimeHolder::clone_time),
        )
    });
    match period_time {
        Some(period_time) => Ok(PhpValue::Object(create_date_object(
            native_context,
            &start_class.unwrap_or_else(|| DATE_CLASS.to_string()),
            Some(period_time),
        )?)),
        None => Ok(PhpValue::Null),
    }
}

/// `DatePeriod::getStartDate()`.
fn run_get_start_date(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    if !with_period_state(&this_object, |period_state| {
        period_state.start_time.is_some()
    }) {
        return Err(make_uninitialized_error(
            native_context,
            &this_object.get_class_name().convert_to_lossy_text(),
        ));
    }
    create_period_date(native_context, &this_object, |period_state| {
        period_state.start_time.as_ref()
    })
}

/// `DatePeriod::getEndDate()`.
fn run_get_end_date(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    create_period_date(native_context, &this_object, |period_state| {
        period_state.end_time.as_ref()
    })
}

/// `DatePeriod::getDateInterval()`.
fn run_get_date_interval(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let Some(interval_fields) =
        with_period_state(&this_object, |period_state| period_state.interval_fields)
    else {
        return Err(make_uninitialized_error(
            native_context,
            &this_object.get_class_name().convert_to_lossy_text(),
        ));
    };
    Ok(PhpValue::Object(create_interval_object(
        native_context,
        IntervalState::create_plain(interval_fields),
    )?))
}

/// `DatePeriod::getRecurrences()`.
fn run_get_recurrences(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let recurrence_count = with_period_state(&this_object, |period_state| {
        period_state.recurrence_count
            - i64::from(period_state.include_start_date)
            - i64::from(period_state.include_end_date)
    });
    if recurrence_count == 0 {
        return Ok(PhpValue::Null);
    }
    Ok(PhpValue::Int(recurrence_count))
}

/// `DatePeriod::getIterator()`.
fn run_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let iterator_object = create_internal_iterator(
        native_context,
        Box::new(PeriodCursor {
            period_object: this_object,
            current_index: 0,
        }),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

/// `DatePeriod::__serialize()`.
fn run_period_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    if !with_period_state(&this_object, |period_state| {
        period_state.start_time.is_some()
    }) {
        return Err(make_uninitialized_error(
            native_context,
            &this_object.get_class_name().convert_to_lossy_text(),
        ));
    }
    let mut result_array = PhpArray::create_empty();
    for (entry_key, entry_value) in with_period_state(&this_object, |period_state| {
        collect_period_entry_items(period_state)
    }) {
        result_array.set_value(entry_key, entry_value);
    }
    add_common_properties(&mut result_array, &this_object);
    Ok(PhpValue::Array(result_array))
}

/// php-src's `php_date_period_initialize_from_hash()`, which changes the
/// period as it reads and doesn't roll back on an error.
fn initialize_from_array(
    native_context: &mut dyn NativeContext,
    period_object: &ObjectHandle,
    source_array: &PhpArray,
) -> Result<bool, NativeError> {
    Ok(read_period_entries(
        native_context,
        period_object,
        source_array,
    ))
}

fn read_period_entries(
    native_context: &mut dyn NativeContext,
    period_object: &ObjectHandle,
    source_array: &PhpArray,
) -> bool {
    let read_entry = |entry_key: &str| {
        source_array
            .get_value(&make_text_key(entry_key))
            .map(PhpValue::resolve_reference)
    };
    match read_entry("start") {
        Some(PhpValue::Object(start_object))
            if native_context.is_instance_of(&start_object, INTERFACE_CLASS) =>
        {
            let Some(start_time) = clone_object_time(&start_object) else {
                return false;
            };
            let start_class = start_object.get_class_name().convert_to_lossy_text();
            with_period_state(period_object, |period_state| {
                period_state.start_time = Some(start_time);
                period_state.start_class = Some(start_class);
            });
        }
        Some(PhpValue::Null) => {}
        _ => return false,
    }
    for entry_key in ["end", "current"] {
        match read_entry(entry_key) {
            Some(PhpValue::Object(date_object))
                if native_context.is_instance_of(&date_object, INTERFACE_CLASS) =>
            {
                let Some(date_time) = clone_object_time(&date_object) else {
                    return false;
                };
                let has_start_class = with_period_state(period_object, |period_state| {
                    period_state.start_class.is_some()
                });
                if !has_start_class {
                    return false;
                }
                with_period_state(period_object, |period_state| {
                    if entry_key == "end" {
                        period_state.end_time = Some(date_time);
                    } else {
                        period_state.current_time = Some(date_time);
                    }
                });
            }
            Some(PhpValue::Null) => {}
            _ => return false,
        }
    }
    match read_entry("interval") {
        Some(PhpValue::Object(interval_object))
            if interval_object
                .get_class_name()
                .get_byte_slice()
                .eq_ignore_ascii_case(INTERVAL_CLASS.as_bytes()) =>
        {
            let Some(interval_state) = read_interval_state(native_context, &interval_object) else {
                return false;
            };
            with_period_state(period_object, |period_state| {
                period_state.interval_fields = Some(interval_state.interval_fields);
            });
        }
        _ => return false,
    }
    match read_entry("recurrences") {
        Some(PhpValue::Int(recurrence_count))
            if (0..=i64::from(i32::MAX)).contains(&recurrence_count) =>
        {
            with_period_state(period_object, |period_state| {
                period_state.recurrence_count = recurrence_count;
            });
        }
        _ => return false,
    }
    match read_entry("include_start_date") {
        Some(PhpValue::Bool(include_start_date)) => {
            with_period_state(period_object, |period_state| {
                period_state.include_start_date = include_start_date;
            });
        }
        _ => return false,
    }
    match read_entry("include_end_date") {
        Some(PhpValue::Bool(include_end_date)) => {
            with_period_state(period_object, |period_state| {
                period_state.include_end_date = include_end_date;
            });
        }
        _ => return false,
    }
    with_period_state(period_object, |period_state| {
        period_state.is_initialized = true
    });
    true
}

fn make_invalid_period_data_error() -> NativeError {
    NativeError::create_throw("Error", "Invalid serialization data for DatePeriod object")
}

/// `DatePeriod::__set_state(array $array)`.
fn run_period_set_state(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_array = native_context.read_array_argument(0);
    let period_object = native_context.create_bare_object(PERIOD_CLASS)?;
    if !initialize_from_array(native_context, &period_object, &source_array)? {
        return Err(make_invalid_period_data_error());
    }
    Ok(PhpValue::Object(period_object))
}

/// `DatePeriod::__unserialize(array $data)`.
fn run_period_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let source_array = native_context.read_array_argument(0);
    if !initialize_from_array(native_context, &this_object, &source_array)? {
        return Err(make_invalid_period_data_error());
    }
    restore_custom_properties(
        native_context,
        &this_object,
        &source_array,
        PERIOD_INTERNAL_KEY_ITEMS,
    )?;
    Ok(PhpValue::Null)
}

/// `DatePeriod::__wakeup()`.
fn run_period_wakeup(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, _) = read_subject_object(native_context)?;
    let property_table = this_object.get_property_table();
    if !initialize_from_array(native_context, &this_object, &property_table)? {
        return Err(make_invalid_period_data_error());
    }
    restore_custom_properties(
        native_context,
        &this_object,
        &property_table,
        PERIOD_INTERNAL_KEY_ITEMS,
    )?;
    Ok(PhpValue::Null)
}

/// A `foreach` over a period (php-src's `date_period_it`).
struct PeriodCursor {
    period_object: ObjectHandle,
    current_index: i64,
}

impl IterationCursor for PeriodCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.current_index = 0;
        let has_start = with_period_state(&self.period_object, |period_state| {
            period_state.current_time = None;
            let Some(start_time) = period_state.start_time.as_ref() else {
                return false;
            };
            let mut current_time = start_time.clone_time();
            if !period_state.include_start_date
                && let Some(interval_fields) = &period_state.interval_fields
            {
                advance_period_time(&mut current_time, interval_fields);
            }
            period_state.current_time = Some(current_time);
            true
        });
        if !has_start {
            return Err(make_uninitialized_error(native_context, PERIOD_CLASS));
        }
        Ok(())
    }

    fn is_cursor_valid(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        let current_index = self.current_index;
        Ok(with_period_state(&self.period_object, |period_state| {
            let Some(current_time) = period_state.current_time.as_ref() else {
                return false;
            };
            match period_state.end_time.as_ref() {
                Some(end_time) => {
                    let current_fields = current_time.read_fields();
                    let end_fields = end_time.read_fields();
                    if current_fields.epoch_second == end_fields.epoch_second {
                        if period_state.include_end_date {
                            current_fields.microsecond_number <= end_fields.microsecond_number
                        } else {
                            current_fields.microsecond_number < end_fields.microsecond_number
                        }
                    } else {
                        current_fields.epoch_second < end_fields.epoch_second
                    }
                }
                None => current_index < period_state.recurrence_count,
            }
        }))
    }

    fn read_cursor_value(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        let (start_class, current_time) = with_period_state(&self.period_object, |period_state| {
            (
                period_state.start_class.clone(),
                period_state
                    .current_time
                    .as_ref()
                    .map(TimeHolder::clone_time),
            )
        });
        let base_class =
            find_base_date_class(native_context, start_class.as_deref().unwrap_or(DATE_CLASS));
        Ok(PhpValue::Object(create_date_object(
            native_context,
            &base_class,
            current_time,
        )?))
    }

    fn read_cursor_key(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(PhpValue::Int(self.current_index))
    }

    fn move_cursor_forward(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        with_period_state(&self.period_object, |period_state| {
            if let (Some(current_time), Some(interval_fields)) = (
                period_state.current_time.as_mut(),
                period_state.interval_fields.as_ref(),
            ) {
                advance_period_time(current_time, interval_fields);
            }
        });
        self.current_index += 1;
        Ok(())
    }
}
