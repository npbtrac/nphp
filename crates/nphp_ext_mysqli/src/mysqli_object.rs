//! The data behind mysqli's objects (php-src's `mysqli_object`,
//! `MYSQLI_RESOURCE`, `MY_MYSQL` and `MY_STMT`), the module globals
//! (`MyG()`), the `MYSQLI_FETCH_RESOURCE*` checks and the error reporting
//! of `mysqli_report.c` and `mysqli_exception.c`.

use std::cell::{RefCell, RefMut};
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, ObjectHandle, ObjectPayload, PhpValue,
};
use nphp_mysqlnd::mysql_protocol::{CellValue, ConnectSetting, ErrorInfo, FieldInfo, MysqlSession};

use crate::property_handler::MYSQLI_PROPERTY_HANDLER;
use crate::result_function::{ResultCursor, ResultState};
use crate::statement_function::StatementState;

/// `MYSQLI_REPORT_*`.
pub const REPORT_ERROR: i64 = 1;
pub const REPORT_STRICT: i64 = 2;
pub const REPORT_INDEX: i64 = 4;

/// php-src's `enum mysqli_status`, in its order (`MYSQLI_STATUS_UNKNOWN`
/// is an object without data, `None` in its slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectStatus {
    Initialized,
    Valid,
}

/// Which of mysqli's classes an object belongs to (its base class).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassFamily {
    Driver,
    Link,
    Result,
    Statement,
    Warning,
}

/// A connection with mysqli's own data (php-src's `MY_MYSQL`).
pub struct LinkState {
    /// `mysql->mysql`: the client handle, `None` once closed.
    pub client_handle: Option<ClientHandle>,
    /// `mysql->multi_query`: multiple statements are on.
    pub is_multi_query: bool,
    /// `mysql->async_result_fetch_type`.
    pub async_fetch_mode: i64,
}

/// A shared [`LinkState`]: the link object, its results and statements.
pub type SharedLink = Rc<RefCell<LinkState>>;

/// mysqlnd's `MYSQLND` handle: the options set before connecting and,
/// once connected, the session.
pub struct ClientHandle {
    pub mysql_session: Option<MysqlSession>,
    pub connect_setting: ConnectSetting,
    /// The error while there is no session (a failed connect).
    pub error_info: ErrorInfo,
    /// `conn->current_result`: the columns of a result set the last query
    /// left on the line, not yet taken by `store_result()` or
    /// `use_result()`.
    pub pending_field_items: Option<Vec<FieldInfo>>,
    /// The last query was a `SELECT` (php-src's `last_query_type`).
    pub is_select_query: bool,
}

impl ClientHandle {
    pub fn create_unconnected() -> Self {
        Self {
            mysql_session: None,
            connect_setting: ConnectSetting::default(),
            error_info: ErrorInfo::create_empty(),
            pending_field_items: None,
            is_select_query: false,
        }
    }

    /// The connection's current error (`mysql_errno()`, `mysql_error()`,
    /// `mysql_sqlstate()`).
    pub fn read_error_info(&self) -> &ErrorInfo {
        match &self.mysql_session {
            Some(mysql_session) => &mysql_session.error_info,
            None => &self.error_info,
        }
    }

    /// Sets the connection's error (php-src's `SET_CLIENT_ERROR()`).
    pub fn store_error_info(&mut self, error_info: ErrorInfo) {
        match &mut self.mysql_session {
            Some(mysql_session) => mysql_session.error_info = error_info,
            None => self.error_info = error_info,
        }
    }
}

/// One warning of `SHOW WARNINGS` (php-src's `MYSQLI_WARNING`).
#[derive(Debug, Clone)]
pub struct WarningEntry {
    pub warning_message: Vec<u8>,
    pub warning_number: i64,
}

/// What a mysqli object holds (php-src's `MYSQLI_RESOURCE.ptr`).
pub enum ResourceData {
    Link(SharedLink),
    Result(Rc<RefCell<ResultState>>),
    Statement(Rc<RefCell<StatementState>>),
    /// The warnings and the one the object is at.
    Warning(Rc<Vec<WarningEntry>>, usize),
}

/// php-src's `MYSQLI_RESOURCE`: the data and the object's status.
pub struct ResourceSlot {
    pub object_status: ObjectStatus,
    pub resource_data: ResourceData,
}

/// The Rust data of every mysqli object (php-src's `mysqli_object`):
/// `None` in the slot is php-src's `obj->ptr == NULL`.
pub struct MysqliPayload {
    pub class_family: ClassFamily,
    pub slot_cell: RefCell<Option<ResourceSlot>>,
}

impl ObjectPayload for MysqliPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let Ok(mut slot_guard) = self.slot_cell.try_borrow_mut() else {
            return Vec::new();
        };
        let mut owned_value_items = Vec::new();
        if let Some(ResourceSlot {
            resource_data: ResourceData::Statement(statement_cell),
            ..
        }) = slot_guard.as_mut()
            && let Ok(mut statement_state) = statement_cell.try_borrow_mut()
        {
            owned_value_items.extend(statement_state.take_bound_values());
        }
        owned_value_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn get_property_handler(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        Some(&MYSQLI_PROPERTY_HANDLER)
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        if self.class_family != ClassFamily::Result {
            return None;
        }
        Some(nphp_ext_api::InternalIteratorPayload::create_payload(
            Box::new(ResultCursor::create_cursor(object_handle.clone())),
        ))
    }
}

macro_rules! define_payload_maker {
    ($function_name:ident, $class_family:expr) => {
        pub fn $function_name() -> Rc<dyn ObjectPayload> {
            Rc::new(MysqliPayload {
                class_family: $class_family,
                slot_cell: RefCell::new(None),
            })
        }
    };
}

define_payload_maker!(create_driver_payload, ClassFamily::Driver);
define_payload_maker!(create_link_payload, ClassFamily::Link);
define_payload_maker!(create_result_payload, ClassFamily::Result);
define_payload_maker!(create_statement_payload, ClassFamily::Statement);
define_payload_maker!(create_warning_payload, ClassFamily::Warning);

/// The mysqli data of an object (any object of a mysqli class or a
/// subclass).
pub fn find_mysqli_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<MysqliPayload>())
}

/// Runs `slot_action` on an object's slot.
pub fn update_object_slot<ResultType>(
    object_handle: &ObjectHandle,
    slot_action: impl FnOnce(&mut Option<ResourceSlot>) -> ResultType,
) -> Option<ResultType> {
    let native_payload = find_mysqli_payload(object_handle)?;
    let mysqli_payload = native_payload.as_any().downcast_ref::<MysqliPayload>()?;
    let mut slot_guard: RefMut<'_, Option<ResourceSlot>> = mysqli_payload.slot_cell.borrow_mut();
    Some(slot_action(&mut slot_guard))
}

/// Puts the data in an object (`MYSQLI_REGISTER_RESOURCE_EX`).
pub fn store_object_slot(
    object_handle: &ObjectHandle,
    object_status: ObjectStatus,
    resource_data: ResourceData,
) {
    update_object_slot(object_handle, |object_slot| {
        *object_slot = Some(ResourceSlot {
            object_status,
            resource_data,
        });
    });
}

/// The class name the `MYSQLI_FETCH_RESOURCE` errors show.
pub fn describe_object_class(object_handle: &ObjectHandle) -> String {
    object_handle.get_class_name().convert_to_lossy_text()
}

pub fn create_closed_error(object_handle: &ObjectHandle) -> NativeError {
    NativeError::create_throw(
        "Error",
        format!(
            "{} object is already closed",
            describe_object_class(object_handle)
        ),
    )
}

pub fn create_uninitialized_error(object_handle: &ObjectHandle) -> NativeError {
    NativeError::create_throw(
        "Error",
        format!(
            "{} object is not fully initialized",
            describe_object_class(object_handle)
        ),
    )
}

/// The status and data of an object, checked as `MYSQLI_FETCH_RESOURCE`
/// does: closed, then not yet at `required_status`.
pub fn fetch_object_resource(
    object_handle: &ObjectHandle,
    required_status: ObjectStatus,
) -> Result<(ObjectStatus, ResourceDataCopy), NativeError> {
    let fetched_slot = update_object_slot(object_handle, |object_slot| {
        object_slot.as_ref().map(|resource_slot| {
            (
                resource_slot.object_status,
                ResourceDataCopy::copy_from(&resource_slot.resource_data),
            )
        })
    })
    .flatten();
    let Some((object_status, resource_copy)) = fetched_slot else {
        return Err(create_closed_error(object_handle));
    };
    if object_status < required_status {
        return Err(create_uninitialized_error(object_handle));
    }
    Ok((object_status, resource_copy))
}

/// A cheap copy of a [`ResourceData`] (its shared parts).
#[derive(Clone)]
pub enum ResourceDataCopy {
    Link(SharedLink),
    Result(Rc<RefCell<ResultState>>),
    Statement(Rc<RefCell<StatementState>>),
    Warning(Rc<Vec<WarningEntry>>, usize),
}

impl ResourceDataCopy {
    fn copy_from(resource_data: &ResourceData) -> Self {
        match resource_data {
            ResourceData::Link(shared_link) => Self::Link(shared_link.clone()),
            ResourceData::Result(result_cell) => Self::Result(result_cell.clone()),
            ResourceData::Statement(statement_cell) => Self::Statement(statement_cell.clone()),
            ResourceData::Warning(warning_items, warning_index) => {
                Self::Warning(warning_items.clone(), *warning_index)
            }
        }
    }
}

/// `MYSQLI_FETCH_RESOURCE_CONN`: the link of a `mysqli` object, which
/// must have a client handle.
pub fn fetch_link_resource(
    object_handle: &ObjectHandle,
    required_status: ObjectStatus,
) -> Result<(ObjectStatus, SharedLink), NativeError> {
    let (object_status, resource_copy) = fetch_object_resource(object_handle, required_status)?;
    let ResourceDataCopy::Link(shared_link) = resource_copy else {
        return Err(create_closed_error(object_handle));
    };
    if shared_link.borrow().client_handle.is_none() {
        return Err(create_uninitialized_error(object_handle));
    }
    Ok((object_status, shared_link))
}

/// `MYSQLI_FETCH_RESOURCE` for a `mysqli_result`.
pub fn fetch_result_resource(
    object_handle: &ObjectHandle,
) -> Result<Rc<RefCell<ResultState>>, NativeError> {
    match fetch_object_resource(object_handle, ObjectStatus::Valid)?.1 {
        ResourceDataCopy::Result(result_cell) => Ok(result_cell),
        _ => Err(create_closed_error(object_handle)),
    }
}

/// `MYSQLI_FETCH_RESOURCE_STMT`.
pub fn fetch_statement_resource(
    object_handle: &ObjectHandle,
    required_status: ObjectStatus,
) -> Result<Rc<RefCell<StatementState>>, NativeError> {
    match fetch_object_resource(object_handle, required_status)?.1 {
        ResourceDataCopy::Statement(statement_cell) => Ok(statement_cell),
        _ => Err(create_closed_error(object_handle)),
    }
}

/// How a mysqli function was called: as a method (`$this`) or as the
/// procedural function whose first argument is the object.
pub struct MysqliCall {
    pub target_object: ObjectHandle,
    /// Where the function's own arguments start (0 for a method, 1 for
    /// the procedural form).
    pub argument_offset: usize,
}

impl MysqliCall {
    /// php-src's `zend_parse_method_parameters(..., getThis(), "O...")`.
    pub fn read_call(native_context: &dyn NativeContext) -> Result<Self, NativeError> {
        if let Some(this_object) = native_context.get_this_object() {
            return Ok(Self {
                target_object: this_object,
                argument_offset: 0,
            });
        }
        match native_context.read_argument(0).resolve_reference() {
            PhpValue::Object(target_object) => Ok(Self {
                target_object,
                argument_offset: 1,
            }),
            _ => Err(NativeError::create_type_error(format!(
                "{}(): Argument #1 must be an object",
                native_context.get_function_name()
            ))),
        }
    }

    pub fn is_method(&self) -> bool {
        self.argument_offset == 0
    }

    /// The function's argument `argument_index` (0 is the first after the
    /// object).
    pub fn read_value(
        &self,
        native_context: &dyn NativeContext,
        argument_index: usize,
    ) -> PhpValue {
        native_context
            .read_argument(self.argument_offset + argument_index)
            .resolve_reference()
    }

    pub fn is_passed(&self, native_context: &dyn NativeContext, argument_index: usize) -> bool {
        native_context.is_argument_passed(self.argument_offset + argument_index)
    }

    pub fn read_bytes(&self, native_context: &dyn NativeContext, argument_index: usize) -> Vec<u8> {
        match self.read_value(native_context, argument_index) {
            PhpValue::String(string_value) => string_value.get_byte_slice().to_vec(),
            _ => Vec::new(),
        }
    }

    pub fn read_optional_bytes(
        &self,
        native_context: &dyn NativeContext,
        argument_index: usize,
    ) -> Option<Vec<u8>> {
        match self.read_value(native_context, argument_index) {
            PhpValue::String(string_value) => Some(string_value.get_byte_slice().to_vec()),
            _ => None,
        }
    }

    pub fn read_int(&self, native_context: &dyn NativeContext, argument_index: usize) -> i64 {
        match self.read_value(native_context, argument_index) {
            PhpValue::Int(int_value) => int_value,
            PhpValue::Bool(bool_value) => i64::from(bool_value),
            PhpValue::Float(float_value) => float_value as i64,
            _ => 0,
        }
    }

    /// `ERROR_ARG_POS(function_number)`: the argument's number as the
    /// error names it, counting the object only in the procedural form.
    pub fn get_argument_number(&self, function_number: usize) -> usize {
        if self.is_method() {
            function_number - 1
        } else {
            function_number
        }
    }

    /// `zend_argument_value_error()` for the function's argument
    /// `function_number` (counted as the procedural form counts).
    pub fn create_value_error(
        &self,
        native_context: &dyn NativeContext,
        function_number: usize,
        parameter_name: &str,
        error_text: &str,
    ) -> NativeError {
        native_context.create_argument_error(
            "ValueError",
            self.get_argument_number(function_number),
            parameter_name,
            error_text,
        )
    }
}

/// mysqli's module globals (`MyG()`), per request.
pub struct MysqliGlobals {
    pub report_mode: i64,
    /// `MyG(error_no)` and `MyG(error_msg)`: the last connect's error.
    pub error_number: i64,
    pub error_message: Option<Vec<u8>>,
    /// `MyG(num_links)`.
    pub link_count: i64,
}

impl Default for MysqliGlobals {
    fn default() -> Self {
        Self {
            report_mode: REPORT_ERROR | REPORT_STRICT,
            error_number: 0,
            error_message: None,
            link_count: 0,
        }
    }
}

pub fn get_globals(native_context: &mut dyn NativeContext) -> &mut MysqliGlobals {
    native_context
        .get_extension_state()
        .get_state::<MysqliGlobals>()
}

pub fn read_report_mode(native_context: &mut dyn NativeContext) -> i64 {
    get_globals(native_context).report_mode
}

/// php-src's `php_mysqli_set_error()`.
pub fn store_connect_error(
    native_context: &mut dyn NativeContext,
    error_number: u32,
    error_message: &[u8],
) {
    let mysqli_globals = get_globals(native_context);
    mysqli_globals.error_number = i64::from(error_number);
    mysqli_globals.error_message = if error_message.is_empty() {
        None
    } else {
        Some(error_message.to_vec())
    };
}

/// php-src's `php_mysqli_throw_sql_exception()`: a warning unless
/// `MYSQLI_REPORT_STRICT` is on, then a `mysqli_sql_exception`.
pub fn throw_sql_exception(
    native_context: &mut dyn NativeContext,
    sql_state: &str,
    error_number: i64,
    error_message: &[u8],
) -> Result<(), NativeError> {
    let message_text = String::from_utf8_lossy(error_message).into_owned();
    if read_report_mode(native_context) & REPORT_STRICT == 0 {
        native_context.report_warning(&format!("({sql_state}/{error_number}): {message_text}"));
        return Ok(());
    }
    let exception_object = native_context.create_object(
        "mysqli_sql_exception",
        vec![PhpValue::String(error_message.into())],
    )?;
    let engine_inspector = native_context.get_engine_inspector();
    let _ = engine_inspector.write_scoped_property(
        &exception_object,
        b"mysqli_sql_exception",
        b"sqlstate",
        PhpValue::from(sql_state),
        true,
    );
    let _ = engine_inspector.write_scoped_property(
        &exception_object,
        b"Exception",
        b"code",
        PhpValue::Int(error_number),
        true,
    );
    Err(NativeError::ThrowObject(exception_object))
}

/// `MYSQLI_REPORT_MYSQL_ERROR` and `MYSQLI_REPORT_STMT_ERROR`: reports an
/// error when `MYSQLI_REPORT_ERROR` is on and there is one.
pub fn report_error_info(
    native_context: &mut dyn NativeContext,
    error_info: &ErrorInfo,
) -> Result<(), NativeError> {
    if read_report_mode(native_context) & REPORT_ERROR != 0 && error_info.error_number != 0 {
        let sql_state = error_info.sql_state.clone();
        return throw_sql_exception(
            native_context,
            &sql_state,
            i64::from(error_info.error_number),
            &error_info.error_message,
        );
    }
    Ok(())
}

/// `MYSQLI_REPORT_MYSQL_ERROR(mysql->mysql)`.
pub fn report_link_error(
    native_context: &mut dyn NativeContext,
    shared_link: &SharedLink,
) -> Result<(), NativeError> {
    let error_info = shared_link
        .borrow()
        .client_handle
        .as_ref()
        .map(|client_handle| client_handle.read_error_info().clone());
    match error_info {
        Some(error_info) => report_error_info(native_context, &error_info),
        None => Ok(()),
    }
}

/// php-src's `php_mysqli_report_index()`.
pub fn report_index_use(
    native_context: &mut dyn NativeContext,
    query_text: &[u8],
    server_status: u16,
) -> Result<(), NativeError> {
    const SERVER_QUERY_NO_GOOD_INDEX_USED: u16 = 16;
    const SERVER_QUERY_NO_INDEX_USED: u16 = 32;
    let index_text = if server_status & SERVER_QUERY_NO_GOOD_INDEX_USED != 0 {
        "Bad index"
    } else if server_status & SERVER_QUERY_NO_INDEX_USED != 0 {
        "No index"
    } else {
        return Ok(());
    };
    let mut message_bytes = format!("{index_text} used in query/prepared statement ").into_bytes();
    message_bytes.extend_from_slice(query_text);
    throw_sql_exception(native_context, "00000", 0, &message_bytes)
}

/// A row value as mysqlnd puts it in a zval.
pub fn convert_cell_value(cell_value: &CellValue) -> PhpValue {
    match cell_value {
        CellValue::Null => PhpValue::Null,
        CellValue::Int(int_value) => PhpValue::Int(*int_value),
        CellValue::Float(float_value) => PhpValue::Float(*float_value),
        CellValue::Bytes(byte_value) => PhpValue::String(byte_value.as_slice().into()),
    }
}

/// `MYSQLI_RETURN_LONG_INT`: an unsigned count as an int, or as a string
/// when it doesn't fit.
pub fn convert_unsigned_count(count_value: u64) -> PhpValue {
    if count_value < i64::MAX as u64 {
        PhpValue::Int(count_value as i64)
    } else {
        PhpValue::from(count_value.to_string().as_str())
    }
}

/// An affected-rows count: -1 for mysqlnd's `(uint64_t) -1`.
pub fn convert_affected_rows(affected_rows: Option<u64>) -> PhpValue {
    match affected_rows {
        None => PhpValue::Int(-1),
        Some(count_value) => convert_unsigned_count(count_value),
    }
}
