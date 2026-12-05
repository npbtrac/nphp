//! mysqli's computed properties (php-src's `mysqli_prop.c`,
//! `mysqli_driver.c`'s and `mysqli_warning.c`'s property entries, and the
//! `read_property`, `write_property`, `has_property` and `get_debug_info`
//! handlers of `mysqli.c`).

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError,
    NativePropertyHandler, NativeResult, ObjectHandle, PhpString, PhpValue, PropertyCheckKind,
};

use crate::link_function::USE_RESULT as USE_RESULT_TYPE;
use crate::link_function::make_error_list;
use crate::mysqli_object::{
    ClassFamily, MysqliPayload, ObjectStatus, ResourceData, ResourceDataCopy,
    convert_affected_rows, convert_unsigned_count, create_closed_error, create_uninitialized_error,
    find_mysqli_payload, get_globals,
};
use crate::result_function::make_length_array;
use crate::{CLIENT_VERSION, CLIENT_VERSION_ID};

/// The handlers the engine calls for every mysqli object.
pub static MYSQLI_PROPERTY_HANDLER: NativePropertyHandler = NativePropertyHandler {
    read_property: read_mysqli_property,
    write_property: write_mysqli_property,
    has_property: check_mysqli_property,
    unset_property: unset_mysqli_property,
    collect_debug_items: collect_debug_property_items,
    read_dimension: None,
    replaces_shown_properties: true,
    ..NativePropertyHandler::EMPTY_HANDLER
};

/// A property read: `Ok(None)` is php-src's quiet `FAILURE`.
type PropertyReader =
    fn(&mut dyn NativeContext, &ObjectHandle, bool) -> Result<Option<PhpValue>, NativeError>;

struct PropertyEntry {
    property_name: &'static str,
    read_value: PropertyReader,
}

const fn entry(property_name: &'static str, read_value: PropertyReader) -> PropertyEntry {
    PropertyEntry {
        property_name,
        read_value,
    }
}

static DRIVER_ENTRY_ITEMS: &[PropertyEntry] = &[
    entry("client_info", read_client_info),
    entry("client_version", read_client_version),
    entry("driver_version", read_driver_version),
    entry("report_mode", read_report_mode),
];

static LINK_ENTRY_ITEMS: &[PropertyEntry] = &[
    entry("affected_rows", read_link_affected_rows),
    entry("client_info", read_client_info),
    entry("client_version", read_client_version),
    entry("connect_errno", read_connect_errno),
    entry("connect_error", read_connect_error),
    entry("errno", read_link_errno),
    entry("error", read_link_error),
    entry("error_list", read_link_error_list),
    entry("field_count", read_link_field_count),
    entry("host_info", read_link_host_info),
    entry("info", read_link_info),
    entry("insert_id", read_link_insert_id),
    entry("server_info", read_link_server_info),
    entry("server_version", read_link_server_version),
    entry("sqlstate", read_link_sqlstate),
    entry("protocol_version", read_link_protocol_version),
    entry("thread_id", read_link_thread_id),
    entry("warning_count", read_link_warning_count),
];

static RESULT_ENTRY_ITEMS: &[PropertyEntry] = &[
    entry("current_field", read_result_current_field),
    entry("field_count", read_result_field_count),
    entry("lengths", read_result_lengths),
    entry("num_rows", read_result_num_rows),
    entry("type", read_result_type),
];

static STATEMENT_ENTRY_ITEMS: &[PropertyEntry] = &[
    entry("affected_rows", read_statement_affected_rows),
    entry("insert_id", read_statement_insert_id),
    entry("num_rows", read_statement_num_rows),
    entry("param_count", read_statement_param_count),
    entry("field_count", read_statement_field_count),
    entry("errno", read_statement_errno),
    entry("error", read_statement_error),
    entry("error_list", read_statement_error_list),
    entry("sqlstate", read_statement_sqlstate),
    entry("id", read_statement_id),
];

static WARNING_ENTRY_ITEMS: &[PropertyEntry] = &[
    entry("message", read_warning_message),
    entry("sqlstate", read_warning_sqlstate),
    entry("errno", read_warning_errno),
];

fn find_class_family(object_handle: &ObjectHandle) -> Option<ClassFamily> {
    let native_payload = find_mysqli_payload(object_handle)?;
    Some(
        native_payload
            .as_any()
            .downcast_ref::<MysqliPayload>()?
            .class_family,
    )
}

fn find_entry_table(class_family: ClassFamily) -> &'static [PropertyEntry] {
    match class_family {
        ClassFamily::Driver => DRIVER_ENTRY_ITEMS,
        ClassFamily::Link => LINK_ENTRY_ITEMS,
        ClassFamily::Result => RESULT_ENTRY_ITEMS,
        ClassFamily::Statement => STATEMENT_ENTRY_ITEMS,
        ClassFamily::Warning => WARNING_ENTRY_ITEMS,
    }
}

fn find_property_entry(
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<&'static PropertyEntry> {
    let class_family = find_class_family(object_handle)?;
    find_entry_table(class_family)
        .iter()
        .find(|property_entry| {
            property_entry.property_name.as_bytes() == property_name.get_byte_slice()
        })
}

fn read_mysqli_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    let property_entry = find_property_entry(object_handle, property_name)?;
    Some(
        (property_entry.read_value)(native_context, object_handle, false)
            .map(|property_value| property_value.unwrap_or(PhpValue::Null)),
    )
}

fn write_mysqli_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    new_value: PhpValue,
) -> Option<Result<(), NativeError>> {
    let property_entry = find_property_entry(object_handle, property_name)?;
    if property_entry.property_name == "report_mode"
        && find_class_family(object_handle) == Some(ClassFamily::Driver)
    {
        return Some(
            coerce_int_value(native_context, new_value).map(|report_mode| {
                get_globals(native_context).report_mode = report_mode;
            }),
        );
    }
    Some(Err(NativeError::create_throw(
        "Error",
        format!(
            "Cannot write read-only property {}::${}",
            object_handle.get_class_name().convert_to_lossy_text(),
            property_entry.property_name
        ),
    )))
}

/// php-src's `zend_verify_property_type()` for `mysqli_driver::$report_mode`
/// (an `int`).
fn coerce_int_value(
    native_context: &mut dyn NativeContext,
    new_value: PhpValue,
) -> Result<i64, NativeError> {
    let new_value = new_value.resolve_reference();
    let make_type_error = |given_text: &str| {
        NativeError::create_type_error(format!(
            "Cannot assign {given_text} to property mysqli_driver::$report_mode of type int"
        ))
    };
    match new_value {
        PhpValue::Int(int_value) => Ok(int_value),
        _ if native_context.is_caller_strict() => {
            Err(make_type_error(describe_type_name(&new_value)))
        }
        PhpValue::Bool(bool_value) => Ok(i64::from(bool_value)),
        PhpValue::Float(float_value) if float_value.fract() == 0.0 && float_value.is_finite() => {
            Ok(float_value as i64)
        }
        PhpValue::String(ref string_value) => {
            match nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(
                string_value.get_byte_slice(),
                false,
            ) {
                Some(numeric_parse) => match numeric_parse.numeric_value {
                    nphp_ext_api::nphp_runtime::numeric_string::NumericValue::Int(int_value) => {
                        Ok(int_value)
                    }
                    nphp_ext_api::nphp_runtime::numeric_string::NumericValue::Float(
                        float_value,
                    ) if float_value.fract() == 0.0 => Ok(float_value as i64),
                    _ => Err(make_type_error("string")),
                },
                None => Err(make_type_error("string")),
            }
        }
        _ => Err(make_type_error(describe_type_name(&new_value))),
    }
}

fn describe_type_name(php_value: &PhpValue) -> &'static str {
    match php_value {
        PhpValue::Null => "null",
        PhpValue::Bool(_) => "bool",
        PhpValue::Int(_) => "int",
        PhpValue::Float(_) => "float",
        PhpValue::String(_) => "string",
        PhpValue::Array(_) => "array",
        _ => "object",
    }
}

fn check_mysqli_property(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    property_name: &PhpString,
    check_kind: PropertyCheckKind,
) -> Option<Result<bool, NativeError>> {
    let property_entry = find_property_entry(object_handle, property_name)?;
    Some(
        (property_entry.read_value)(native_context, object_handle, true).map(|property_value| {
            match property_value {
                None => false,
                Some(property_value) => match check_kind {
                    PropertyCheckKind::IsSet => !matches!(property_value, PhpValue::Null),
                    PropertyCheckKind::NotEmpty => native_context.convert_to_bool(&property_value),
                },
            }
        }),
    )
}

fn unset_mysqli_property(
    _native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    _property_name: &PhpString,
) -> Option<Result<(), NativeError>> {
    None
}

/// php-src's `mysqli_object_get_debug_info()`: every property that reads
/// without an error, in the handler table's order.
fn collect_debug_property_items(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
) -> Option<Vec<(ArrayKey, PhpValue)>> {
    let class_family = find_class_family(object_handle)?;
    let mut debug_items = Vec::new();
    for property_entry in find_entry_table(class_family) {
        if let Ok(Some(property_value)) =
            (property_entry.read_value)(native_context, object_handle, true)
        {
            debug_items.push((
                ArrayKey::String(PhpString::from(property_entry.property_name)),
                property_value,
            ));
        }
    }
    Some(debug_items)
}

// ---- the readers ----

/// php-src's `CHECK_STATUS(value, quiet)`.
fn check_object_status(
    object_handle: &ObjectHandle,
    required_status: ObjectStatus,
    is_quiet: bool,
) -> Result<Option<(ObjectStatus, ResourceDataCopy)>, NativeError> {
    let slot_copy = crate::mysqli_object::update_object_slot(object_handle, |object_slot| {
        object_slot.as_ref().map(|resource_slot| {
            (
                resource_slot.object_status,
                match &resource_slot.resource_data {
                    ResourceData::Link(shared_link) => ResourceDataCopy::Link(shared_link.clone()),
                    ResourceData::Result(result_cell) => {
                        ResourceDataCopy::Result(result_cell.clone())
                    }
                    ResourceData::Statement(statement_cell) => {
                        ResourceDataCopy::Statement(statement_cell.clone())
                    }
                    ResourceData::Warning(warning_items, warning_index) => {
                        ResourceDataCopy::Warning(warning_items.clone(), *warning_index)
                    }
                },
            )
        })
    })
    .flatten();
    match slot_copy {
        Some((object_status, resource_copy)) if object_status >= required_status => {
            Ok(Some((object_status, resource_copy)))
        }
        _ => {
            if is_quiet {
                Ok(None)
            } else {
                Err(NativeError::create_throw(
                    "Error",
                    "Property access is not allowed yet",
                ))
            }
        }
    }
}

/// php-src's `MYSQLI_GET_MYSQL(statusval)`: closed, then the status, then
/// the client handle.
fn read_link_handle<ResultType>(
    object_handle: &ObjectHandle,
    required_status: ObjectStatus,
    is_quiet: bool,
    handle_reader: impl FnOnce(&crate::mysqli_object::ClientHandle) -> ResultType,
) -> Result<Option<ResultType>, NativeError> {
    let has_slot = crate::mysqli_object::update_object_slot(object_handle, |object_slot| {
        object_slot.is_some()
    })
    .unwrap_or(false);
    if !has_slot {
        return if is_quiet {
            Ok(None)
        } else {
            Err(create_closed_error(object_handle))
        };
    }
    let Some((_, ResourceDataCopy::Link(shared_link))) =
        check_object_status(object_handle, required_status, is_quiet)?
    else {
        return Ok(None);
    };
    let link_state = shared_link.borrow();
    match link_state.client_handle.as_ref() {
        Some(client_handle) => Ok(Some(handle_reader(client_handle))),
        None => {
            if is_quiet {
                Ok(None)
            } else {
                Err(create_uninitialized_error(object_handle))
            }
        }
    }
}

fn read_client_info(
    _native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    _is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    Ok(Some(PhpValue::from(CLIENT_VERSION)))
}

fn read_client_version(
    _native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    _is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    Ok(Some(PhpValue::Int(CLIENT_VERSION_ID)))
}

fn read_driver_version(
    native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    if is_quiet {
        return Ok(None);
    }
    native_context.report_diagnostic(
        DiagnosticLevel::Deprecated,
        "The driver_version property is deprecated".to_string(),
    );
    Ok(Some(PhpValue::Int(101009)))
}

fn read_report_mode(
    native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    _is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    Ok(Some(PhpValue::Int(get_globals(native_context).report_mode)))
}

fn read_connect_errno(
    native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    _is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    Ok(Some(PhpValue::Int(
        get_globals(native_context).error_number,
    )))
}

fn read_connect_error(
    native_context: &mut dyn NativeContext,
    _object_handle: &ObjectHandle,
    _is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    Ok(Some(match &get_globals(native_context).error_message {
        Some(error_message) => PhpValue::String(error_message.as_slice().into()),
        None => PhpValue::Null,
    }))
}

fn read_link_affected_rows(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    let Some((_, ResourceDataCopy::Link(shared_link))) =
        check_object_status(object_handle, ObjectStatus::Valid, is_quiet)?
    else {
        return Ok(None);
    };
    let affected_rows = crate::link_function::run_on_session(&shared_link, |mysql_session| {
        mysql_session.affected_rows
    })
    .flatten();
    Ok(Some(convert_affected_rows(affected_rows)))
}

fn read_link_error_list(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    let Some((_, ResourceDataCopy::Link(shared_link))) =
        check_object_status(object_handle, ObjectStatus::Valid, is_quiet)?
    else {
        return Ok(None);
    };
    let link_state = shared_link.borrow();
    Ok(Some(match link_state.client_handle.as_ref() {
        Some(client_handle) => make_error_list(client_handle.read_error_info()),
        None => PhpValue::Array(nphp_ext_api::PhpArray::create_empty()),
    }))
}

macro_rules! define_link_reader {
    ($function_name:ident, $required_status:expr, |$client_handle:ident| $reader_body:expr) => {
        fn $function_name(
            _native_context: &mut dyn NativeContext,
            object_handle: &ObjectHandle,
            is_quiet: bool,
        ) -> Result<Option<PhpValue>, NativeError> {
            read_link_handle(
                object_handle,
                $required_status,
                is_quiet,
                |$client_handle| $reader_body,
            )
        }
    };
}

define_link_reader!(
    read_link_errno,
    ObjectStatus::Initialized,
    |client_handle| { PhpValue::Int(i64::from(client_handle.read_error_info().error_number)) }
);
define_link_reader!(
    read_link_error,
    ObjectStatus::Initialized,
    |client_handle| {
        PhpValue::String(
            client_handle
                .read_error_info()
                .error_message
                .as_slice()
                .into(),
        )
    }
);
define_link_reader!(read_link_sqlstate, ObjectStatus::Valid, |client_handle| {
    PhpValue::from(client_handle.read_error_info().sql_state.as_str())
});
define_link_reader!(
    read_link_field_count,
    ObjectStatus::Valid,
    |client_handle| {
        PhpValue::Int(i64::from(
            client_handle
                .mysql_session
                .as_ref()
                .map_or(0, |mysql_session| mysql_session.field_count),
        ))
    }
);
define_link_reader!(read_link_host_info, ObjectStatus::Valid, |client_handle| {
    PhpValue::from(
        client_handle
            .mysql_session
            .as_ref()
            .map_or("", |mysql_session| mysql_session.host_info.as_str()),
    )
});
define_link_reader!(read_link_info, ObjectStatus::Valid, |client_handle| {
    match client_handle
        .mysql_session
        .as_ref()
        .and_then(|mysql_session| mysql_session.info_message.as_ref())
    {
        Some(info_message) => PhpValue::String(info_message.as_slice().into()),
        None => PhpValue::Null,
    }
});
define_link_reader!(read_link_insert_id, ObjectStatus::Valid, |client_handle| {
    convert_unsigned_count(
        client_handle
            .mysql_session
            .as_ref()
            .map_or(0, |mysql_session| mysql_session.last_insert_id),
    )
});
define_link_reader!(
    read_link_server_info,
    ObjectStatus::Valid,
    |client_handle| {
        PhpValue::from(
            client_handle
                .mysql_session
                .as_ref()
                .map_or("", |mysql_session| mysql_session.server_version.as_str()),
        )
    }
);
define_link_reader!(
    read_link_server_version,
    ObjectStatus::Valid,
    |client_handle| {
        PhpValue::Int(
            client_handle
                .mysql_session
                .as_ref()
                .map_or(0, |mysql_session| mysql_session.get_server_version_number())
                as i64,
        )
    }
);
define_link_reader!(
    read_link_protocol_version,
    ObjectStatus::Valid,
    |client_handle| {
        PhpValue::Int(if client_handle.mysql_session.is_some() {
            10
        } else {
            0
        })
    }
);
define_link_reader!(read_link_thread_id, ObjectStatus::Valid, |client_handle| {
    PhpValue::Int(i64::from(
        client_handle
            .mysql_session
            .as_ref()
            .map_or(0, |mysql_session| mysql_session.thread_id),
    ))
});
define_link_reader!(
    read_link_warning_count,
    ObjectStatus::Valid,
    |client_handle| {
        PhpValue::Int(i64::from(
            client_handle
                .mysql_session
                .as_ref()
                .map_or(0, |mysql_session| mysql_session.warning_count),
        ))
    }
);

/// php-src's `MYSQLI_GET_RESULT(MYSQLI_STATUS_VALID)` and its siblings:
/// closed, then the status.
fn read_object_part<ResultType>(
    object_handle: &ObjectHandle,
    required_status: ObjectStatus,
    is_quiet: bool,
    is_closed_checked: bool,
    part_reader: impl FnOnce(ResourceDataCopy) -> Option<ResultType>,
) -> Result<Option<ResultType>, NativeError> {
    if is_closed_checked {
        let has_slot = crate::mysqli_object::update_object_slot(object_handle, |object_slot| {
            object_slot.is_some()
        })
        .unwrap_or(false);
        if !has_slot {
            return if is_quiet {
                Ok(None)
            } else {
                Err(create_closed_error(object_handle))
            };
        }
    }
    let Some((_, resource_copy)) = check_object_status(object_handle, required_status, is_quiet)?
    else {
        return Ok(None);
    };
    Ok(part_reader(resource_copy))
}

macro_rules! define_result_reader {
    ($function_name:ident, $is_closed_checked:expr, |$result_state:ident| $reader_body:expr) => {
        fn $function_name(
            _native_context: &mut dyn NativeContext,
            object_handle: &ObjectHandle,
            is_quiet: bool,
        ) -> Result<Option<PhpValue>, NativeError> {
            read_object_part(
                object_handle,
                ObjectStatus::Valid,
                is_quiet,
                $is_closed_checked,
                |resource_copy| match resource_copy {
                    ResourceDataCopy::Result(result_cell) => {
                        let $result_state = result_cell.borrow();
                        Some($reader_body)
                    }
                    _ => None,
                },
            )
        }
    };
}

define_result_reader!(read_result_current_field, true, |result_state| {
    PhpValue::Int(result_state.current_field as i64)
});
define_result_reader!(read_result_field_count, true, |result_state| {
    PhpValue::Int(result_state.field_items.len() as i64)
});
define_result_reader!(read_result_num_rows, true, |result_state| {
    convert_unsigned_count(result_state.get_row_count())
});
define_result_reader!(read_result_lengths, false, |result_state| {
    match result_state.read_lengths() {
        Some(length_items) if !result_state.field_items.is_empty() => {
            PhpValue::Array(make_length_array(&length_items))
        }
        _ => PhpValue::Null,
    }
});
define_result_reader!(read_result_type, false, |result_state| {
    PhpValue::Int(if result_state.is_unbuffered() {
        USE_RESULT_TYPE
    } else {
        0
    })
});

macro_rules! define_statement_reader {
    ($function_name:ident, $required_status:expr, $is_closed_checked:expr, |$statement_state:ident| $reader_body:expr) => {
        fn $function_name(
            _native_context: &mut dyn NativeContext,
            object_handle: &ObjectHandle,
            is_quiet: bool,
        ) -> Result<Option<PhpValue>, NativeError> {
            read_object_part(
                object_handle,
                $required_status,
                is_quiet,
                $is_closed_checked,
                |resource_copy| match resource_copy {
                    ResourceDataCopy::Statement(statement_cell) => {
                        let $statement_state = statement_cell.borrow();
                        Some($reader_body)
                    }
                    _ => None,
                },
            )
        }
    };
}

define_statement_reader!(
    read_statement_affected_rows,
    ObjectStatus::Valid,
    false,
    |statement_state| convert_affected_rows(statement_state.affected_rows)
);
define_statement_reader!(
    read_statement_insert_id,
    ObjectStatus::Valid,
    true,
    |statement_state| convert_unsigned_count(statement_state.insert_id)
);
define_statement_reader!(
    read_statement_num_rows,
    ObjectStatus::Valid,
    true,
    |statement_state| convert_unsigned_count(statement_state.get_row_count())
);
define_statement_reader!(
    read_statement_param_count,
    ObjectStatus::Valid,
    true,
    |statement_state| PhpValue::Int(i64::from(statement_state.param_count))
);
define_statement_reader!(
    read_statement_field_count,
    ObjectStatus::Valid,
    true,
    |statement_state| PhpValue::Int(i64::from(statement_state.get_field_count()))
);
define_statement_reader!(
    read_statement_errno,
    ObjectStatus::Initialized,
    true,
    |statement_state| PhpValue::Int(i64::from(statement_state.error_info.error_number))
);
define_statement_reader!(
    read_statement_error,
    ObjectStatus::Initialized,
    true,
    |statement_state| {
        PhpValue::String(statement_state.error_info.error_message.as_slice().into())
    }
);
define_statement_reader!(
    read_statement_error_list,
    ObjectStatus::Initialized,
    false,
    |statement_state| make_error_list(&statement_state.error_info)
);
define_statement_reader!(
    read_statement_sqlstate,
    ObjectStatus::Initialized,
    true,
    |statement_state| PhpValue::from(statement_state.error_info.sql_state.as_str())
);
define_statement_reader!(
    read_statement_id,
    ObjectStatus::Valid,
    false,
    |statement_state| PhpValue::Int(i64::from(statement_state.statement_id))
);

/// The current warning of a `mysqli_warning` (closed when there is none).
fn read_warning_part(
    object_handle: &ObjectHandle,
    is_quiet: bool,
    part_reader: impl FnOnce(&crate::mysqli_object::WarningEntry) -> PhpValue,
) -> Result<Option<PhpValue>, NativeError> {
    let warning_copy = crate::mysqli_object::update_object_slot(object_handle, |object_slot| {
        match object_slot
            .as_ref()
            .map(|resource_slot| &resource_slot.resource_data)
        {
            Some(ResourceData::Warning(warning_items, warning_index)) => {
                warning_items.get(*warning_index).cloned()
            }
            _ => None,
        }
    })
    .flatten();
    match warning_copy {
        Some(warning_entry) => Ok(Some(part_reader(&warning_entry))),
        None => {
            if is_quiet {
                Ok(None)
            } else {
                Err(create_closed_error(object_handle))
            }
        }
    }
}

fn read_warning_message(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    read_warning_part(object_handle, is_quiet, |warning_entry| {
        PhpValue::String(warning_entry.warning_message.as_slice().into())
    })
}

fn read_warning_sqlstate(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    read_warning_part(object_handle, is_quiet, |_| PhpValue::from("HY000"))
}

fn read_warning_errno(
    _native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
    is_quiet: bool,
) -> Result<Option<PhpValue>, NativeError> {
    read_warning_part(object_handle, is_quiet, |warning_entry| {
        PhpValue::Int(warning_entry.warning_number)
    })
}
