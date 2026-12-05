//! The `PDOStatement` and `PDORow` classes, ported from php-src's
//! `pdo_stmt.c`: binding parameters and columns, executing (with
//! emulated prepares through [`crate::sql_parser`]), the fetch modes,
//! iteration and the statement's errors.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativePropertyHandler,
    NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue, PropertyCheckKind,
};
use nphp_ext_api::{InternalIteratorPayload, IterationCursor};

use crate::pdo_driver::{
    BoundParam, ColumnInfo, FETCH_ORI_NEXT, PARAM_BOOL, PARAM_INT, PARAM_LOB, PARAM_NULL,
    PARAM_STR, PLACEHOLDER_NONE, ParamEvent, ParamKey, PdoFailure, PdoStatementDriver,
    StatementCore, describe_value_name,
};
use crate::pdo_handle::{self, ERR_NONE, NULL_EMPTY_STRING, NULL_TO_STRING, SharedHandle};
use crate::sql_parser::{self, ParamMapItems, ParamMapKey, ParseFailure, ParseOutcome};

/// php-src's `pdo_fetch_type`.
pub const FETCH_USE_DEFAULT: i64 = 0;
pub const FETCH_LAZY: i64 = 1;
pub const FETCH_ASSOC: i64 = 2;
pub const FETCH_NUM: i64 = 3;
pub const FETCH_BOTH: i64 = 4;
pub const FETCH_OBJ: i64 = 5;
pub const FETCH_BOUND: i64 = 6;
pub const FETCH_COLUMN: i64 = 7;
pub const FETCH_CLASS: i64 = 8;
pub const FETCH_INTO: i64 = 9;
pub const FETCH_FUNC: i64 = 10;
pub const FETCH_NAMED: i64 = 11;
pub const FETCH_KEY_PAIR: i64 = 12;
/// The flag bits of a fetch mode (php-src's `PDO_FETCH_FLAGS`).
pub const FETCH_FLAG_MASK: i64 = 0xFFFF_FFF0;
pub const FETCH_GROUP: i64 = 1 << 5;
pub const FETCH_UNIQUE: i64 = 1 << 6;
pub const FETCH_CLASSTYPE: i64 = 1 << 7;
pub const FETCH_PROPS_LATE: i64 = 1 << 8;
pub const FETCH_SERIALIZE: i64 = 1 << 9;
const FIRST_INVALID_FLAG: i64 = 1 << 10;

/// php-src's `pdo_stmt_t`, apart from the driver's data.
pub struct PdoStatementState {
    /// The connection; `None` for a statement PDO didn't make (php-src's
    /// `PHP_STMT_GET_OBJ` check).
    pub shared_handle: Option<SharedHandle>,
    /// The `PDO` object, kept alive by the statement.
    pub database_object: Option<ObjectHandle>,
    pub statement_driver: Option<Rc<dyn PdoStatementDriver>>,
    pub statement_core: StatementCore,
    pub bound_column_items: Vec<BoundParam>,
    pub param_map_items: Option<ParamMapItems>,
    pub column_items: Vec<ColumnInfo>,
    pub is_execute_incomplete: bool,
    pub is_in_fetch: bool,
    pub is_in_param_event: bool,
    pub default_fetch_type: i64,
    pub fetch_column: i64,
    pub fetch_class_name: Option<String>,
    pub fetch_ctor_args: Option<PhpArray>,
    pub fetch_callable: Option<PhpValue>,
    pub fetch_into_object: Option<ObjectHandle>,
    pub lazy_row: Option<nphp_ext_api::nphp_runtime::php_object::WeakObjectHandle>,
    pub query_string: PhpString,
    pub active_query_string: Option<PhpString>,
}

impl PdoStatementState {
    fn create_empty() -> Self {
        Self {
            shared_handle: None,
            database_object: None,
            statement_driver: None,
            statement_core: StatementCore {
                column_count: 0,
                has_columns: false,
                row_count: 0,
                is_executed: false,
                error_code: String::new(),
                bound_param_items: Vec::new(),
            },
            bound_column_items: Vec::new(),
            param_map_items: None,
            column_items: Vec::new(),
            is_execute_incomplete: false,
            is_in_fetch: false,
            is_in_param_event: false,
            default_fetch_type: FETCH_BOTH,
            fetch_column: 0,
            fetch_class_name: None,
            fetch_ctor_args: None,
            fetch_callable: None,
            fetch_into_object: None,
            lazy_row: None,
            query_string: PhpString::from(""),
            active_query_string: None,
        }
    }
}

/// The Rust data of a `PDOStatement` object.
pub struct PdoStatementPayload {
    pub state_cell: RefCell<PdoStatementState>,
    /// `queryString` was set: writing it again is an error.
    has_query_string: Cell<bool>,
    /// What holds the state while PHP code runs from inside it (a
    /// collation or a parameter's `__toString()`).
    busy_kind: Cell<BusyKind>,
}

/// What a statement is in the middle of, for php-src's re-entrancy
/// errors.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BusyKind {
    Idle,
    ParamHook,
    Executing,
}

impl ObjectPayload for PdoStatementPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let Ok(mut statement_state) = self.state_cell.try_borrow_mut() else {
            return Vec::new();
        };
        let mut owned_value_items = Vec::new();
        let column_items = std::mem::take(&mut statement_state.bound_column_items);
        let param_items = std::mem::take(&mut statement_state.statement_core.bound_param_items);
        for bound_param in param_items.into_iter().chain(column_items) {
            owned_value_items.push(bound_param.param_value);
            if let Some(driver_option) = bound_param.driver_option {
                owned_value_items.push(driver_option);
            }
        }
        if let Some(ctor_args) = statement_state.fetch_ctor_args.take() {
            owned_value_items.push(PhpValue::Array(ctor_args));
        }
        if let Some(fetch_callable) = statement_state.fetch_callable.take() {
            owned_value_items.push(fetch_callable);
        }
        if let Some(into_object) = statement_state.fetch_into_object.take() {
            owned_value_items.push(PhpValue::Object(into_object));
        }
        if let Some(database_object) = statement_state.database_object.take() {
            owned_value_items.push(PhpValue::Object(database_object));
        }
        owned_value_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn describe_property_write_error(
        &self,
        property_name: &PhpString,
        is_unset: bool,
        _class_name: &str,
    ) -> Option<String> {
        if property_name.get_byte_slice() != b"queryString" {
            return None;
        }
        // Only the first assignment, which initializes it, is allowed.
        if is_unset || self.has_query_string.get() {
            return Some("Property queryString is read only".to_string());
        }
        self.has_query_string.set(true);
        None
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(InternalIteratorPayload::create_payload(Box::new(
            StatementCursor {
                statement_object: object_handle.clone(),
                fetch_ahead: None,
                cursor_key: -1,
                is_started: false,
            },
        )))
    }
}

pub fn create_statement_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(PdoStatementPayload {
        state_cell: RefCell::new(PdoStatementState::create_empty()),
        has_query_string: Cell::new(false),
        busy_kind: Cell::new(BusyKind::Idle),
    })
}

fn read_statement_payload(statement_object: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    statement_object
        .get_native_payload()
        .filter(|object_payload| object_payload.as_any().is::<PdoStatementPayload>())
}

fn cast_statement_payload(object_payload: &Rc<dyn ObjectPayload>) -> &PdoStatementPayload {
    object_payload
        .as_any()
        .downcast_ref::<PdoStatementPayload>()
        .expect("checked by read_statement_payload")
}

/// Runs `state_update` on a statement's state.
fn update_state<ResultType>(
    statement_object: &ObjectHandle,
    state_update: impl FnOnce(&mut PdoStatementState) -> ResultType,
) -> Option<ResultType> {
    let object_payload = read_statement_payload(statement_object)?;
    let statement_payload = cast_statement_payload(&object_payload);
    let mut statement_state = statement_payload.state_cell.try_borrow_mut().ok()?;
    Some(state_update(&mut statement_state))
}

/// Ties a new statement to its connection (the start of
/// `PDO::prepare()` and `PDO::query()`).
pub fn attach_statement(
    statement_object: &ObjectHandle,
    shared_handle: &SharedHandle,
    database_object: &ObjectHandle,
    query_string: PhpString,
    active_query_string: Option<PhpString>,
    default_fetch_type: i64,
) {
    update_state(statement_object, |statement_state| {
        statement_state.shared_handle = Some(shared_handle.clone());
        statement_state.database_object = Some(database_object.clone());
        statement_state.query_string = query_string;
        statement_state.active_query_string = active_query_string;
        statement_state.default_fetch_type = default_fetch_type;
    });
}

pub fn set_statement_driver(
    statement_object: &ObjectHandle,
    statement_driver: Box<dyn PdoStatementDriver>,
) {
    update_state(statement_object, |statement_state| {
        statement_state.param_map_items = statement_driver.take_param_map_items();
        statement_state.statement_driver = Some(Rc::from(statement_driver));
    });
}

/// Unties a statement whose prepare failed, so it is freed as php-src
/// frees it.
pub fn detach_statement(statement_object: &ObjectHandle) {
    update_state(statement_object, |statement_state| {
        *statement_state = PdoStatementState::create_empty();
    });
}

/// Lets go of the `PDO` object (a failed `PDO::query()`'s statement,
/// which the connection keeps).
pub fn release_database_object(statement_object: &ObjectHandle) {
    update_state(statement_object, |statement_state| {
        statement_state.database_object = None;
    });
}

pub fn clear_statement_error(statement_object: &ObjectHandle) {
    update_state(statement_object, |statement_state| {
        statement_state.statement_core.error_code = ERR_NONE.to_string();
    });
}

pub fn read_error_code(statement_object: &ObjectHandle) -> String {
    update_state(statement_object, |statement_state| {
        statement_state.statement_core.error_code.clone()
    })
    .unwrap_or_default()
}

pub fn read_statement_driver(
    statement_object: &ObjectHandle,
) -> Option<Rc<dyn PdoStatementDriver>> {
    update_state(statement_object, |statement_state| {
        statement_state.statement_driver.clone()
    })
    .flatten()
}

/// Marks `queryString` as set (php-src writes it before the constructor
/// runs; afterwards it is read only).
pub fn mark_query_string_set(statement_object: &ObjectHandle) {
    if let Some(object_payload) = read_statement_payload(statement_object) {
        cast_statement_payload(&object_payload)
            .has_query_string
            .set(true);
    }
}

/// What a method works on (php-src's `PHP_STMT_GET_OBJ`).
struct StatementTarget {
    statement_object: ObjectHandle,
    object_payload: Rc<dyn ObjectPayload>,
    shared_handle: SharedHandle,
}

impl StatementTarget {
    fn get_payload(&self) -> &PdoStatementPayload {
        cast_statement_payload(&self.object_payload)
    }

    fn borrow_state(&self) -> Result<std::cell::RefMut<'_, PdoStatementState>, NativeError> {
        self.get_payload().state_cell.try_borrow_mut().map_err(|_| {
            NativeError::create_throw("Error", "Cannot use a PDOStatement while it is in use")
        })
    }

    fn read_driver(&self) -> Result<Rc<dyn PdoStatementDriver>, NativeError> {
        self.borrow_state()?
            .statement_driver
            .clone()
            .ok_or_else(|| {
                NativeError::create_throw("Error", "PDOStatement object is uninitialized")
            })
    }
}

fn read_statement_target_of(
    statement_object: &ObjectHandle,
    function_name: &str,
) -> Result<StatementTarget, NativeError> {
    let create_uninitialized_error = || {
        NativeError::create_throw(
            "Error",
            format!(
                "{} object is uninitialized",
                statement_object.get_display_class_name()
            ),
        )
    };
    let object_payload =
        read_statement_payload(statement_object).ok_or_else(create_uninitialized_error)?;
    let statement_payload = cast_statement_payload(&object_payload);
    let Ok(statement_state) = statement_payload.state_cell.try_borrow() else {
        return Err(create_busy_error(
            statement_payload.busy_kind.get(),
            function_name,
        ));
    };
    let shared_handle = statement_state
        .shared_handle
        .clone()
        .ok_or_else(create_uninitialized_error)?;
    drop(statement_state);
    Ok(StatementTarget {
        statement_object: statement_object.clone(),
        object_payload,
        shared_handle,
    })
}

fn read_statement_target(
    native_context: &mut dyn NativeContext,
) -> Result<StatementTarget, NativeError> {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "PDOStatement object is uninitialized")
    })?;
    read_statement_target_of(&this_object, &native_context.get_function_name())
}

/// php-src's errors for a statement used again from PHP code its own
/// execution or parameter hooks run.
fn create_busy_error(busy_kind: BusyKind, function_name: &str) -> NativeError {
    let method_name = function_name.rsplit("::").next().unwrap_or(function_name);
    let message_text = if busy_kind == BusyKind::ParamHook {
        "Cannot modify a PDOStatement while parameter hooks are running"
    } else if method_name.eq_ignore_ascii_case("execute") {
        "Cannot execute a PDOStatement while it is executing"
    } else if method_name.eq_ignore_ascii_case("closeCursor") {
        "Cannot close the cursor of a PDOStatement while it is executing"
    } else if method_name.len() >= 5 && method_name[..5].eq_ignore_ascii_case("fetch") {
        "Cannot fetch from a PDOStatement while it is executing"
    } else {
        "Cannot use a PDOStatement while it is executing"
    };
    NativeError::create_throw("Error", message_text)
}

/// Marks what the statement is doing while `run_step` runs, and restores
/// the previous mark after.
fn run_while_busy<T>(
    statement_target: &StatementTarget,
    busy_kind: BusyKind,
    run_step: impl FnOnce() -> T,
) -> T {
    let busy_cell = &statement_target.get_payload().busy_kind;
    let previous_kind = busy_cell.replace(busy_kind);
    let step_result = run_step();
    busy_cell.set(previous_kind);
    step_result
}

/// php-src's `PDO_HANDLE_STMT_ERR()`: reports the statement's error when
/// it has one.
pub fn report_statement_error(
    native_context: &mut dyn NativeContext,
    statement_object: &ObjectHandle,
) -> Result<(), NativeError> {
    let Ok(statement_target) = read_statement_target_of(statement_object, "") else {
        return Ok(());
    };
    report_target_error(native_context, &statement_target)
}

fn report_target_error(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
) -> Result<(), NativeError> {
    let (error_code, statement_driver) = {
        let statement_state = statement_target.borrow_state()?;
        (
            statement_state.statement_core.error_code.clone(),
            statement_state.statement_driver.clone(),
        )
    };
    if error_code == ERR_NONE {
        return Ok(());
    }
    pdo_handle::handle_error(
        native_context,
        &statement_target.shared_handle,
        Some((error_code.as_str(), statement_driver.as_deref())),
    )
}

/// Applies a driver failure to the statement: sets its code and reports
/// it (php-src's driver error then `PDO_HANDLE_STMT_ERR()`).
fn report_statement_failure(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    pdo_failure: PdoFailure,
) -> Result<(), NativeError> {
    match pdo_failure {
        PdoFailure::Native(native_error) => Err(native_error),
        PdoFailure::SqlState(sqlstate_code) => {
            statement_target.borrow_state()?.statement_core.error_code = sqlstate_code;
            report_target_error(native_context, statement_target)
        }
        PdoFailure::Quiet => report_target_error(native_context, statement_target),
    }
}

/// Stores a failure's SQLSTATE without reporting it (the reporting
/// happens later, as in php-src).
fn store_failure(
    statement_state: &mut PdoStatementState,
    pdo_failure: PdoFailure,
) -> Option<NativeError> {
    match pdo_failure {
        PdoFailure::Native(native_error) => Some(native_error),
        PdoFailure::SqlState(sqlstate_code) => {
            statement_state.statement_core.error_code = sqlstate_code;
            None
        }
        PdoFailure::Quiet => None,
    }
}

/// php-src's `pdo_raise_impl_error()` on a statement.
fn raise_statement_impl_error(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    sqlstate_code: &str,
    supplement_text: Option<&str>,
) -> Result<(), NativeError> {
    let mut statement_code = String::new();
    let raise_result = pdo_handle::raise_impl_error(
        native_context,
        &statement_target.shared_handle,
        Some(&mut statement_code),
        sqlstate_code,
        supplement_text,
    );
    statement_target.borrow_state()?.statement_core.error_code = statement_code;
    raise_result
}

/// php-src's `pdo_stmt_disallow_reentrant_param_event()`.
fn check_not_in_param_event(statement_target: &StatementTarget) -> Result<(), NativeError> {
    if statement_target.borrow_state()?.is_in_param_event {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot modify a PDOStatement while parameter hooks are running",
        ));
    }
    Ok(())
}

/// The connection's setting (`alloc_own_columns`, ...).
fn read_connection_setting(shared_handle: &SharedHandle) -> crate::pdo_driver::ConnectionSetting {
    shared_handle.borrow().connection_setting
}

/// php-src's `dispatch_param_event()`: false when a hook failed.
fn dispatch_param_event(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    param_event: ParamEvent,
) -> Result<bool, NativeError> {
    let connection_setting = read_connection_setting(&statement_target.shared_handle);
    if connection_setting.skipped_param_events & (1 << param_event as u8) != 0 {
        return Ok(true);
    }
    let statement_driver = statement_target.read_driver()?;
    if !statement_driver.has_param_hook() {
        return Ok(true);
    }
    let mut statement_state = statement_target.borrow_state()?;
    statement_state.is_in_param_event = true;
    let busy_cell = &statement_target.get_payload().busy_kind;
    let previous_kind = busy_cell.replace(BusyKind::ParamHook);
    let mut is_ok = true;
    let mut raised_error: Option<NativeError> = None;
    for is_param_pass in [true, false] {
        let mut param_items = if is_param_pass {
            std::mem::take(&mut statement_state.statement_core.bound_param_items)
        } else {
            std::mem::take(&mut statement_state.bound_column_items)
        };
        for bound_param in param_items.iter_mut() {
            if let Err(pdo_failure) = statement_driver.run_param_hook(
                native_context,
                &mut statement_state.statement_core,
                bound_param,
                param_event,
            ) {
                raised_error = store_failure(&mut statement_state, pdo_failure);
                is_ok = false;
                break;
            }
        }
        if is_param_pass {
            statement_state.statement_core.bound_param_items = param_items;
        } else {
            statement_state.bound_column_items = param_items;
        }
        if !is_ok {
            break;
        }
    }
    statement_state.is_in_param_event = false;
    busy_cell.set(previous_kind);
    if let Some(raised_error) = raised_error {
        return Err(raised_error);
    }
    Ok(is_ok)
}

/// php-src's `pdo_stmt_describe_columns()`.
fn describe_columns(
    statement_state: &mut PdoStatementState,
    statement_driver: &Rc<dyn PdoStatementDriver>,
    shared_handle: &SharedHandle,
) -> Result<bool, PdoFailure> {
    let (native_case, desired_case) = {
        let handle_state = shared_handle.borrow();
        (
            handle_state.connection_setting.native_case,
            handle_state.desired_case,
        )
    };
    let column_count = statement_state.statement_core.column_count.max(0);
    let mut column_items = Vec::with_capacity(column_count as usize);
    for column_number in 0..column_count {
        let mut column_info =
            statement_driver.describe_column(&mut statement_state.statement_core, column_number)?;
        if native_case != desired_case && desired_case != crate::pdo_driver::CASE_NATURAL {
            let name_bytes = column_info.column_name.get_byte_slice();
            column_info.column_name =
                PhpString::from(if desired_case == crate::pdo_driver::CASE_LOWER {
                    name_bytes.to_ascii_lowercase()
                } else {
                    name_bytes.to_ascii_uppercase()
                });
        }
        for bound_column in statement_state.bound_column_items.iter_mut() {
            if bound_column.param_name.as_ref() == Some(&column_info.column_name) {
                bound_column.param_number = column_number;
            }
        }
        column_items.push(column_info);
    }
    statement_state.column_items = column_items;
    statement_state.statement_core.has_columns = true;
    Ok(true)
}

/// Converts a value to a string, keeping the value's own conversions
/// (`try_convert_to_string()`).
fn convert_value_to_string(
    native_context: &mut dyn NativeContext,
    php_value: &PhpValue,
) -> Result<PhpValue, NativeError> {
    match php_value {
        PhpValue::String(_) => Ok(php_value.clone()),
        other_value => Ok(PhpValue::String(
            native_context.convert_to_string(other_value)?,
        )),
    }
}

/// php-src's `really_register_bound_param()`: false when it failed (after
/// reporting).
fn register_bound_param(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    mut bound_param: BoundParam,
    is_param: bool,
) -> Result<bool, NativeError> {
    let param_value = bound_param.read_param_value();
    let base_type = bound_param.param_type & !crate::pdo_driver::PARAM_FLAG_MASK;
    if base_type == PARAM_STR
        && bound_param.max_value_length <= 0
        && !matches!(param_value, PhpValue::Null)
    {
        let string_value = convert_value_to_string(native_context, &param_value)?;
        bound_param.write_param_value(string_value);
    } else if base_type == PARAM_INT && matches!(param_value, PhpValue::Bool(_)) {
        bound_param.write_param_value(PhpValue::Int(native_context.convert_to_int(&param_value)));
    } else if base_type == PARAM_BOOL && matches!(param_value, PhpValue::Int(_)) {
        bound_param.write_param_value(PhpValue::Bool(native_context.convert_to_bool(&param_value)));
    }
    bound_param.is_param = is_param;

    if !is_param && let Some(param_name) = bound_param.param_name.clone() {
        let statement_state = statement_target.borrow_state()?;
        if statement_state.statement_core.has_columns {
            if let Some(column_number) = statement_state
                .column_items
                .iter()
                .position(|column_info| column_info.column_name == param_name)
            {
                bound_param.param_number = column_number as i64;
            }
            if bound_param.param_number == -1 {
                drop(statement_state);
                raise_statement_impl_error(
                    native_context,
                    statement_target,
                    "HY000",
                    Some(&format!(
                        "Did not find column name '{}' in the defined columns; it will not be bound",
                        param_name.convert_to_lossy_text()
                    )),
                )?;
                return Ok(false);
            }
        }
    }

    if let Some(param_name) = &bound_param.param_name
        && is_param
        && param_name.get_byte_slice().first() != Some(&b':')
    {
        let mut prefixed_name = vec![b':'];
        prefixed_name.extend_from_slice(param_name.get_byte_slice());
        bound_param.param_name = Some(PhpString::from(prefixed_name));
    }

    if is_param && !rewrite_name_to_position(native_context, statement_target, &mut bound_param)? {
        return Ok(false);
    }

    let statement_driver = statement_target.read_driver()?;
    if statement_driver.has_param_hook() {
        let mut statement_state = statement_target.borrow_state()?;
        if let Err(pdo_failure) = statement_driver.run_param_hook(
            native_context,
            &mut statement_state.statement_core,
            &mut bound_param,
            ParamEvent::Normalize,
        ) {
            let raised_error = store_failure(&mut statement_state, pdo_failure);
            drop(statement_state);
            if let Some(raised_error) = raised_error {
                return Err(raised_error);
            }
            report_target_error(native_context, statement_target)?;
            return Ok(false);
        }
    }

    bound_param.param_key = match &bound_param.param_name {
        Some(param_name) => ParamKey::Name(param_name.clone()),
        None => ParamKey::Position(bound_param.param_number),
    };
    let mut statement_state = statement_target.borrow_state()?;
    let param_number = bound_param.param_number;
    let param_key = bound_param.param_key.clone();
    let param_table = if is_param {
        &mut statement_state.statement_core.bound_param_items
    } else {
        &mut statement_state.bound_column_items
    };
    if param_number >= 0 {
        param_table
            .retain(|existing_param| existing_param.param_key != ParamKey::Position(param_number));
    }
    let stored_index = match param_table
        .iter()
        .position(|existing_param| existing_param.param_key == param_key)
    {
        Some(existing_index) => {
            param_table[existing_index] = bound_param;
            existing_index
        }
        None => {
            param_table.push(bound_param);
            param_table.len() - 1
        }
    };
    if statement_driver.has_param_hook() {
        let PdoStatementState {
            statement_core,
            bound_column_items,
            ..
        } = &mut *statement_state;
        let mut stored_param = if is_param {
            statement_core.bound_param_items.remove(stored_index)
        } else {
            bound_column_items.remove(stored_index)
        };
        let hook_result = statement_driver.run_param_hook(
            native_context,
            statement_core,
            &mut stored_param,
            ParamEvent::Alloc,
        );
        match hook_result {
            Ok(()) => {
                if is_param {
                    statement_core
                        .bound_param_items
                        .insert(stored_index, stored_param);
                } else {
                    bound_column_items.insert(stored_index, stored_param);
                }
            }
            Err(pdo_failure) => {
                let raised_error = store_failure(&mut statement_state, pdo_failure);
                drop(statement_state);
                if let Some(raised_error) = raised_error {
                    return Err(raised_error);
                }
                report_target_error(native_context, statement_target)?;
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// php-src's `rewrite_name_to_position()`.
fn rewrite_name_to_position(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    bound_param: &mut BoundParam,
) -> Result<bool, NativeError> {
    let (param_map_items, has_template) = {
        let statement_state = statement_target.borrow_state()?;
        let has_template =
            statement_state
                .statement_driver
                .as_ref()
                .is_some_and(|statement_driver| {
                    statement_driver.get_named_rewrite_template().is_some()
                });
        (statement_state.param_map_items.clone(), has_template)
    };
    let Some(param_map_items) = param_map_items else {
        return Ok(true);
    };
    if has_template {
        return Ok(true);
    }
    let Some(param_name) = bound_param.param_name.clone() else {
        if let Some(mapped_name) = sql_parser::find_map_value(
            &param_map_items,
            &ParamMapKey::Position(bound_param.param_number),
        ) {
            bound_param.param_name = Some(mapped_name);
            return Ok(true);
        }
        raise_statement_impl_error(
            native_context,
            statement_target,
            "HY093",
            Some("parameter was not defined"),
        )?;
        return Ok(false);
    };
    for (map_position, (_, mapped_name)) in param_map_items.iter().enumerate() {
        if *mapped_name != param_name {
            continue;
        }
        if bound_param.param_number >= 0 {
            raise_statement_impl_error(
                native_context,
                statement_target,
                "IM001",
                Some(
                    "PDO refuses to handle repeating the same :named parameter for multiple positions with this driver, as it might be unsafe to do so.  Consider using a separate name for each parameter instead",
                ),
            )?;
            return Ok(false);
        }
        bound_param.param_number = map_position as i64;
        return Ok(true);
    }
    raise_statement_impl_error(
        native_context,
        statement_target,
        "HY093",
        Some("parameter was not defined"),
    )?;
    Ok(false)
}

/// `PDOStatement::execute()`.
pub fn run_execute(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_params = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Array(input_params) => Some(input_params),
        _ => None,
    };
    let statement_target = read_statement_target(native_context)?;
    check_not_in_param_event(&statement_target)?;
    let statement_driver = statement_target.read_driver()?;
    {
        let mut statement_state = statement_target.borrow_state()?;
        if statement_state.statement_core.is_executed
            && let Some(Err(pdo_failure)) =
                statement_driver.close_cursor(native_context, &mut statement_state.statement_core)
            && let Some(raised_error) = store_failure(&mut statement_state, pdo_failure)
        {
            return Err(raised_error);
        }
        statement_state.is_execute_incomplete = true;
        statement_state.statement_core.error_code = ERR_NONE.to_string();
    }
    if let Some(input_params) = input_params {
        let old_param_items = std::mem::take(
            &mut statement_target
                .borrow_state()?
                .statement_core
                .bound_param_items,
        );
        free_param_items(native_context, &statement_target, old_param_items)?;
        for (param_key, param_value) in input_params.iterate_entry_items() {
            let (param_name, param_number) = match param_key {
                ArrayKey::String(key_name) => (Some(key_name), -1),
                ArrayKey::Int(key_index) => (None, key_index),
            };
            let bound_param = BoundParam {
                param_key: ParamKey::Position(param_number),
                param_value: param_value.resolve_reference(),
                driver_option: None,
                param_number,
                param_name,
                max_value_length: 0,
                param_type: PARAM_STR,
                is_param: true,
                driver_data: None,
            };
            if !register_bound_param(native_context, &statement_target, bound_param, true)? {
                return Ok(PhpValue::Bool(false));
            }
        }
    }

    let placeholder_support = statement_driver.get_placeholder_support();
    let mut active_query: Option<PhpString> = None;
    if placeholder_support == PLACEHOLDER_NONE {
        match parse_statement_params(native_context, &statement_target, &statement_driver)? {
            Some(parsed_query) => {
                active_query = Some(parsed_query.clone());
                statement_target.borrow_state()?.active_query_string = Some(parsed_query);
            }
            None => return Ok(PhpValue::Bool(false)),
        }
    } else if !dispatch_param_event(native_context, &statement_target, ParamEvent::ExecPre)? {
        report_target_error(native_context, &statement_target)?;
        return Ok(PhpValue::Bool(false));
    }

    let execute_result = {
        let mut statement_state = statement_target.borrow_state()?;
        run_while_busy(&statement_target, BusyKind::Executing, || {
            statement_driver.execute_statement(
                native_context,
                &mut statement_state.statement_core,
                active_query.as_ref(),
            )
        })
    };
    match execute_result {
        Ok(()) => {
            let mut is_ok = true;
            {
                let mut statement_state = statement_target.borrow_state()?;
                statement_state.is_execute_incomplete = false;
                if !statement_state.statement_core.is_executed {
                    let connection_setting =
                        read_connection_setting(&statement_target.shared_handle);
                    if connection_setting.alloc_own_columns
                        && !statement_state.statement_core.has_columns
                    {
                        match describe_columns(
                            &mut statement_state,
                            &statement_driver,
                            &statement_target.shared_handle,
                        ) {
                            Ok(described) => is_ok = described,
                            Err(pdo_failure) => {
                                if let Some(raised_error) =
                                    store_failure(&mut statement_state, pdo_failure)
                                {
                                    return Err(raised_error);
                                }
                                is_ok = false;
                            }
                        }
                    }
                    statement_state.statement_core.is_executed = true;
                }
            }
            if is_ok
                && !dispatch_param_event(native_context, &statement_target, ParamEvent::ExecPost)?
            {
                report_target_error(native_context, &statement_target)?;
                return Ok(PhpValue::Bool(false));
            }
            Ok(PhpValue::Bool(is_ok))
        }
        Err(pdo_failure) => {
            report_statement_failure(native_context, &statement_target, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// Frees bound parameters, telling the driver (php-src's `param_dtor`).
fn free_param_items(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    mut param_items: Vec<BoundParam>,
) -> Result<(), NativeError> {
    let statement_driver = statement_target.read_driver()?;
    if statement_driver.has_param_hook() {
        let mut statement_state = statement_target.borrow_state()?;
        for bound_param in param_items.iter_mut() {
            let _ = statement_driver.run_param_hook(
                native_context,
                &mut statement_state.statement_core,
                bound_param,
                ParamEvent::Free,
            );
        }
    }
    drop(param_items);
    native_context.run_released_destructors()
}

/// Emulates the prepare: the query to send, `None` after reporting a
/// failure.
fn parse_statement_params(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    statement_driver: &Rc<dyn PdoStatementDriver>,
) -> Result<Option<PhpString>, NativeError> {
    let connection = pdo_handle::read_connection(&statement_target.shared_handle);
    let handle_view = statement_target.shared_handle.borrow().get_handle_view();
    let (query_string, param_items, mut param_map_items) = {
        let mut statement_state = statement_target.borrow_state()?;
        statement_state.active_query_string = None;
        let has_params = !statement_state.statement_core.bound_param_items.is_empty()
            || statement_state.statement_core.is_executed;
        let param_items = std::mem::take(&mut statement_state.statement_core.bound_param_items);
        let _ = has_params;
        (
            statement_state.query_string.clone(),
            param_items,
            statement_state.param_map_items.take(),
        )
    };
    let had_params = !param_items.is_empty();
    let mut quote_failed_code: Option<String> = None;
    let parse_result = {
        let mut quote_bytes = |native_context: &mut dyn NativeContext,
                               unquoted_bytes: &[u8],
                               param_type: i64| {
            match connection.quote_string(native_context, handle_view, unquoted_bytes, param_type) {
                None => None,
                Some(Ok(quoted_bytes)) => Some(Ok(quoted_bytes)),
                Some(Err(pdo_failure)) => {
                    if let PdoFailure::SqlState(sqlstate_code) = pdo_failure {
                        quote_failed_code = Some(sqlstate_code);
                    }
                    Some(Err(()))
                }
            }
        };
        sql_parser::parse_query_params(
            native_context,
            &query_string,
            sql_parser::ParseRequest {
                scanner_kind: connection.get_scanner_kind(),
                placeholder_support: statement_driver.get_placeholder_support(),
                named_rewrite_template: statement_driver.get_named_rewrite_template(),
                bound_param_items: if had_params { Some(&param_items) } else { None },
                param_map_items: &mut param_map_items,
            },
            &mut quote_bytes,
        )
    };
    {
        let mut statement_state = statement_target.borrow_state()?;
        statement_state.statement_core.bound_param_items = param_items;
        statement_state.param_map_items = param_map_items;
    }
    match parse_result {
        Ok(ParseOutcome::Unchanged) => {
            statement_target.borrow_state()?.active_query_string = Some(query_string.clone());
            Ok(Some(query_string))
        }
        Ok(ParseOutcome::Rewritten(rewritten_query)) => Ok(Some(rewritten_query)),
        Err(ParseFailure::ImplError(sqlstate_code, supplement_text)) => {
            raise_statement_impl_error(
                native_context,
                statement_target,
                sqlstate_code,
                Some(supplement_text),
            )?;
            Ok(None)
        }
        Err(ParseFailure::QuoteFailed) => {
            let handle_code = statement_target.shared_handle.borrow().error_code.clone();
            statement_target.borrow_state()?.statement_core.error_code =
                quote_failed_code.unwrap_or(handle_code);
            Ok(None)
        }
        Err(ParseFailure::Native(native_error)) => Err(native_error),
    }
}

/// The executer part of `PDO::query()`: true when the statement ran.
pub fn execute_for_query(
    native_context: &mut dyn NativeContext,
    statement_object: &ObjectHandle,
) -> Result<bool, NativeError> {
    let statement_target = read_statement_target_of(statement_object, "")?;
    let statement_driver = statement_target.read_driver()?;
    let active_query = statement_target.borrow_state()?.active_query_string.clone();
    let mut statement_state = statement_target.borrow_state()?;
    let execute_result = statement_driver.execute_statement(
        native_context,
        &mut statement_state.statement_core,
        if statement_driver.get_placeholder_support() == PLACEHOLDER_NONE {
            active_query.as_ref()
        } else {
            None
        },
    );
    match execute_result {
        Ok(()) => {
            let mut is_ok = true;
            if !statement_state.statement_core.is_executed {
                if read_connection_setting(&statement_target.shared_handle).alloc_own_columns {
                    match describe_columns(
                        &mut statement_state,
                        &statement_driver,
                        &statement_target.shared_handle,
                    ) {
                        Ok(described) => is_ok = described,
                        Err(pdo_failure) => {
                            if let Some(raised_error) =
                                store_failure(&mut statement_state, pdo_failure)
                            {
                                return Err(raised_error);
                            }
                            is_ok = false;
                        }
                    }
                }
                statement_state.statement_core.is_executed = true;
            }
            Ok(is_ok)
        }
        Err(pdo_failure) => {
            if let Some(raised_error) = store_failure(&mut statement_state, pdo_failure) {
                return Err(raised_error);
            }
            Ok(false)
        }
    }
}

/// php-src's `fetch_value()`: a column of the current row, converted to
/// `type_override` (or to a string with `PDO::ATTR_STRINGIFY_FETCHES`).
fn fetch_column_value(
    native_context: &mut dyn NativeContext,
    statement_state: &mut PdoStatementState,
    statement_driver: &Rc<dyn PdoStatementDriver>,
    shared_handle: &SharedHandle,
    column_number: i64,
    type_override: Option<i64>,
) -> Result<PhpValue, NativeError> {
    if column_number < 0 {
        return Err(NativeError::create_value_error(
            "Column index must be greater than or equal to 0",
        ));
    }
    if column_number >= statement_state.statement_core.column_count {
        return Err(NativeError::create_value_error("Invalid column index"));
    }
    let mut column_value = match statement_driver.read_column(
        native_context,
        &mut statement_state.statement_core,
        column_number,
        type_override,
    ) {
        Ok(column_value) => column_value,
        Err(PdoFailure::Native(native_error)) => return Err(native_error),
        Err(PdoFailure::SqlState(sqlstate_code)) => {
            statement_state.statement_core.error_code = sqlstate_code;
            PhpValue::Null
        }
        Err(PdoFailure::Quiet) => PhpValue::Null,
    };
    let (oracle_nulls, is_stringify) = {
        let handle_state = shared_handle.borrow();
        (handle_state.oracle_nulls, handle_state.is_stringify)
    };
    if oracle_nulls == NULL_EMPTY_STRING
        && matches!(&column_value, PhpValue::String(string_value) if string_value.is_empty())
    {
        column_value = PhpValue::Null;
    }
    let type_override = if is_stringify {
        Some(PARAM_STR)
    } else {
        type_override
    };
    if let Some(type_override) = type_override
        && !matches!(column_value, PhpValue::Null)
    {
        column_value = match type_override {
            PARAM_INT => PhpValue::Int(native_context.convert_to_int(&column_value)),
            PARAM_BOOL => PhpValue::Bool(native_context.convert_to_bool(&column_value)),
            PARAM_STR => match &column_value {
                PhpValue::Bool(false) => PhpValue::from("0"),
                PhpValue::Resource(stream_resource) => {
                    match nphp_ext_api::php_stream::PhpStream::find_resource_stream(stream_resource)
                    {
                        Some(lob_stream) => PhpValue::String(PhpString::from(
                            lob_stream.read_remaining(native_context, None),
                        )),
                        None => PhpValue::from(""),
                    }
                }
                other_value => PhpValue::String(native_context.convert_to_string(other_value)?),
            },
            PARAM_NULL => PhpValue::Null,
            PARAM_LOB => match &column_value {
                PhpValue::String(lob_bytes) => create_memory_stream(native_context, lob_bytes)?,
                _ => column_value,
            },
            _ => column_value,
        };
    }
    if matches!(column_value, PhpValue::Null) && oracle_nulls == NULL_TO_STRING {
        column_value = PhpValue::from("");
    }
    Ok(column_value)
}

/// A read-only memory stream with these bytes (php-src's
/// `php_stream_memory_open(TEMP_STREAM_READONLY, ...)`).
pub fn create_memory_stream(
    native_context: &mut dyn NativeContext,
    content_bytes: &PhpString,
) -> Result<PhpValue, NativeError> {
    use nphp_ext_api::php_stream::{PhpStream, StreamOpenFlag, open_stream};
    let Some(stream_resource) = open_stream(
        native_context,
        b"php://memory",
        b"w+b",
        StreamOpenFlag {
            use_include_path: false,
            report_errors: false,
            is_for_include: false,
            is_header_only: false,
        },
        None,
    )?
    else {
        return Ok(PhpValue::String(content_bytes.clone()));
    };
    if let Some(memory_stream) = PhpStream::find_resource_stream(&stream_resource) {
        memory_stream.write_bytes(native_context, content_bytes.get_byte_slice());
        memory_stream.seek_position(native_context, 0, 0);
    }
    Ok(PhpValue::Resource(stream_resource))
}

/// php-src's `do_fetch_common()`: false when there is no row (or on an
/// error, left in the statement's code).
fn fetch_common(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    fetch_orientation: i64,
    fetch_offset: i64,
) -> Result<bool, NativeError> {
    {
        let statement_state = statement_target.borrow_state()?;
        if !statement_state.statement_core.is_executed || statement_state.is_execute_incomplete {
            return Ok(false);
        }
    }
    if !dispatch_param_event(native_context, statement_target, ParamEvent::FetchPre)? {
        return Ok(false);
    }
    let statement_driver = statement_target.read_driver()?;
    {
        let mut statement_state = statement_target.borrow_state()?;
        let fetch_result = run_while_busy(statement_target, BusyKind::Executing, || {
            statement_driver.fetch_row(
                native_context,
                &mut statement_state.statement_core,
                fetch_orientation,
                fetch_offset,
            )
        });
        match fetch_result {
            Ok(true) => {}
            Ok(false) => return Ok(false),
            Err(pdo_failure) => {
                if let Some(raised_error) = store_failure(&mut statement_state, pdo_failure) {
                    return Err(raised_error);
                }
                return Ok(false);
            }
        }
        if !statement_state.statement_core.has_columns {
            match describe_columns(
                &mut statement_state,
                &statement_driver,
                &statement_target.shared_handle,
            ) {
                Ok(true) => {}
                Ok(false) => return Ok(false),
                Err(pdo_failure) => {
                    if let Some(raised_error) = store_failure(&mut statement_state, pdo_failure) {
                        return Err(raised_error);
                    }
                    return Ok(false);
                }
            }
        }
    }
    if !dispatch_param_event(native_context, statement_target, ParamEvent::FetchPost)? {
        return Ok(false);
    }
    // Update the bound column variables.
    let mut statement_state = statement_target.borrow_state()?;
    let column_items = std::mem::take(&mut statement_state.bound_column_items);
    let mut update_error: Option<NativeError> = None;
    for bound_column in &column_items {
        if bound_column.param_number < 0 {
            continue;
        }
        let PhpValue::Reference(column_reference) = &bound_column.param_value else {
            continue;
        };
        match fetch_column_value(
            native_context,
            &mut statement_state,
            &statement_driver,
            &statement_target.shared_handle,
            bound_column.param_number,
            Some(bound_column.param_type),
        ) {
            Ok(column_value) => column_reference.set_value(column_value),
            Err(native_error) => {
                update_error = Some(native_error);
                break;
            }
        }
    }
    statement_state.bound_column_items = column_items;
    if let Some(update_error) = update_error {
        return Err(update_error);
    }
    Ok(true)
}

/// The column values of the current row, from `first_column` on.
fn collect_row_values(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    first_column: i64,
) -> Result<Vec<(PhpString, PhpValue)>, NativeError> {
    let statement_driver = statement_target.read_driver()?;
    let mut statement_state = statement_target.borrow_state()?;
    let column_count = statement_state.statement_core.column_count;
    let mut value_items = Vec::new();
    for column_number in first_column..column_count {
        let column_value = fetch_column_value(
            native_context,
            &mut statement_state,
            &statement_driver,
            &statement_target.shared_handle,
            column_number,
            None,
        )?;
        let column_name = statement_state
            .column_items
            .get(column_number as usize)
            .map(|column_info| column_info.column_name.clone())
            .unwrap_or_else(|| PhpString::from(""));
        value_items.push((column_name, column_value));
    }
    Ok(value_items)
}

/// One column of the current row.
fn fetch_single_value(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    column_number: i64,
) -> Result<PhpValue, NativeError> {
    let statement_driver = statement_target.read_driver()?;
    let mut statement_state = statement_target.borrow_state()?;
    fetch_column_value(
        native_context,
        &mut statement_state,
        &statement_driver,
        &statement_target.shared_handle,
        column_number,
        None,
    )
}

/// php-src's `pdo_do_key_pair_fetch()`.
fn fetch_key_pair(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    pair_container: &mut PhpArray,
) -> Result<bool, NativeError> {
    if !fetch_common(native_context, statement_target, FETCH_ORI_NEXT, 0)? {
        return Ok(false);
    }
    if statement_target.borrow_state()?.statement_core.column_count != 2 {
        raise_statement_impl_error(
            native_context,
            statement_target,
            "HY000",
            Some(
                "PDO::FETCH_KEY_PAIR fetch mode requires the result set to contain exactly 2 columns.",
            ),
        )?;
        return Ok(false);
    }
    let key_value = fetch_single_value(native_context, statement_target, 0)?;
    let pair_value = fetch_single_value(native_context, statement_target, 1)?;
    let array_key = match key_value {
        PhpValue::Int(int_key) => ArrayKey::Int(int_key),
        other_value => {
            ArrayKey::create_from_string(native_context.convert_to_string(&other_value)?)
        }
    };
    pair_container.set_value(array_key, pair_value);
    Ok(true)
}

/// Calls a fetched object's constructor with the fetch's arguments
/// (php-src's `pdo_call_fetch_object_constructor()`).
fn call_fetch_constructor(
    native_context: &mut dyn NativeContext,
    fetched_object: &ObjectHandle,
    class_name: &str,
    ctor_args: Option<&PhpArray>,
) -> Result<(), NativeError> {
    let argument_array = ctor_args.cloned().unwrap_or_else(PhpArray::create_empty);
    native_context.get_engine_inspector().call_function_target(
        &nphp_ext_api::FunctionTarget::ClassMethod {
            class_name: PhpString::from(class_name),
            method_name: PhpString::from("__construct"),
        },
        Some(fetched_object.clone()),
        &argument_array,
    )?;
    Ok(())
}

/// php-src's `do_fetch()` of the next row: `None` when there is no row
/// (or on an error).
fn fetch_row_value(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    fetch_mode: i64,
    group_key: Option<&mut PhpValue>,
) -> Result<Option<PhpValue>, NativeError> {
    fetch_positioned_value(
        native_context,
        statement_target,
        fetch_mode,
        group_key,
        (FETCH_ORI_NEXT, 0),
    )
}

/// php-src's `do_fetch()` of the row a scrollable cursor's orientation and
/// offset name: `None` when there is no row (or on an error).
fn fetch_positioned_value(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    fetch_mode: i64,
    group_key: Option<&mut PhpValue>,
    (fetch_orientation, fetch_offset): (i64, i64),
) -> Result<Option<PhpValue>, NativeError> {
    let fetch_mode = if fetch_mode == FETCH_USE_DEFAULT {
        statement_target.borrow_state()?.default_fetch_type
    } else {
        fetch_mode
    };
    let fetch_flags = fetch_mode & FETCH_FLAG_MASK;
    let fetch_type = fetch_mode & !FETCH_FLAG_MASK;
    if !fetch_common(
        native_context,
        statement_target,
        fetch_orientation,
        fetch_offset,
    )? {
        return Ok(None);
    }
    if fetch_type == FETCH_BOUND {
        return Ok(Some(PhpValue::Bool(true)));
    }
    if fetch_type == FETCH_LAZY {
        return Ok(Some(PhpValue::Object(create_lazy_row(
            native_context,
            statement_target,
        )?)));
    }
    if fetch_type == FETCH_COLUMN {
        let (fetch_column, column_count) = {
            let statement_state = statement_target.borrow_state()?;
            (
                statement_state.fetch_column,
                statement_state.statement_core.column_count,
            )
        };
        let mut column_number = fetch_column;
        if fetch_flags & (FETCH_GROUP | FETCH_UNIQUE) != 0 && fetch_column == -1 {
            column_number = 1;
        }
        if column_number < 0 {
            return Err(NativeError::create_value_error(
                "Column index must be greater than or equal to 0",
            ));
        }
        if column_number >= column_count {
            return Err(NativeError::create_value_error("Invalid column index"));
        }
        let row_value = if fetch_flags == FETCH_GROUP && fetch_column == -1 {
            fetch_single_value(native_context, statement_target, 1)?
        } else if fetch_flags == FETCH_GROUP && column_number != 0 {
            fetch_single_value(native_context, statement_target, 0)?
        } else {
            fetch_single_value(native_context, statement_target, column_number)?
        };
        if let Some(group_key) = group_key {
            let key_value = if fetch_flags == FETCH_GROUP && fetch_column > 0 {
                fetch_single_value(native_context, statement_target, column_number)?
            } else {
                fetch_single_value(native_context, statement_target, 0)?
            };
            *group_key = PhpValue::String(native_context.convert_to_string(&key_value)?);
        }
        return Ok(Some(row_value));
    }

    statement_target.borrow_state()?.is_in_fetch = true;
    let fetch_result = fetch_structured_row(
        native_context,
        statement_target,
        fetch_type,
        fetch_flags,
        group_key,
    );
    if let Ok(mut statement_state) = statement_target.borrow_state() {
        statement_state.is_in_fetch = false;
    }
    fetch_result
}

/// The row kinds of `do_fetch()` that build an array or an object.
fn fetch_structured_row(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    fetch_type: i64,
    fetch_flags: i64,
    group_key: Option<&mut PhpValue>,
) -> Result<Option<PhpValue>, NativeError> {
    let mut first_column = 0;
    let mut row_object: Option<ObjectHandle> = None;
    let mut scope_class: Vec<u8> = Vec::new();
    let mut fetch_class_name = String::new();
    let mut ctor_args: Option<PhpArray> = None;
    let mut fetch_callable: Option<PhpValue> = None;
    match fetch_type {
        FETCH_ASSOC | FETCH_BOTH | FETCH_NUM | FETCH_NAMED => {}
        FETCH_OBJ => {
            row_object = Some(native_context.create_bare_object("stdClass")?);
            scope_class = b"stdClass".to_vec();
        }
        FETCH_CLASS => {
            let (class_name, class_ctor_args) = {
                let statement_state = statement_target.borrow_state()?;
                (
                    statement_state.fetch_class_name.clone(),
                    statement_state.fetch_ctor_args.clone(),
                )
            };
            let mut found_class: Option<String> = class_name;
            if fetch_flags & FETCH_CLASSTYPE != 0 {
                let class_value =
                    fetch_single_value(native_context, statement_target, first_column)?;
                first_column += 1;
                if let PhpValue::String(class_text) = &class_value {
                    found_class = native_context
                        .find_class_name(&class_text.convert_to_lossy_text(), true)
                        .map(|found_name| found_name.convert_to_lossy_text());
                }
                if found_class.is_none() {
                    found_class = Some("stdClass".to_string());
                }
            } else if found_class.is_none() {
                raise_statement_impl_error(
                    native_context,
                    statement_target,
                    "HY000",
                    Some("No fetch class specified"),
                )?;
                return Ok(None);
            }
            fetch_class_name = found_class.unwrap_or_else(|| "stdClass".to_string());
            ctor_args = class_ctor_args;
            if fetch_flags & FETCH_SERIALIZE != 0 {
                if !crate::is_class_derived(native_context, &fetch_class_name, "Serializable") {
                    raise_statement_impl_error(
                        native_context,
                        statement_target,
                        "HY000",
                        Some("cannot unserialize class"),
                    )?;
                    return Ok(None);
                }
            } else {
                let new_object = native_context.create_bare_object(&fetch_class_name)?;
                if fetch_flags & FETCH_PROPS_LATE != 0
                    && crate::find_constructor_access(native_context, &fetch_class_name).is_some()
                {
                    call_fetch_constructor(
                        native_context,
                        &new_object,
                        &fetch_class_name,
                        ctor_args.as_ref(),
                    )?;
                }
                row_object = Some(new_object);
            }
            scope_class = fetch_class_name.as_bytes().to_vec();
        }
        FETCH_INTO => {
            let into_object = statement_target.borrow_state()?.fetch_into_object.clone();
            let Some(into_object) = into_object else {
                raise_statement_impl_error(
                    native_context,
                    statement_target,
                    "HY000",
                    Some("No fetch-into object specified."),
                )?;
                return Ok(None);
            };
            row_object = Some(into_object);
            // php-src writes as the global scope would: a class unrelated
            // to the object's sees only its public properties.
            scope_class = b"stdClass".to_vec();
        }
        FETCH_FUNC => {
            fetch_callable = statement_target.borrow_state()?.fetch_callable.clone();
            if fetch_callable.is_none() {
                raise_statement_impl_error(
                    native_context,
                    statement_target,
                    "HY000",
                    Some("No fetch function specified"),
                )?;
                return Ok(None);
            }
        }
        _ => return Ok(None),
    }

    if let Some(group_key) = group_key {
        let key_value = fetch_single_value(native_context, statement_target, first_column)?;
        *group_key = PhpValue::String(native_context.convert_to_string(&key_value)?);
        first_column += 1;
    }

    if fetch_type == FETCH_CLASS && fetch_flags & FETCH_SERIALIZE != 0 {
        let serialized_value = fetch_single_value(native_context, statement_target, first_column)?;
        first_column += 1;
        let serialized_text = match serialized_value {
            PhpValue::String(serialized_text) => serialized_text,
            _ => PhpString::from(""),
        };
        let new_object = native_context.create_bare_object(&fetch_class_name)?;
        native_context.call_method(
            &new_object,
            "unserialize",
            vec![PhpValue::String(serialized_text)],
        )?;
        row_object = Some(new_object);
    }

    let value_items = collect_row_values(native_context, statement_target, first_column)?;
    let row_value = match fetch_type {
        FETCH_ASSOC | FETCH_BOTH | FETCH_NUM | FETCH_NAMED => {
            let mut row_array = PhpArray::create_empty();
            for (column_offset, (column_name, column_value)) in value_items.into_iter().enumerate()
            {
                let column_number = first_column + column_offset as i64;
                match fetch_type {
                    FETCH_ASSOC => {
                        row_array
                            .set_value(ArrayKey::create_from_string(column_name), column_value);
                    }
                    FETCH_BOTH => {
                        row_array.set_value(
                            ArrayKey::create_from_string(column_name),
                            column_value.clone(),
                        );
                        if !row_array.contains_key(&ArrayKey::Int(column_number)) {
                            row_array.set_value(ArrayKey::Int(column_number), column_value);
                        }
                    }
                    FETCH_NAMED => {
                        let name_key = ArrayKey::String(column_name);
                        match row_array.get_value_mut(&name_key) {
                            Some(PhpValue::Array(name_group)) => {
                                let _ = name_group.push_value(column_value);
                            }
                            Some(existing_value) => {
                                let first_value = std::mem::take(existing_value);
                                *existing_value = PhpValue::Array(PhpArray::create_list(vec![
                                    first_value,
                                    column_value,
                                ]));
                            }
                            None => row_array.set_value(name_key, column_value),
                        }
                    }
                    _ => {
                        let _ = row_array.push_value(column_value);
                    }
                }
            }
            PhpValue::Array(row_array)
        }
        FETCH_OBJ | FETCH_CLASS | FETCH_INTO => {
            let Some(row_object) = row_object else {
                return Ok(None);
            };
            for (column_name, column_value) in value_items {
                native_context
                    .get_engine_inspector()
                    .write_scoped_property(
                        &row_object,
                        &scope_class,
                        column_name.get_byte_slice(),
                        column_value,
                        false,
                    )?;
            }
            if fetch_type == FETCH_CLASS
                && fetch_flags & (FETCH_PROPS_LATE | FETCH_SERIALIZE) == 0
                && crate::find_constructor_access(native_context, &fetch_class_name).is_some()
            {
                call_fetch_constructor(
                    native_context,
                    &row_object,
                    &fetch_class_name,
                    ctor_args.as_ref(),
                )?;
            }
            PhpValue::Object(row_object)
        }
        FETCH_FUNC => {
            let argument_items = value_items
                .into_iter()
                .map(|(_, column_value)| column_value)
                .collect();
            let fetch_callable = fetch_callable.unwrap_or_default();
            native_context.call_value(&fetch_callable, argument_items)?
        }
        _ => return Ok(None),
    };
    Ok(Some(row_value))
}

/// php-src's `pdo_verify_fetch_mode()`.
fn verify_fetch_mode(
    native_context: &mut dyn NativeContext,
    default_mode: i64,
    fetch_mode: i64,
    mode_argument_number: usize,
    is_fetch_all: bool,
) -> Result<(), NativeError> {
    let create_mode_error = |native_context: &mut dyn NativeContext, error_text: &str| {
        native_context.create_argument_error("ValueError", mode_argument_number, "mode", error_text)
    };
    if !(0..FIRST_INVALID_FLAG).contains(&fetch_mode) {
        return Err(create_mode_error(
            native_context,
            "must be a bitmask of PDO::FETCH_* constants",
        ));
    }
    let mut fetch_flags = fetch_mode & FETCH_FLAG_MASK;
    let mut fetch_type = fetch_mode & !FETCH_FLAG_MASK;
    if fetch_type == FETCH_USE_DEFAULT {
        fetch_flags = default_mode & FETCH_FLAG_MASK;
        fetch_type = default_mode & !FETCH_FLAG_MASK;
    }
    if fetch_flags != 0 {
        let has_class_flags =
            fetch_flags & (FETCH_CLASSTYPE | FETCH_PROPS_LATE | FETCH_SERIALIZE) != 0;
        if has_class_flags && fetch_type != FETCH_CLASS {
            return Err(create_mode_error(
                native_context,
                "cannot use PDO::FETCH_CLASSTYPE, PDO::FETCH_PROPS_LATE, or PDO::FETCH_SERIALIZE fetch flags with a fetch mode other than PDO::FETCH_CLASS",
            ));
        }
        if fetch_flags & FETCH_SERIALIZE != 0 {
            native_context.report_deprecation("The PDO::FETCH_SERIALIZE mode is deprecated");
        }
    }
    match fetch_type {
        FETCH_FUNC if !is_fetch_all => Err(create_mode_error(
            native_context,
            "PDO::FETCH_FUNC can only be used with PDOStatement::fetchAll()",
        )),
        FETCH_LAZY if is_fetch_all => Err(create_mode_error(
            native_context,
            "PDO::FETCH_LAZY cannot be used with PDOStatement::fetchAll()",
        )),
        FETCH_INTO if is_fetch_all => Err(create_mode_error(
            native_context,
            "PDO::FETCH_INTO cannot be used with PDOStatement::fetchAll()",
        )),
        FETCH_FUNC | FETCH_LAZY | FETCH_INTO | FETCH_ASSOC | FETCH_NUM | FETCH_BOTH | FETCH_OBJ
        | FETCH_BOUND | FETCH_COLUMN | FETCH_CLASS | FETCH_NAMED | FETCH_KEY_PAIR => Ok(()),
        _ => Err(create_mode_error(
            native_context,
            "must be a bitmask of PDO::FETCH_* constants",
        )),
    }
}

/// `PDOStatement::fetch()`.
pub fn run_fetch(native_context: &mut dyn NativeContext) -> NativeResult {
    let fetch_mode = native_context
        .read_optional_int_argument(0)
        .unwrap_or(FETCH_USE_DEFAULT);
    let fetch_orientation = native_context
        .read_optional_int_argument(1)
        .unwrap_or(FETCH_ORI_NEXT);
    let fetch_offset = native_context.read_optional_int_argument(2).unwrap_or(0);
    let statement_target = read_statement_target(native_context)?;
    let default_mode = {
        let mut statement_state = statement_target.borrow_state()?;
        statement_state.statement_core.error_code = ERR_NONE.to_string();
        statement_state.default_fetch_type
    };
    verify_fetch_mode(native_context, default_mode, fetch_mode, 1, false)?;
    if fetch_mode & !FETCH_FLAG_MASK == FETCH_KEY_PAIR {
        let mut pair_container = PhpArray::create_empty();
        if !fetch_key_pair(native_context, &statement_target, &mut pair_container)? {
            report_target_error(native_context, &statement_target)?;
            return Ok(PhpValue::Bool(false));
        }
        return Ok(PhpValue::Array(pair_container));
    }
    match fetch_positioned_value(
        native_context,
        &statement_target,
        fetch_mode,
        None,
        (fetch_orientation, fetch_offset),
    )? {
        Some(row_value) => Ok(row_value),
        None => {
            report_target_error(native_context, &statement_target)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDOStatement::fetchObject()`.
pub fn run_fetch_object(native_context: &mut dyn NativeContext) -> NativeResult {
    let class_name = native_context.read_optional_string_argument(0);
    let ctor_args = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Array(ctor_args) => Some(ctor_args),
        _ => None,
    };
    let statement_target = read_statement_target(native_context)?;
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    let class_name = match class_name {
        Some(class_name) => {
            match native_context.find_class_name(&class_name.convert_to_lossy_text(), true) {
                Some(found_name) => found_name.convert_to_lossy_text(),
                None => {
                    return Err(native_context.create_argument_error(
                        "TypeError",
                        1,
                        "class",
                        &format!(
                            "must be a valid class name, {} given",
                            class_name.convert_to_lossy_text()
                        ),
                    ));
                }
            }
        }
        None => "stdClass".to_string(),
    };
    if ctor_args
        .as_ref()
        .is_some_and(|ctor_args| !ctor_args.is_empty())
        && crate::find_constructor_access(native_context, &class_name).is_none()
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "constructorArgs",
            "must be empty when class provided in argument #1 ($class) does not have a constructor",
        ));
    }
    let (old_class, old_args) = {
        let mut statement_state = statement_target.borrow_state()?;
        let old_class = statement_state.fetch_class_name.replace(class_name);
        let old_args = std::mem::replace(&mut statement_state.fetch_ctor_args, ctor_args);
        (old_class, old_args)
    };
    let fetch_result = fetch_row_value(native_context, &statement_target, FETCH_CLASS, None);
    {
        let mut statement_state = statement_target.borrow_state()?;
        statement_state.fetch_class_name = old_class;
        statement_state.fetch_ctor_args = old_args;
    }
    match fetch_result? {
        Some(row_value) => Ok(row_value),
        None => {
            report_target_error(native_context, &statement_target)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDOStatement::fetchColumn()`.
pub fn run_fetch_column(native_context: &mut dyn NativeContext) -> NativeResult {
    let column_number = native_context.read_optional_int_argument(0).unwrap_or(0);
    let statement_target = read_statement_target(native_context)?;
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    if !fetch_common(native_context, &statement_target, FETCH_ORI_NEXT, 0)? {
        report_target_error(native_context, &statement_target)?;
        return Ok(PhpValue::Bool(false));
    }
    fetch_single_value(native_context, &statement_target, column_number)
}

/// `PDOStatement::fetchAll()`.
pub fn run_fetch_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut fetch_mode = native_context
        .read_optional_int_argument(0)
        .unwrap_or(FETCH_USE_DEFAULT);
    let variadic_items = crate::read_variadic_items(native_context, 1);
    let argument_count = 1 + variadic_items.len();
    let second_argument = match variadic_items.first().map(PhpValue::resolve_reference) {
        None | Some(PhpValue::Null) => None,
        Some(other_value) => Some(other_value),
    };
    let ctor_args = match variadic_items.get(1).map(PhpValue::resolve_reference) {
        Some(PhpValue::Array(ctor_args)) => Some(ctor_args),
        _ => None,
    };
    let statement_target = read_statement_target(native_context)?;
    let default_mode = statement_target.borrow_state()?.default_fetch_type;
    verify_fetch_mode(native_context, default_mode, fetch_mode, 1, true)?;
    let mut fetch_type = fetch_mode & !FETCH_FLAG_MASK;
    let mut fetch_flags = fetch_mode & FETCH_FLAG_MASK;
    let function_name = native_context.get_function_name();
    let (old_class, old_args, old_column) = {
        let statement_state = statement_target.borrow_state()?;
        (
            statement_state.fetch_class_name.clone(),
            statement_state.fetch_ctor_args.clone(),
            statement_state.fetch_column,
        )
    };
    match fetch_type {
        FETCH_CLASS => {
            let class_name = match &second_argument {
                Some(PhpValue::String(class_text)) => {
                    match native_context.find_class_name(&class_text.convert_to_lossy_text(), true)
                    {
                        Some(found_name) => found_name.convert_to_lossy_text(),
                        None => {
                            return Err(create_variadic_error(
                                native_context,
                                "TypeError",
                                2,
                                "must be a valid class",
                            ));
                        }
                    }
                }
                Some(other_value) => {
                    return Err(NativeError::create_type_error(format!(
                        "{function_name}(): Argument #2 must be of type string, {} given",
                        describe_value_name(other_value)
                    )));
                }
                None => "stdClass".to_string(),
            };
            let mut statement_state = statement_target.borrow_state()?;
            if let Some(ctor_args) = &ctor_args
                && !ctor_args.is_empty()
            {
                drop(statement_state);
                if crate::find_constructor_access(native_context, &class_name).is_none() {
                    return Err(NativeError::create_value_error(format!(
                        "{function_name}(): Argument #3 must be empty when class provided in argument #2 ($class) does not have a constructor"
                    )));
                }
                statement_state = statement_target.borrow_state()?;
                statement_state.fetch_ctor_args = Some(ctor_args.clone());
            }
            statement_state.fetch_class_name = Some(class_name);
        }
        FETCH_FUNC => {
            if argument_count != 2 {
                return Err(NativeError::create_throw(
                    "ArgumentCountError",
                    format!(
                        "{function_name}() expects exactly 2 argument for PDO::FETCH_FUNC, {argument_count} given"
                    ),
                ));
            }
            let Some(fetch_callable) = second_argument.clone() else {
                return Err(NativeError::create_type_error(format!(
                    "{function_name}(): Argument #2 must be a callable, null given"
                )));
            };
            if !native_context.check_callable(&fetch_callable) {
                return Err(NativeError::create_type_error(
                    "User-supplied function must be a valid callback",
                ));
            }
            statement_target.borrow_state()?.fetch_callable = Some(fetch_callable);
        }
        FETCH_COLUMN => {
            if argument_count > 2 {
                return Err(NativeError::create_throw(
                    "ArgumentCountError",
                    format!(
                        "{function_name}() expects at most 2 argument for the fetch mode provided, {argument_count} given"
                    ),
                ));
            }
            let fetch_column = match &second_argument {
                Some(PhpValue::Int(column_number)) => {
                    if *column_number < 0 {
                        return Err(NativeError::create_value_error(format!(
                            "{function_name}(): Argument #2 must be greater than or equal to 0"
                        )));
                    }
                    *column_number
                }
                Some(other_value) => {
                    return Err(NativeError::create_type_error(format!(
                        "{function_name}(): Argument #2 must be of type int, {} given",
                        describe_value_name(other_value)
                    )));
                }
                None => {
                    if fetch_flags & (FETCH_GROUP | FETCH_UNIQUE) != 0 {
                        -1
                    } else {
                        0
                    }
                }
            };
            statement_target.borrow_state()?.fetch_column = fetch_column;
        }
        _ => {
            if argument_count > 1 {
                return Err(NativeError::create_throw(
                    "ArgumentCountError",
                    format!(
                        "{function_name}() expects exactly 1 argument for the fetch mode provided, {argument_count} given"
                    ),
                ));
            }
        }
    }
    if fetch_type == FETCH_USE_DEFAULT {
        fetch_flags |= default_mode & FETCH_FLAG_MASK;
        fetch_type = default_mode & !FETCH_FLAG_MASK;
        fetch_mode = fetch_type | fetch_flags;
    }
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();

    let mut result_array = PhpArray::create_empty();
    let fetch_result = (|| -> Result<(), NativeError> {
        if fetch_type == FETCH_KEY_PAIR {
            while fetch_key_pair(native_context, &statement_target, &mut result_array)? {}
            return Ok(());
        }
        if fetch_flags & (FETCH_GROUP | FETCH_UNIQUE) != 0 {
            loop {
                let mut group_key = PhpValue::Null;
                let Some(row_value) = fetch_row_value(
                    native_context,
                    &statement_target,
                    fetch_mode | fetch_flags,
                    Some(&mut group_key),
                )?
                else {
                    break;
                };
                let PhpValue::String(group_name) = group_key else {
                    continue;
                };
                let group_array_key = ArrayKey::create_from_string(group_name);
                if fetch_flags & FETCH_UNIQUE == FETCH_UNIQUE {
                    result_array.set_value(group_array_key, row_value);
                } else {
                    match result_array.get_value_mut(&group_array_key) {
                        Some(PhpValue::Array(group_array)) => {
                            let _ = group_array.push_value(row_value);
                        }
                        _ => {
                            result_array.set_value(
                                group_array_key,
                                PhpValue::Array(PhpArray::create_list(vec![row_value])),
                            );
                        }
                    }
                }
            }
        } else {
            while let Some(row_value) =
                fetch_row_value(native_context, &statement_target, fetch_mode, None)?
            {
                let _ = result_array.push_value(row_value);
            }
        }
        Ok(())
    })();
    {
        let mut statement_state = statement_target.borrow_state()?;
        statement_state.fetch_class_name = old_class;
        statement_state.fetch_ctor_args = old_args;
        if fetch_type == FETCH_COLUMN && old_column != statement_state.fetch_column {
            // php-src keeps the column set by fetchAll() for later fetches.
        }
    }
    fetch_result?;
    let error_code = statement_target
        .borrow_state()?
        .statement_core
        .error_code
        .clone();
    if error_code != ERR_NONE {
        report_target_error(native_context, &statement_target)?;
        return Ok(PhpValue::Array(PhpArray::create_empty()));
    }
    Ok(PhpValue::Array(result_array))
}

/// `bindParam()`, `bindColumn()` (php-src's `register_bound_param()`) and
/// `bindValue()`.
fn bind_value_common(
    native_context: &mut dyn NativeContext,
    is_param: bool,
    is_by_reference: bool,
) -> NativeResult {
    let param_id = native_context.read_argument(0).resolve_reference();
    let param_value = if is_by_reference {
        match native_context.read_reference_argument(1) {
            Some(param_reference) => PhpValue::Reference(param_reference),
            None => native_context.read_argument(1),
        }
    } else {
        native_context.read_argument(1).resolve_reference()
    };
    let param_type = native_context
        .read_optional_int_argument(2)
        .unwrap_or(PARAM_STR);
    let max_value_length = if is_by_reference {
        native_context.read_optional_int_argument(3).unwrap_or(0)
    } else {
        0
    };
    let driver_option = if is_by_reference && native_context.is_argument_passed(4) {
        match native_context.read_argument(4).resolve_reference() {
            PhpValue::Null => None,
            other_value => Some(other_value),
        }
    } else {
        None
    };
    let statement_target = read_statement_target(native_context)?;
    check_not_in_param_event(&statement_target)?;
    let (param_name, param_number) = match param_id {
        PhpValue::String(param_name) => {
            if param_name.is_empty() {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "param",
                    "must not be empty",
                ));
            }
            (Some(param_name), -1)
        }
        PhpValue::Int(param_index) if param_index > 0 => (None, param_index - 1),
        _ => {
            let parameter_name = if is_param { "param" } else { "column" };
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                parameter_name,
                "must be greater than or equal to 1",
            ));
        }
    };
    let bound_param = BoundParam {
        param_key: ParamKey::Position(param_number),
        param_value,
        driver_option,
        param_number,
        param_name,
        max_value_length,
        param_type,
        is_param,
        driver_data: None,
    };
    Ok(PhpValue::Bool(register_bound_param(
        native_context,
        &statement_target,
        bound_param,
        is_param,
    )?))
}

pub fn run_bind_value(native_context: &mut dyn NativeContext) -> NativeResult {
    bind_value_common(native_context, true, false)
}

pub fn run_bind_param(native_context: &mut dyn NativeContext) -> NativeResult {
    bind_value_common(native_context, true, true)
}

pub fn run_bind_column(native_context: &mut dyn NativeContext) -> NativeResult {
    bind_value_common(native_context, false, true)
}

/// `PDOStatement::rowCount()`.
pub fn run_row_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    Ok(PhpValue::Int(
        statement_target.borrow_state()?.statement_core.row_count,
    ))
}

/// `PDOStatement::columnCount()`.
pub fn run_column_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    Ok(PhpValue::Int(
        statement_target.borrow_state()?.statement_core.column_count,
    ))
}

/// `PDOStatement::errorCode()`.
pub fn run_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    let error_code = statement_target
        .borrow_state()?
        .statement_core
        .error_code
        .clone();
    if error_code.is_empty() {
        return Ok(PhpValue::Null);
    }
    Ok(PhpValue::from(error_code.as_str()))
}

/// `PDOStatement::errorInfo()`.
pub fn run_error_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    let (error_code, statement_driver) = {
        let statement_state = statement_target.borrow_state()?;
        (
            statement_state.statement_core.error_code.clone(),
            statement_state.statement_driver.clone(),
        )
    };
    let mut error_info = PhpArray::create_empty();
    let _ = error_info.push_value(PhpValue::from(error_code.as_str()));
    if error_code != ERR_NONE {
        let connection = pdo_handle::read_connection(&statement_target.shared_handle);
        for error_item in connection.collect_error_items(statement_driver.as_deref()) {
            let _ = error_info.push_value(error_item);
        }
    }
    while error_info.get_length() < 3 {
        let _ = error_info.push_value(PhpValue::Null);
    }
    Ok(PhpValue::Array(error_info))
}

/// `PDOStatement::setAttribute()`.
pub fn run_set_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_id = native_context.read_int_argument(0);
    let attribute_value = native_context.read_argument(1).resolve_reference();
    let statement_target = read_statement_target(native_context)?;
    let statement_driver = statement_target.read_driver()?;
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    let set_result = {
        let mut statement_state = statement_target.borrow_state()?;
        statement_driver.set_attribute(
            native_context,
            &mut statement_state.statement_core,
            attribute_id,
            &attribute_value,
        )
    };
    match set_result {
        None => {
            raise_statement_impl_error(
                native_context,
                &statement_target,
                "IM001",
                Some("This driver doesn't support setting attributes"),
            )?;
            Ok(PhpValue::Bool(false))
        }
        Some(Ok(true)) => Ok(PhpValue::Bool(true)),
        Some(Ok(false)) => {
            report_target_error(native_context, &statement_target)?;
            Ok(PhpValue::Bool(false))
        }
        Some(Err(pdo_failure)) => {
            report_statement_failure(native_context, &statement_target, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDOStatement::getAttribute()`.
pub fn run_get_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_id = native_context.read_int_argument(0);
    let statement_target = read_statement_target(native_context)?;
    let statement_driver = statement_target.read_driver()?;
    let read_generic = |attribute_id: i64| {
        if attribute_id == crate::pdo_driver::ATTR_EMULATE_PREPARES {
            Some(PhpValue::Bool(
                statement_driver.get_placeholder_support() == PLACEHOLDER_NONE,
            ))
        } else {
            None
        }
    };
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    let get_result = {
        let mut statement_state = statement_target.borrow_state()?;
        statement_driver.get_attribute(
            native_context,
            &mut statement_state.statement_core,
            attribute_id,
        )
    };
    match get_result {
        None => match read_generic(attribute_id) {
            Some(generic_value) => Ok(generic_value),
            None => {
                raise_statement_impl_error(
                    native_context,
                    &statement_target,
                    "IM001",
                    Some("This driver doesn't support getting attributes"),
                )?;
                Ok(PhpValue::Bool(false))
            }
        },
        Some(Ok(Some(attribute_value))) => Ok(attribute_value),
        Some(Ok(None)) => match read_generic(attribute_id) {
            Some(generic_value) => Ok(generic_value),
            None => {
                raise_statement_impl_error(
                    native_context,
                    &statement_target,
                    "IM001",
                    Some("driver doesn't support getting that attribute"),
                )?;
                Ok(PhpValue::Bool(false))
            }
        },
        Some(Err(pdo_failure)) => {
            report_statement_failure(native_context, &statement_target, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDOStatement::getColumnMeta()`.
pub fn run_get_column_meta(native_context: &mut dyn NativeContext) -> NativeResult {
    let column_number = native_context.read_int_argument(0);
    let statement_target = read_statement_target(native_context)?;
    if column_number < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "column",
            "must be greater than or equal to 0",
        ));
    }
    let statement_driver = statement_target.read_driver()?;
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    let meta_result = {
        let mut statement_state = statement_target.borrow_state()?;
        statement_driver.read_column_meta(
            native_context,
            &mut statement_state.statement_core,
            column_number,
        )
    };
    let mut column_meta = match meta_result {
        None => {
            raise_statement_impl_error(
                native_context,
                &statement_target,
                "IM001",
                Some("driver doesn't support meta data"),
            )?;
            return Ok(PhpValue::Bool(false));
        }
        Some(Ok(column_meta)) => column_meta,
        Some(Err(pdo_failure)) => {
            report_statement_failure(native_context, &statement_target, pdo_failure)?;
            return Ok(PhpValue::Bool(false));
        }
    };
    let column_info = {
        let statement_state = statement_target.borrow_state()?;
        if !statement_state.statement_core.has_columns
            || column_number >= statement_state.statement_core.column_count
        {
            None
        } else {
            statement_state
                .column_items
                .get(column_number as usize)
                .cloned()
        }
    };
    let Some(column_info) = column_info else {
        raise_statement_impl_error(
            native_context,
            &statement_target,
            "07009",
            Some("invalid column index"),
        )?;
        return Ok(PhpValue::Bool(false));
    };
    column_meta.set_value(
        ArrayKey::String(PhpString::from("name")),
        PhpValue::String(column_info.column_name),
    );
    column_meta.set_value(
        ArrayKey::String(PhpString::from("len")),
        PhpValue::Int(
            column_info
                .max_length
                .map_or(-1, |max_length| max_length as i64),
        ),
    );
    column_meta.set_value(
        ArrayKey::String(PhpString::from("precision")),
        PhpValue::Int(column_info.precision_value),
    );
    Ok(PhpValue::Array(column_meta))
}

/// php-src's `pdo_stmt_setup_fetch_mode()`: false never happens (errors
/// throw); kept as a bool for `PDO::query()`.
pub fn setup_fetch_mode(
    native_context: &mut dyn NativeContext,
    statement_object: &ObjectHandle,
    fetch_mode: i64,
    mode_argument_number: usize,
    argument_items: &[PhpValue],
) -> Result<bool, NativeError> {
    let statement_target = read_statement_target_of(statement_object, "")?;
    let handle_default = statement_target.shared_handle.borrow().default_fetch_type;
    verify_fetch_mode(
        native_context,
        handle_default,
        fetch_mode,
        mode_argument_number,
        false,
    )?;
    let fetch_type = fetch_mode & !FETCH_FLAG_MASK;
    let fetch_flags = fetch_mode & FETCH_FLAG_MASK;
    let first_argument_number = mode_argument_number + 1;
    let ctor_argument_number = mode_argument_number + 2;
    let variadic_count = argument_items.len();
    let total_count = mode_argument_number + variadic_count;
    let function_name = native_context.get_function_name();
    let create_count_error = |expected_text: &str, expected_count: usize| {
        NativeError::create_throw(
            "ArgumentCountError",
            format!(
                "{function_name}() expects {expected_text} {expected_count} arguments for the fetch mode provided, {total_count} given"
            ),
        )
    };
    let mut fetch_column = 0;
    let mut fetch_class: Option<String> = None;
    let mut fetch_ctor_args: Option<PhpArray> = None;
    let mut fetch_into: Option<ObjectHandle> = None;
    match fetch_type {
        FETCH_USE_DEFAULT | FETCH_LAZY | FETCH_ASSOC | FETCH_NUM | FETCH_BOTH | FETCH_OBJ
        | FETCH_BOUND | FETCH_NAMED | FETCH_KEY_PAIR => {
            if variadic_count != 0 {
                return Err(create_count_error("exactly", mode_argument_number));
            }
        }
        FETCH_COLUMN => {
            if variadic_count != 1 {
                return Err(create_count_error("exactly", first_argument_number));
            }
            let PhpValue::Int(column_number) = argument_items[0].resolve_reference() else {
                return Err(create_variadic_error(
                    native_context,
                    "TypeError",
                    first_argument_number,
                    &format!(
                        "must be of type int, {} given",
                        describe_value_name(&argument_items[0])
                    ),
                ));
            };
            if column_number < 0 {
                return Err(create_variadic_error(
                    native_context,
                    "ValueError",
                    first_argument_number,
                    "must be greater than or equal to 0",
                ));
            }
            fetch_column = column_number;
        }
        FETCH_CLASS => {
            if fetch_flags & FETCH_CLASSTYPE == FETCH_CLASSTYPE {
                if variadic_count != 0 {
                    return Err(create_count_error("exactly", mode_argument_number));
                }
            } else {
                if variadic_count == 0 {
                    return Err(create_count_error("at least", first_argument_number));
                }
                if variadic_count > 2 {
                    return Err(create_count_error("at most", ctor_argument_number));
                }
                let PhpValue::String(class_text) = argument_items[0].resolve_reference() else {
                    return Err(create_variadic_error(
                        native_context,
                        "TypeError",
                        first_argument_number,
                        &format!(
                            "must be of type string, {} given",
                            describe_value_name(&argument_items[0])
                        ),
                    ));
                };
                let Some(found_name) =
                    native_context.find_class_name(&class_text.convert_to_lossy_text(), true)
                else {
                    return Err(create_variadic_error(
                        native_context,
                        "TypeError",
                        first_argument_number,
                        "must be a valid class",
                    ));
                };
                let found_name = found_name.convert_to_lossy_text();
                if variadic_count == 2 {
                    match argument_items[1].resolve_reference() {
                        PhpValue::Null => {}
                        PhpValue::Array(ctor_array) => {
                            if !ctor_array.is_empty() {
                                if crate::find_constructor_access(native_context, &found_name)
                                    .is_none()
                                {
                                    return Err(create_variadic_error(
                                        native_context,
                                        "ValueError",
                                        ctor_argument_number,
                                        &format!(
                                            "must be empty when class provided in argument #{first_argument_number} ($class) does not have a constructor"
                                        ),
                                    ));
                                }
                                fetch_ctor_args = Some(ctor_array);
                            }
                        }
                        other_value => {
                            return Err(create_variadic_error(
                                native_context,
                                "TypeError",
                                ctor_argument_number,
                                &format!(
                                    "must be of type ?array, {} given",
                                    describe_value_name(&other_value)
                                ),
                            ));
                        }
                    }
                }
                fetch_class = Some(found_name);
            }
        }
        FETCH_INTO => {
            if total_count != first_argument_number {
                return Err(create_count_error("exactly", first_argument_number));
            }
            let PhpValue::Object(into_object) = argument_items[0].resolve_reference() else {
                return Err(create_variadic_error(
                    native_context,
                    "TypeError",
                    first_argument_number,
                    &format!(
                        "must be of type object, {} given",
                        describe_value_name(&argument_items[0])
                    ),
                ));
            };
            fetch_into = Some(into_object);
        }
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                mode_argument_number,
                "mode",
                "must be one of the PDO::FETCH_* constants",
            ));
        }
    }
    let mut statement_state = statement_target.borrow_state()?;
    statement_state.fetch_column = fetch_column;
    statement_state.fetch_class_name = fetch_class;
    statement_state.fetch_ctor_args = fetch_ctor_args;
    statement_state.fetch_callable = None;
    statement_state.fetch_into_object = fetch_into;
    statement_state.default_fetch_type = if fetch_type == FETCH_USE_DEFAULT {
        handle_default
    } else {
        fetch_mode
    };
    Ok(true)
}

/// `PDOStatement::setFetchMode()`.
pub fn run_set_fetch_mode(native_context: &mut dyn NativeContext) -> NativeResult {
    let fetch_mode = native_context.read_int_argument(0);
    let argument_items = crate::read_variadic_items(native_context, 1);
    let statement_target = read_statement_target(native_context)?;
    if statement_target.borrow_state()?.is_in_fetch {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot change default fetch mode while fetching",
        ));
    }
    setup_fetch_mode(
        native_context,
        &statement_target.statement_object,
        fetch_mode,
        1,
        &argument_items,
    )?;
    Ok(PhpValue::Bool(true))
}

/// php-src's `pdo_stmt_do_next_rowset()`.
fn move_next_rowset(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    statement_driver: &Rc<dyn PdoStatementDriver>,
) -> Result<bool, NativeError> {
    let mut statement_state = statement_target.borrow_state()?;
    statement_state.column_items.clear();
    statement_state.statement_core.has_columns = false;
    statement_state.statement_core.column_count = 0;
    match statement_driver.move_next_rowset(native_context, &mut statement_state.statement_core) {
        Some(Ok(true)) => {
            let _ = describe_columns(
                &mut statement_state,
                statement_driver,
                &statement_target.shared_handle,
            );
            Ok(true)
        }
        Some(Ok(false)) | None => {
            statement_state.statement_core.is_executed = false;
            Ok(false)
        }
        Some(Err(pdo_failure)) => {
            statement_state.statement_core.is_executed = false;
            if let Some(raised_error) = store_failure(&mut statement_state, pdo_failure) {
                return Err(raised_error);
            }
            Ok(false)
        }
    }
}

/// `PDOStatement::nextRowset()`.
pub fn run_next_rowset(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    let statement_driver = statement_target.read_driver()?;
    if !driver_has_rowsets(&statement_driver) {
        raise_statement_impl_error(
            native_context,
            &statement_target,
            "IM001",
            Some("driver does not support multiple rowsets"),
        )?;
        return Ok(PhpValue::Bool(false));
    }
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    if !move_next_rowset(native_context, &statement_target, &statement_driver)? {
        report_target_error(native_context, &statement_target)?;
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// Whether the driver has `next_rowset`.
fn driver_has_rowsets(statement_driver: &Rc<dyn PdoStatementDriver>) -> bool {
    statement_driver.has_rowsets()
}

/// `PDOStatement::closeCursor()`.
pub fn run_close_cursor(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    check_not_in_param_event(&statement_target)?;
    let statement_driver = statement_target.read_driver()?;
    statement_target.borrow_state()?.statement_core.error_code = ERR_NONE.to_string();
    let close_result = {
        let mut statement_state = statement_target.borrow_state()?;
        statement_driver.close_cursor(native_context, &mut statement_state.statement_core)
    };
    match close_result {
        None => {
            loop {
                loop {
                    let mut statement_state = statement_target.borrow_state()?;
                    match statement_driver.fetch_row(
                        native_context,
                        &mut statement_state.statement_core,
                        FETCH_ORI_NEXT,
                        0,
                    ) {
                        Ok(true) => continue,
                        _ => break,
                    }
                }
                if !driver_has_rowsets(&statement_driver)
                    || !move_next_rowset(native_context, &statement_target, &statement_driver)?
                {
                    break;
                }
            }
            statement_target.borrow_state()?.statement_core.is_executed = false;
            Ok(PhpValue::Bool(true))
        }
        Some(Ok(())) => {
            statement_target.borrow_state()?.statement_core.is_executed = false;
            Ok(PhpValue::Bool(true))
        }
        Some(Err(pdo_failure)) => {
            report_statement_failure(native_context, &statement_target, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDOStatement::debugDumpParams()`.
pub fn run_debug_dump_params(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    let mut dump_bytes: Vec<u8> = Vec::new();
    {
        let statement_state = statement_target.borrow_state()?;
        let query_bytes = statement_state.query_string.get_byte_slice();
        dump_bytes.extend_from_slice(format!("SQL: [{}] ", query_bytes.len()).as_bytes());
        dump_bytes.extend_from_slice(query_bytes);
        dump_bytes.push(b'\n');
        if let Some(active_query) = &statement_state.active_query_string
            && active_query != &statement_state.query_string
        {
            dump_bytes.extend_from_slice(
                format!("Sent SQL: [{}] ", active_query.get_length()).as_bytes(),
            );
            dump_bytes.extend_from_slice(active_query.get_byte_slice());
            dump_bytes.push(b'\n');
        }
        let param_items = &statement_state.statement_core.bound_param_items;
        dump_bytes.extend_from_slice(format!("Params:  {}\n", param_items.len()).as_bytes());
        for bound_param in param_items {
            match &bound_param.param_key {
                ParamKey::Name(key_name) => {
                    dump_bytes.extend_from_slice(
                        format!("Key: Name: [{}] ", key_name.get_length()).as_bytes(),
                    );
                    dump_bytes.extend_from_slice(key_name.get_byte_slice());
                    dump_bytes.push(b'\n');
                }
                ParamKey::Position(key_position) => {
                    dump_bytes
                        .extend_from_slice(format!("Key: Position #{key_position}:\n").as_bytes());
                }
            }
            let name_bytes = bound_param
                .param_name
                .as_ref()
                .map(|param_name| param_name.get_byte_slice().to_vec())
                .unwrap_or_default();
            dump_bytes
                .extend_from_slice(format!("paramno={}\n", bound_param.param_number).as_bytes());
            dump_bytes.extend_from_slice(format!("name=[{}] \"", name_bytes.len()).as_bytes());
            dump_bytes.extend_from_slice(&name_bytes);
            dump_bytes.extend_from_slice(
                format!(
                    "\"\nis_param={}\nparam_type={}\n",
                    i32::from(bound_param.is_param),
                    bound_param.param_type as i32
                )
                .as_bytes(),
            );
        }
    }
    native_context.write_output(&dump_bytes);
    Ok(PhpValue::Null)
}

/// `PDOStatement::getIterator()`.
pub fn run_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let statement_target = read_statement_target(native_context)?;
    let iterator_object = nphp_ext_api::create_internal_iterator(
        native_context,
        Box::new(StatementCursor {
            statement_object: statement_target.statement_object.clone(),
            fetch_ahead: None,
            cursor_key: -1,
            is_started: false,
        }),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

/// php-src's `php_pdo_iterator`: the next row is fetched ahead.
struct StatementCursor {
    statement_object: ObjectHandle,
    fetch_ahead: Option<PhpValue>,
    cursor_key: i64,
    is_started: bool,
}

impl StatementCursor {
    fn fetch_next(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        let statement_target = read_statement_target_of(&self.statement_object, "")?;
        self.fetch_ahead = None;
        match fetch_row_value(native_context, &statement_target, FETCH_USE_DEFAULT, None)? {
            Some(row_value) => {
                self.fetch_ahead = Some(row_value);
                self.cursor_key += 1;
            }
            None => {
                self.cursor_key = -1;
                report_target_error(native_context, &statement_target)?;
            }
        }
        Ok(())
    }
}

impl IterationCursor for StatementCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        if !self.is_started {
            self.is_started = true;
            self.fetch_next(native_context)?;
        }
        Ok(())
    }

    fn is_cursor_valid(&mut self, _: &mut dyn NativeContext) -> Result<bool, NativeError> {
        Ok(self.fetch_ahead.is_some())
    }

    fn read_cursor_value(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        Ok(self.fetch_ahead.clone().unwrap_or_default())
    }

    fn read_cursor_key(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        if self.cursor_key < 0 {
            return Ok(PhpValue::Null);
        }
        Ok(PhpValue::Int(self.cursor_key))
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        self.fetch_next(native_context)
    }
}

/// The Rust data of a `PDORow` (php-src's `pdo_row_t`): its statement.
pub struct PdoRowPayload {
    statement_object: RefCell<Option<ObjectHandle>>,
}

impl ObjectPayload for PdoRowPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        self.statement_object
            .borrow_mut()
            .take()
            .map(PhpValue::Object)
            .into_iter()
            .collect()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("You may not create a PDORow manually".to_string())
    }

    fn get_construct_error_class(&self) -> &'static str {
        "PDOException"
    }

    fn get_property_handler(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        Some(&ROW_PROPERTY_HANDLER)
    }
}

pub fn create_row_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(PdoRowPayload {
        statement_object: RefCell::new(None),
    })
}

/// php-src's `pdo_get_lazy_object()`: the statement's one `PDORow`.
fn create_lazy_row(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
) -> Result<ObjectHandle, NativeError> {
    if let Some(lazy_row) = statement_target
        .borrow_state()?
        .lazy_row
        .as_ref()
        .and_then(|weak_row| weak_row.upgrade_handle())
    {
        return Ok(lazy_row);
    }
    let row_object = native_context.create_bare_object("PDORow")?;
    if let Some(object_payload) = row_object.get_native_payload()
        && let Some(row_payload) = object_payload.as_any().downcast_ref::<PdoRowPayload>()
    {
        *row_payload.statement_object.borrow_mut() =
            Some(statement_target.statement_object.clone());
    }
    statement_target.borrow_state()?.lazy_row = Some(row_object.downgrade_handle());
    Ok(row_object)
}

static ROW_PROPERTY_HANDLER: NativePropertyHandler = NativePropertyHandler {
    read_property: read_row_property,
    write_property: write_row_property,
    has_property: check_row_property,
    unset_property: remove_row_property,
    collect_debug_items: collect_row_debug_items,
    read_dimension: Some(read_row_dimension),
    replaces_shown_properties: false,
    ..NativePropertyHandler::EMPTY_HANDLER
};

fn read_row_statement(row_object: &ObjectHandle) -> Option<StatementTarget> {
    let object_payload = row_object.get_native_payload()?;
    let row_payload = object_payload.as_any().downcast_ref::<PdoRowPayload>()?;
    let statement_object = row_payload.statement_object.borrow().clone()?;
    read_statement_target_of(&statement_object, "").ok()
}

/// The value of the column named `column_name` (or numbered, for a
/// numeric name) of the row; `None` when there is no such column.
fn read_row_column(
    native_context: &mut dyn NativeContext,
    statement_target: &StatementTarget,
    column_name: &PhpString,
) -> Result<Option<PhpValue>, NativeError> {
    use nphp_ext_api::nphp_runtime::numeric_string::{NumericValue, parse_numeric_string};
    let column_number = match parse_numeric_string(column_name.get_byte_slice(), false) {
        Some(numeric_parse) => match numeric_parse.numeric_value {
            NumericValue::Int(column_number) => Some(column_number),
            NumericValue::Float(_) => None,
        },
        None => None,
    };
    let column_count = statement_target.borrow_state()?.statement_core.column_count;
    let column_number = match column_number {
        Some(column_number) => {
            if column_number < 0 || column_number >= column_count {
                return Ok(None);
            }
            column_number
        }
        None => {
            let found_number = statement_target
                .borrow_state()?
                .column_items
                .iter()
                .position(|column_info| column_info.column_name == *column_name);
            match found_number {
                Some(found_number) => found_number as i64,
                None => return Ok(None),
            }
        }
    };
    Ok(Some(fetch_single_value(
        native_context,
        statement_target,
        column_number,
    )?))
}

fn read_row_property(
    native_context: &mut dyn NativeContext,
    row_object: &ObjectHandle,
    property_name: &PhpString,
) -> Option<NativeResult> {
    let statement_target = read_row_statement(row_object)?;
    if property_name.get_byte_slice() == b"queryString" {
        let query_string = statement_target
            .borrow_state()
            .map(|statement_state| statement_state.query_string.clone())
            .unwrap_or_else(|_| PhpString::from(""));
        return Some(Ok(PhpValue::String(query_string)));
    }
    Some(
        read_row_column(native_context, &statement_target, property_name)
            .map(|column_value| column_value.unwrap_or_default()),
    )
}

fn write_row_property(
    _: &mut dyn NativeContext,
    _: &ObjectHandle,
    _: &PhpString,
    _: PhpValue,
) -> Option<Result<(), NativeError>> {
    Some(Err(NativeError::create_throw(
        "Error",
        "Cannot write to PDORow property",
    )))
}

fn check_row_property(
    native_context: &mut dyn NativeContext,
    row_object: &ObjectHandle,
    property_name: &PhpString,
    check_kind: PropertyCheckKind,
) -> Option<Result<bool, NativeError>> {
    let statement_target = read_row_statement(row_object)?;
    Some(
        read_row_column(native_context, &statement_target, property_name).map(|column_value| {
            match column_value {
                None => false,
                Some(column_value) => match check_kind {
                    PropertyCheckKind::IsSet => !matches!(column_value, PhpValue::Null),
                    PropertyCheckKind::NotEmpty => native_context.convert_to_bool(&column_value),
                },
            }
        }),
    )
}

fn remove_row_property(
    _: &mut dyn NativeContext,
    _: &ObjectHandle,
    _: &PhpString,
) -> Option<Result<(), NativeError>> {
    Some(Err(NativeError::create_throw(
        "Error",
        "Cannot unset PDORow property",
    )))
}

fn collect_row_debug_items(
    native_context: &mut dyn NativeContext,
    row_object: &ObjectHandle,
) -> Option<Vec<(ArrayKey, PhpValue)>> {
    let statement_target = read_row_statement(row_object)?;
    let query_string = statement_target.borrow_state().ok()?.query_string.clone();
    let mut debug_items = vec![(
        ArrayKey::String(PhpString::from("queryString")),
        PhpValue::String(query_string),
    )];
    let value_items = collect_row_values(native_context, &statement_target, 0).ok()?;
    for (column_name, column_value) in value_items {
        if column_name.get_byte_slice() == b"queryString" {
            continue;
        }
        let column_key = ArrayKey::String(column_name);
        match debug_items
            .iter_mut()
            .find(|(existing_key, _)| *existing_key == column_key)
        {
            Some(existing_item) => existing_item.1 = column_value,
            None => debug_items.push((column_key, column_value)),
        }
    }
    Some(debug_items)
}

fn read_row_dimension(
    native_context: &mut dyn NativeContext,
    row_object: &ObjectHandle,
    offset_value: &PhpValue,
) -> Option<NativeResult> {
    let statement_target = read_row_statement(row_object)?;
    match offset_value.resolve_reference() {
        PhpValue::Int(column_number) => {
            let column_count = statement_target
                .borrow_state()
                .map(|statement_state| statement_state.statement_core.column_count)
                .unwrap_or(0);
            if column_number >= 0 && column_number < column_count {
                return Some(fetch_single_value(
                    native_context,
                    &statement_target,
                    column_number,
                ));
            }
            Some(Ok(PhpValue::Null))
        }
        other_value => {
            let column_name = match native_context.convert_to_string(&other_value) {
                Ok(column_name) => column_name,
                Err(native_error) => return Some(Err(native_error)),
            };
            read_row_property(native_context, row_object, &column_name)
        }
    }
}

/// An error about an argument of a variadic parameter, which php-src
/// names by number only ("Argument #2 must be a valid class").
fn create_variadic_error(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    argument_number: usize,
    error_text: &str,
) -> NativeError {
    NativeError::create_throw(
        class_name,
        format!(
            "{}(): Argument #{argument_number} {error_text}",
            native_context.get_function_name()
        ),
    )
}
