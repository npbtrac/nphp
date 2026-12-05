//! The `PDO` class, ported from php-src's `pdo_dbh.c`: connecting,
//! transactions, attributes, `exec()`, `query()`, `prepare()`, quoting
//! and PDO's error handling (`pdo_raise_impl_error()`,
//! `pdo_handle_error()`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue,
};

use crate::pdo_driver::{
    ATTR_AUTOCOMMIT, ATTR_CASE, ATTR_DEFAULT_FETCH_MODE, ATTR_DRIVER_NAME, ATTR_ERRMODE,
    ATTR_ORACLE_NULLS, ATTR_PERSISTENT, ATTR_STATEMENT_CLASS, ATTR_STRINGIFY_FETCHES, CASE_LOWER,
    CASE_NATURAL, CASE_UPPER, ConnectRequest, ConnectionSetting, ERRMODE_EXCEPTION, ERRMODE_SILENT,
    ERRMODE_WARNING, HandleView, PARAM_STR, PdoConnection, PdoDriverEntry, PdoFailure,
    PdoStatementDriver, describe_value_name, read_bool_param, read_long_param, read_option_int,
};
use crate::pdo_statement;
use crate::sqlstate_text::find_sqlstate_description;

/// `PDO::NULL_*`.
pub const NULL_NATURAL: i64 = 0;
pub const NULL_EMPTY_STRING: i64 = 1;
pub const NULL_TO_STRING: i64 = 2;
/// `PDO::FETCH_BOTH`, a new connection's default fetch mode.
pub const FETCH_BOTH: i64 = 4;
/// `PDO::FETCH_INTO` and `PDO::FETCH_CLASS`.
const FETCH_CLASS: i64 = 8;
const FETCH_INTO: i64 = 9;
/// php-src's `PDO_ERR_NONE`.
pub const ERR_NONE: &str = "00000";

/// php-src's `pdo_dbh_t`: a connection as PDO sees it. Persistent
/// connections are shared by every `PDO` object that opened them.
pub struct PdoHandleState {
    /// The driver; `None` until the constructor ran (php-src's
    /// `PDO_CONSTRUCT_CHECK`).
    pub driver_entry: Option<&'static PdoDriverEntry>,
    pub connection: Option<Rc<dyn PdoConnection>>,
    pub connection_setting: ConnectionSetting,
    pub error_mode: i64,
    pub is_auto_commit: bool,
    pub in_transaction: bool,
    pub is_stringify: bool,
    pub oracle_nulls: i64,
    pub desired_case: i64,
    pub default_fetch_type: i64,
    pub is_persistent: bool,
    /// The SQLSTATE of the last operation; empty when none ran yet.
    pub error_code: String,
    /// `PDO::ATTR_STATEMENT_CLASS`: the class and its constructor's
    /// arguments.
    pub statement_class_name: String,
    pub statement_ctor_args: Option<PhpValue>,
    /// The statement whose error `PDO::query()` keeps (php-src's
    /// `query_stmt`).
    pub query_statement: Option<ObjectHandle>,
}

impl PdoHandleState {
    pub fn get_handle_view(&self) -> HandleView {
        HandleView {
            error_mode: self.error_mode,
            is_auto_commit: self.is_auto_commit,
            is_stringify: self.is_stringify,
            is_persistent: self.is_persistent,
        }
    }

    /// php-src's `PDO_DBH_CLEAR_ERR()`.
    pub fn clear_error(&mut self) {
        self.error_code = ERR_NONE.to_string();
        self.query_statement = None;
    }

    fn create_empty() -> Self {
        Self {
            driver_entry: None,
            connection: None,
            connection_setting: ConnectionSetting::default(),
            error_mode: ERRMODE_EXCEPTION,
            is_auto_commit: true,
            in_transaction: false,
            is_stringify: false,
            oracle_nulls: NULL_NATURAL,
            desired_case: CASE_NATURAL,
            default_fetch_type: FETCH_BOTH,
            is_persistent: false,
            error_code: String::new(),
            statement_class_name: "PDOStatement".to_string(),
            statement_ctor_args: None,
            query_statement: None,
        }
    }
}

/// A shared [`PdoHandleState`].
pub type SharedHandle = Rc<RefCell<PdoHandleState>>;

/// The Rust data of a `PDO` object (php-src's `pdo_dbh_object_t`).
pub struct PdoHandlePayload {
    pub handle_cell: RefCell<SharedHandle>,
}

impl ObjectPayload for PdoHandlePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let Ok(shared_handle) = self.handle_cell.try_borrow() else {
            return Vec::new();
        };
        let Ok(mut handle_state) = shared_handle.try_borrow_mut() else {
            return Vec::new();
        };
        let mut owned_value_items = Vec::new();
        if let Some(ctor_args) = handle_state.statement_ctor_args.take() {
            owned_value_items.push(ctor_args);
        }
        if let Some(query_statement) = handle_state.query_statement.take() {
            owned_value_items.push(PhpValue::Object(query_statement));
        }
        if !handle_state.is_persistent
            && let Some(connection) = &handle_state.connection
        {
            owned_value_items.extend(connection.take_owned_values());
        }
        owned_value_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn get_driver_method_module(&self) -> Option<&'static (dyn std::any::Any + Send + Sync)> {
        let shared_handle = self.handle_cell.try_borrow().ok()?;
        let handle_state = shared_handle.try_borrow().ok()?;
        let legacy_module = handle_state.driver_entry?.legacy_method_module?;
        Some(legacy_module)
    }
}

pub fn create_handle_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(PdoHandlePayload {
        handle_cell: RefCell::new(Rc::new(RefCell::new(PdoHandleState::create_empty()))),
    })
}

thread_local! {
    /// php-src's persistent list entries of PDO: connections kept across
    /// `PDO` objects by their key.
    static PERSISTENT_HANDLE_MAP: RefCell<HashMap<Vec<u8>, SharedHandle>> =
        RefCell::new(HashMap::new());
}

/// The handle of a `PDO` object.
pub fn read_object_handle(object_handle: &ObjectHandle) -> Option<SharedHandle> {
    let object_payload = object_handle.get_native_payload()?;
    let handle_payload = object_payload.as_any().downcast_ref::<PdoHandlePayload>()?;
    Some(handle_payload.handle_cell.borrow().clone())
}

/// The handle of `$this`, checked with php-src's `PDO_CONSTRUCT_CHECK`.
pub fn read_this_handle(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, SharedHandle), NativeError> {
    let this_object = native_context
        .get_this_object()
        .ok_or_else(|| NativeError::create_throw("Error", "PDO object is uninitialized"))?;
    let shared_handle = read_object_handle(&this_object).ok_or_else(|| {
        NativeError::create_throw(
            "Error",
            format!(
                "{} object is uninitialized",
                this_object.get_display_class_name()
            ),
        )
    })?;
    if shared_handle.borrow().driver_entry.is_none() {
        return Err(NativeError::create_throw(
            "Error",
            format!(
                "{} object is uninitialized",
                this_object.get_display_class_name()
            ),
        ));
    }
    Ok((this_object, shared_handle))
}

/// The connection of a constructed handle.
pub fn read_connection(shared_handle: &SharedHandle) -> Rc<dyn PdoConnection> {
    shared_handle
        .borrow()
        .connection
        .clone()
        .expect("a constructed PDO handle has its connection")
}

/// A `PDOException` with these message, code (a string SQLSTATE or the
/// driver's int) and `errorInfo`, made as php-src's `object_init_ex()`
/// and property updates make it.
pub fn create_pdo_exception(
    native_context: &mut dyn NativeContext,
    error_message: &str,
    error_code: PhpValue,
    error_info: Option<PhpArray>,
) -> NativeError {
    let exception_object =
        match native_context.create_object("PDOException", vec![PhpValue::from(error_message)]) {
            Ok(exception_object) => exception_object,
            Err(native_error) => return native_error,
        };
    let engine_inspector = native_context.get_engine_inspector();
    if !matches!(error_code, PhpValue::Int(0)) {
        let _ = engine_inspector.write_scoped_property(
            &exception_object,
            b"Exception",
            b"code",
            error_code,
            true,
        );
    }
    if let Some(error_info) = error_info {
        let _ = engine_inspector.write_scoped_property(
            &exception_object,
            b"PDOException",
            b"errorInfo",
            PhpValue::Array(error_info),
            true,
        );
    }
    NativeError::ThrowObject(exception_object)
}

/// A plain `PDOException` with a message (php-src's
/// `zend_throw_exception_ex(php_pdo_get_exception(), 0, ...)`).
pub fn create_simple_exception(
    native_context: &mut dyn NativeContext,
    error_message: &str,
) -> NativeError {
    create_pdo_exception(native_context, error_message, PhpValue::Int(0), None)
}

/// php-src's `pdo_throw_exception()`: a connection failure, "SQLSTATE[%s]
/// [%d] %s".
pub fn create_connect_exception(
    native_context: &mut dyn NativeContext,
    driver_code: i64,
    driver_message: &str,
    sqlstate_code: &str,
) -> NativeError {
    let mut error_info = PhpArray::create_empty();
    let _ = error_info.push_value(PhpValue::from(sqlstate_code));
    let _ = error_info.push_value(PhpValue::Int(driver_code));
    let _ = error_info.push_value(PhpValue::from(driver_message));
    create_pdo_exception(
        native_context,
        &format!("SQLSTATE[{sqlstate_code}] [{driver_code}] {driver_message}"),
        PhpValue::Int(driver_code),
        Some(error_info),
    )
}

/// php-src's `pdo_raise_impl_error()`: sets the SQLSTATE on the handle
/// (or on the statement's `statement_error_code`) and warns or throws.
pub fn raise_impl_error(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    statement_error_code: Option<&mut String>,
    sqlstate_code: &str,
    supplement_text: Option<&str>,
) -> Result<(), NativeError> {
    let error_mode = {
        let mut handle_state = shared_handle.borrow_mut();
        if statement_error_code.is_none() {
            handle_state.error_code = sqlstate_code.to_string();
        }
        handle_state.error_mode
    };
    if let Some(statement_error_code) = statement_error_code {
        *statement_error_code = sqlstate_code.to_string();
    }
    let description_text = find_sqlstate_description(sqlstate_code).unwrap_or("<<Unknown error>>");
    let error_message = match supplement_text {
        Some(supplement_text) => {
            format!("SQLSTATE[{sqlstate_code}]: {description_text}: {supplement_text}")
        }
        None => format!("SQLSTATE[{sqlstate_code}]: {description_text}"),
    };
    if error_mode != ERRMODE_EXCEPTION {
        native_context.report_warning(&error_message);
        return Ok(());
    }
    let mut error_info = PhpArray::create_empty();
    let _ = error_info.push_value(PhpValue::from(sqlstate_code));
    let _ = error_info.push_value(PhpValue::Int(0));
    Err(create_pdo_exception(
        native_context,
        &error_message,
        PhpValue::from(sqlstate_code),
        Some(error_info),
    ))
}

/// php-src's `pdo_handle_error()`: reports the SQLSTATE the handle (or
/// the statement, with its driver) has, with the driver's details.
pub fn handle_error(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    statement_part: Option<(&str, Option<&dyn PdoStatementDriver>)>,
) -> Result<(), NativeError> {
    let (error_mode, handle_code, connection) = {
        let handle_state = shared_handle.borrow();
        (
            handle_state.error_mode,
            handle_state.error_code.clone(),
            handle_state.connection.clone(),
        )
    };
    if error_mode == ERRMODE_SILENT {
        return Ok(());
    }
    let (sqlstate_code, statement_driver) = match statement_part {
        Some((statement_code, statement_driver)) => (statement_code.to_string(), statement_driver),
        None => (handle_code, None),
    };
    let description_text = find_sqlstate_description(&sqlstate_code).unwrap_or("<<Unknown error>>");
    let mut error_info = PhpArray::create_empty();
    let _ = error_info.push_value(PhpValue::from(sqlstate_code.as_str()));
    let mut native_code = 0;
    let mut supplement_text: Option<PhpString> = None;
    if let Some(connection) = &connection {
        for error_item in connection.collect_error_items(statement_driver) {
            let _ = error_info.push_value(error_item);
        }
        if let Some(PhpValue::Int(code_value)) = error_info.get_value(&ArrayKey::Int(1)) {
            native_code = *code_value;
        }
        if let Some(supplement_value) = error_info.get_value(&ArrayKey::Int(2)) {
            supplement_text = Some(match supplement_value {
                PhpValue::String(supplement_string) => supplement_string.clone(),
                other_value => native_context.convert_to_string(other_value)?,
            });
        }
    }
    let error_message = match (&supplement_text, native_code) {
        (Some(supplement_text), native_code) if native_code != 0 => format!(
            "SQLSTATE[{sqlstate_code}]: {description_text}: {native_code} {}",
            supplement_text.convert_to_lossy_text()
        ),
        (Some(supplement_text), _) => format!(
            "SQLSTATE[{sqlstate_code}]: {description_text}: {}",
            supplement_text.convert_to_lossy_text()
        ),
        (None, _) => format!("SQLSTATE[{sqlstate_code}]: {description_text}"),
    };
    if error_mode == ERRMODE_WARNING {
        native_context.report_warning(&error_message);
        return Ok(());
    }
    Err(create_pdo_exception(
        native_context,
        &error_message,
        PhpValue::from(sqlstate_code.as_str()),
        Some(error_info),
    ))
}

/// Reports a driver failure on the handle (php-src's
/// `PDO_HANDLE_DBH_ERR()` after the driver set the code).
pub fn report_handle_failure(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    pdo_failure: PdoFailure,
) -> Result<(), NativeError> {
    match pdo_failure {
        PdoFailure::Native(native_error) => Err(native_error),
        PdoFailure::SqlState(sqlstate_code) => {
            shared_handle.borrow_mut().error_code = sqlstate_code;
            handle_error(native_context, shared_handle, None)
        }
        PdoFailure::Quiet => {
            if shared_handle.borrow().error_code != ERR_NONE {
                return handle_error(native_context, shared_handle, None);
            }
            Ok(())
        }
    }
}

/// `new PDO(...)` and `PDO::connect()` (php-src's
/// `php_pdo_internal_construct_driver()`).
pub fn run_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_driver(native_context, false)
}

pub fn run_connect(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_driver(native_context, true)
}

fn construct_driver(native_context: &mut dyn NativeContext, is_connect: bool) -> NativeResult {
    let mut data_source = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let user_name = read_nullable_bytes(native_context, 1);
    let password_text = read_nullable_bytes(native_context, 2);
    let option_map = match native_context.read_argument(3).resolve_reference() {
        PhpValue::Array(option_map) => Some(option_map),
        _ => None,
    };
    let function_name = if is_connect { "connect" } else { "__construct" };

    let mut colon_index = data_source
        .iter()
        .position(|source_byte| *source_byte == b':');
    if colon_index.is_none() {
        // A name without a driver is looked up as `pdo.dsn.<name>` in
        // php.ini.
        let alias_name = format!("pdo.dsn.{}", String::from_utf8_lossy(&data_source));
        let configured_value = native_context
            .get_engine_inspector()
            .read_configured_value(&alias_name);
        let Some(configured_value) = configured_value else {
            return Err(create_dsn_argument_error(
                native_context,
                "must be a valid data source name",
            ));
        };
        data_source = configured_value.get_byte_slice().to_vec();
        colon_index = data_source
            .iter()
            .position(|source_byte| *source_byte == b':');
        if colon_index.is_none() {
            return Err(create_simple_exception(
                native_context,
                &format!("invalid data source name (via INI: {alias_name})"),
            ));
        }
    }
    if data_source.starts_with(b"uri:") {
        native_context.report_diagnostic(
            DiagnosticLevel::Deprecated,
            "Looking up the DSN from a URI is deprecated due to possible security concerns with DSNs coming from remote URIs".to_string(),
        );
        let uri_path = data_source[4..].to_vec();
        let Some(first_line) = read_uri_first_line(native_context, &uri_path)? else {
            return Err(create_dsn_argument_error(
                native_context,
                "must be a valid data source URI",
            ));
        };
        data_source = first_line;
        colon_index = data_source
            .iter()
            .position(|source_byte| *source_byte == b':');
        if colon_index.is_none() {
            return Err(create_dsn_argument_error(
                native_context,
                "must be a valid data source name (via URI)",
            ));
        }
    }
    let colon_index = colon_index.unwrap_or(0);
    let driver_name = &data_source[..colon_index];
    let Some(driver_entry) = crate::find_driver_entry(driver_name) else {
        return Err(create_simple_exception(
            native_context,
            "could not find driver",
        ));
    };

    // php-src's `create_driver_specific_pdo_object()`.
    let called_class = native_context
        .get_called_class_name()
        .map(|class_name| class_name.convert_to_lossy_text())
        .unwrap_or_else(|| "PDO".to_string());
    let is_plain_pdo = called_class.eq_ignore_ascii_case("PDO");
    let specific_base = crate::find_specific_base_class(native_context, &called_class);
    let created_class = if let Some(specific_base) = specific_base {
        if !specific_base.eq_ignore_ascii_case(driver_entry.specific_class_name) {
            return Err(create_simple_exception(
                native_context,
                &format!(
                    "{called_class}::{function_name}() cannot be used for connecting to the \"{}\" driver, either call {}::{function_name}() or PDO::{function_name}() instead",
                    driver_entry.driver_name, driver_entry.specific_class_name
                ),
            ));
        }
        called_class.clone()
    } else if !is_plain_pdo && !is_connect {
        called_class.clone()
    } else if !is_plain_pdo {
        return Err(create_simple_exception(
            native_context,
            &format!(
                "{called_class}::{function_name}() cannot be used for connecting to the \"{}\" driver, either call {}::{function_name}() or PDO::{function_name}() instead",
                driver_entry.driver_name, driver_entry.specific_class_name
            ),
        ));
    } else {
        driver_entry.specific_class_name.to_string()
    };
    let target_object = if is_connect {
        native_context.create_bare_object(&created_class)?
    } else {
        native_context
            .get_this_object()
            .ok_or_else(|| NativeError::create_throw("Error", "PDO object is uninitialized"))?
    };
    let Some(object_payload) = target_object.get_native_payload() else {
        return Err(NativeError::create_throw(
            "Error",
            "PDO object is uninitialized",
        ));
    };
    let Some(handle_payload) = object_payload.as_any().downcast_ref::<PdoHandlePayload>() else {
        return Err(NativeError::create_throw(
            "Error",
            "PDO object is uninitialized",
        ));
    };

    // Persistent connections.
    let mut persistent_key: Option<Vec<u8>> = None;
    if let Some(option_map) = &option_map
        && let Some(persistent_value) = option_map.get_value(&ArrayKey::Int(ATTR_PERSISTENT))
    {
        let persistent_value = persistent_value.resolve_reference();
        let mut key_bytes = b"PDO:DBH:DSN=".to_vec();
        key_bytes.extend_from_slice(&data_source);
        key_bytes.push(b':');
        key_bytes.extend_from_slice(user_name.as_deref().unwrap_or_default());
        key_bytes.push(b':');
        key_bytes.extend_from_slice(password_text.as_deref().unwrap_or_default());
        let is_persistent = match &persistent_value {
            PhpValue::String(key_text)
                if !key_text.is_empty()
                    && nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(
                        key_text.get_byte_slice(),
                        false,
                    )
                    .is_none() =>
            {
                key_bytes.push(b':');
                key_bytes.extend_from_slice(key_text.get_byte_slice());
                true
            }
            other_value => native_context.convert_to_int(other_value) != 0,
        };
        if is_persistent {
            persistent_key = Some(key_bytes);
        }
    }
    let mut is_reused = false;
    let shared_handle = match &persistent_key {
        Some(persistent_key) => {
            let cached_handle = PERSISTENT_HANDLE_MAP
                .with(|handle_map| handle_map.borrow().get(persistent_key).cloned());
            match cached_handle {
                Some(cached_handle)
                    if cached_handle
                        .borrow()
                        .connection
                        .as_ref()
                        .is_some_and(|connection| connection.check_liveness()) =>
                {
                    is_reused = true;
                    cached_handle
                }
                _ => {
                    PERSISTENT_HANDLE_MAP
                        .with(|handle_map| handle_map.borrow_mut().remove(persistent_key));
                    let mut new_state = PdoHandleState::create_empty();
                    new_state.is_persistent = true;
                    Rc::new(RefCell::new(new_state))
                }
            }
        }
        None => handle_payload.handle_cell.borrow().clone(),
    };
    *handle_payload.handle_cell.borrow_mut() = shared_handle.clone();

    {
        let mut handle_state = shared_handle.borrow_mut();
        if !is_reused {
            handle_state.default_fetch_type = FETCH_BOTH;
        }
        handle_state.is_auto_commit =
            read_option_int(native_context, option_map.as_ref(), ATTR_AUTOCOMMIT, 1) != 0;
        handle_state.error_mode = read_option_int(
            native_context,
            option_map.as_ref(),
            ATTR_ERRMODE,
            ERRMODE_EXCEPTION,
        );
    }

    let previous_handling = native_context.replace_error_handling(Some("PDOException"));
    let construct_result = (|| -> Result<(), NativeError> {
        if !is_reused {
            let (is_auto_commit, error_mode, is_persistent) = {
                let handle_state = shared_handle.borrow();
                (
                    handle_state.is_auto_commit,
                    handle_state.error_mode,
                    handle_state.is_persistent,
                )
            };
            // php-src keeps the driver's part with `pestrdup()`, so it ends
            // at the first NUL byte: `host=-\0;host=db` is `host=-`.
            let driver_source = &data_source[colon_index + 1..];
            let source_end = driver_source
                .iter()
                .position(|source_byte| *source_byte == 0)
                .unwrap_or(driver_source.len());
            let connect_request = ConnectRequest {
                data_source: driver_source[..source_end].to_vec(),
                user_name: user_name.clone(),
                password_text: password_text.clone(),
                driver_option_map: option_map.as_ref(),
                is_auto_commit,
                error_mode,
                is_persistent,
            };
            let connection = (driver_entry.open_connection)(native_context, &connect_request)?;
            let mut handle_state = shared_handle.borrow_mut();
            handle_state.connection_setting = connection.get_connection_setting();
            handle_state.connection = Some(Rc::from(connection));
            handle_state.driver_entry = Some(driver_entry);
            if let Some(persistent_key) = &persistent_key {
                PERSISTENT_HANDLE_MAP.with(|handle_map| {
                    handle_map
                        .borrow_mut()
                        .insert(persistent_key.clone(), shared_handle.clone())
                });
            }
        }
        if let Some(option_map) = &option_map {
            for (option_key, option_value) in option_map.iterate_entry_items() {
                let ArrayKey::Int(attribute_id) = option_key else {
                    continue;
                };
                set_handle_attribute(
                    native_context,
                    &shared_handle,
                    attribute_id,
                    &option_value.resolve_reference(),
                    4,
                )?;
            }
        }
        Ok(())
    })();
    native_context.replace_error_handling(previous_handling.as_deref());
    construct_result?;
    if is_connect {
        Ok(PhpValue::Object(target_object))
    } else {
        Ok(PhpValue::Null)
    }
}

fn read_nullable_bytes(
    native_context: &mut dyn NativeContext,
    argument_index: usize,
) -> Option<Vec<u8>> {
    match native_context
        .read_argument(argument_index)
        .resolve_reference()
    {
        PhpValue::String(argument_text) => Some(argument_text.get_byte_slice().to_vec()),
        _ => None,
    }
}

fn create_dsn_argument_error(
    native_context: &mut dyn NativeContext,
    error_text: &str,
) -> NativeError {
    let error_message = format!(
        "{}(): Argument #1 ($dsn) {error_text}",
        native_context.get_function_name()
    );
    create_simple_exception(native_context, &error_message)
}

/// php-src's `dsn_from_uri()`: the first line (at most 511 bytes) of the
/// resource a `uri:` data source names.
fn read_uri_first_line(
    native_context: &mut dyn NativeContext,
    uri_path: &[u8],
) -> Result<Option<Vec<u8>>, NativeError> {
    use nphp_ext_api::php_stream::{PhpStream, StreamOpenFlag, open_stream};
    let Some(stream_resource) = open_stream(
        native_context,
        uri_path,
        b"rb",
        StreamOpenFlag {
            use_include_path: false,
            report_errors: true,
            is_for_include: false,
            is_header_only: false,
        },
        None,
    )?
    else {
        return Ok(None);
    };
    let Some(uri_stream) = PhpStream::find_resource_stream(&stream_resource) else {
        return Ok(None);
    };
    let first_line = uri_stream.read_line(native_context, Some(511));
    uri_stream.close_stream(native_context);
    Ok(first_line)
}

/// `PDO::prepare()`.
pub fn run_prepare(native_context: &mut dyn NativeContext) -> NativeResult {
    let query_text = native_context.read_string_argument(0);
    let option_map = match native_context.read_argument(1).resolve_reference() {
        PhpValue::Array(option_map) => Some(option_map),
        _ => None,
    };
    let (this_object, shared_handle) = read_this_handle(native_context)?;
    if query_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "query",
            "must not be empty",
        ));
    }
    shared_handle.borrow_mut().clear_error();
    let (statement_class, statement_ctor_args) = match option_map
        .as_ref()
        .and_then(|option_map| option_map.get_value(&ArrayKey::Int(ATTR_STATEMENT_CLASS)))
    {
        Some(class_option) => {
            let PhpValue::Array(class_option) = class_option.resolve_reference() else {
                return Err(NativeError::create_type_error(format!(
                    "PDO::ATTR_STATEMENT_CLASS value must be of type array, {} given",
                    describe_value_name(class_option)
                )));
            };
            let Some(class_value) = class_option.get_value(&ArrayKey::Int(0)) else {
                return Err(NativeError::create_value_error(
                    "PDO::ATTR_STATEMENT_CLASS value must be an array with the format array(classname, constructor_args)",
                ));
            };
            let class_name = check_statement_class(native_context, class_value)
                .map_err(NativeError::create_type_error)?;
            let ctor_args = match class_option.get_value(&ArrayKey::Int(1)) {
                Some(ctor_value) => {
                    if !matches!(ctor_value.resolve_reference(), PhpValue::Array(_)) {
                        return Err(NativeError::create_type_error(format!(
                            "PDO::ATTR_STATEMENT_CLASS constructor_args must be of type ?array, {} given",
                            describe_value_name(ctor_value)
                        )));
                    }
                    Some(ctor_value.resolve_reference())
                }
                None => None,
            };
            (class_name, ctor_args)
        }
        None => {
            let handle_state = shared_handle.borrow();
            (
                handle_state.statement_class_name.clone(),
                handle_state.statement_ctor_args.clone(),
            )
        }
    };
    let statement_object = instantiate_statement(
        native_context,
        &statement_class,
        statement_ctor_args.as_ref(),
    )?;
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    let default_fetch_type = shared_handle.borrow().default_fetch_type;
    pdo_statement::attach_statement(
        &statement_object,
        &shared_handle,
        &this_object,
        query_text.clone(),
        None,
        default_fetch_type,
    );
    match connection.prepare_statement(
        native_context,
        handle_view,
        &query_text,
        option_map.as_ref(),
    ) {
        Ok(statement_driver) => {
            pdo_statement::set_statement_driver(&statement_object, statement_driver);
            construct_statement(
                native_context,
                &statement_object,
                &query_text,
                statement_ctor_args.as_ref(),
            )?;
            Ok(PhpValue::Object(statement_object))
        }
        Err(pdo_failure) => {
            pdo_statement::detach_statement(&statement_object);
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// The class `PDO::ATTR_STATEMENT_CLASS` names, checked as php-src does;
/// the error message otherwise.
fn check_statement_class(
    native_context: &mut dyn NativeContext,
    class_value: &PhpValue,
) -> Result<String, String> {
    let PhpValue::String(class_name) = class_value.resolve_reference() else {
        return Err("PDO::ATTR_STATEMENT_CLASS class must be a valid class".to_string());
    };
    let Some(found_name) =
        native_context.find_class_name(&class_name.convert_to_lossy_text(), true)
    else {
        return Err("PDO::ATTR_STATEMENT_CLASS class must be a valid class".to_string());
    };
    let found_name = found_name.convert_to_lossy_text();
    if !crate::is_class_derived(native_context, &found_name, "PDOStatement") {
        return Err(
            "PDO::ATTR_STATEMENT_CLASS class must be derived from PDOStatement".to_string(),
        );
    }
    if crate::find_constructor_access(native_context, &found_name)
        == Some(nphp_ext_api::MemberAccess::PublicAccess)
    {
        return Err("User-supplied statement class cannot have a public constructor".to_string());
    }
    Ok(found_name)
}

/// php-src's `pdo_stmt_instantiate()`.
fn instantiate_statement(
    native_context: &mut dyn NativeContext,
    statement_class: &str,
    statement_ctor_args: Option<&PhpValue>,
) -> Result<ObjectHandle, NativeError> {
    if statement_ctor_args.is_some()
        && crate::find_constructor_access(native_context, statement_class).is_none()
    {
        return Err(NativeError::create_throw(
            "Error",
            "User-supplied statement does not accept constructor arguments",
        ));
    }
    native_context.create_bare_object(statement_class)
}

/// php-src's `pdo_stmt_construct()`: sets `queryString`, then runs the
/// class's constructor (whatever its visibility).
fn construct_statement(
    native_context: &mut dyn NativeContext,
    statement_object: &ObjectHandle,
    query_text: &PhpString,
    statement_ctor_args: Option<&PhpValue>,
) -> Result<(), NativeError> {
    let class_name = statement_object.get_class_name().convert_to_lossy_text();
    native_context
        .get_engine_inspector()
        .write_scoped_property(
            statement_object,
            b"PDOStatement",
            b"queryString",
            PhpValue::String(query_text.clone()),
            true,
        )?;
    pdo_statement::mark_query_string_set(statement_object);
    if crate::find_constructor_access(native_context, &class_name).is_some() {
        let argument_array = match statement_ctor_args {
            Some(PhpValue::Array(argument_array)) => argument_array.clone(),
            _ => PhpArray::create_empty(),
        };
        let function_target = nphp_ext_api::FunctionTarget::ClassMethod {
            class_name: PhpString::from(class_name.as_str()),
            method_name: PhpString::from("__construct"),
        };
        native_context.get_engine_inspector().call_function_target(
            &function_target,
            Some(statement_object.clone()),
            &argument_array,
        )?;
    }
    Ok(())
}

/// Whether the handle is in a transaction (php-src's
/// `pdo_is_in_transaction()`).
fn check_in_transaction(shared_handle: &SharedHandle) -> bool {
    let handle_state = shared_handle.borrow();
    match handle_state
        .connection
        .as_ref()
        .and_then(|connection| connection.check_in_transaction())
    {
        Some(in_transaction) => in_transaction,
        None => handle_state.in_transaction,
    }
}

/// `PDO::beginTransaction()`.
pub fn run_begin_transaction(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, shared_handle) = read_this_handle(native_context)?;
    if check_in_transaction(&shared_handle) {
        return Err(create_simple_exception(
            native_context,
            "There is already an active transaction",
        ));
    }
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.begin_transaction(native_context, handle_view) {
        None => Err(create_simple_exception(
            native_context,
            "This driver doesn't support transactions",
        )),
        Some(Ok(())) => {
            shared_handle.borrow_mut().in_transaction = true;
            Ok(PhpValue::Bool(true))
        }
        Some(Err(pdo_failure)) => {
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDO::commit()` and `PDO::rollBack()`.
pub fn run_commit(native_context: &mut dyn NativeContext) -> NativeResult {
    end_transaction(native_context, true)
}

pub fn run_roll_back(native_context: &mut dyn NativeContext) -> NativeResult {
    end_transaction(native_context, false)
}

fn end_transaction(native_context: &mut dyn NativeContext, is_commit: bool) -> NativeResult {
    let (_, shared_handle) = read_this_handle(native_context)?;
    if !check_in_transaction(&shared_handle) {
        return Err(create_simple_exception(
            native_context,
            "There is no active transaction",
        ));
    }
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    let end_result = if is_commit {
        connection.commit_transaction(native_context, handle_view)
    } else {
        connection.roll_back_transaction(native_context, handle_view)
    };
    match end_result {
        Ok(()) => {
            shared_handle.borrow_mut().in_transaction = false;
            Ok(PhpValue::Bool(true))
        }
        Err(pdo_failure) => {
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDO::inTransaction()`.
pub fn run_in_transaction(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, shared_handle) = read_this_handle(native_context)?;
    Ok(PhpValue::Bool(check_in_transaction(&shared_handle)))
}

/// php-src's `pdo_dbh_attribute_set()`: false (after reporting) when the
/// attribute can't be set.
pub fn set_handle_attribute(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    attribute_id: i64,
    attribute_value: &PhpValue,
    value_argument_number: usize,
) -> Result<bool, NativeError> {
    // The constructor's `$options` (argument 4), or `setAttribute()`'s
    // `$value`.
    let value_parameter_name = if value_argument_number == 4 {
        "options"
    } else {
        "value"
    };
    let create_value_error = |native_context: &mut dyn NativeContext, error_text: &str| {
        native_context.create_argument_error(
            "ValueError",
            value_argument_number,
            value_parameter_name,
            error_text,
        )
    };
    match attribute_id {
        ATTR_ERRMODE => {
            let error_mode = read_long_param(attribute_value)?;
            if !(ERRMODE_SILENT..=ERRMODE_EXCEPTION).contains(&error_mode) {
                return Err(create_value_error(
                    native_context,
                    "Error mode must be one of the PDO::ERRMODE_* constants",
                ));
            }
            shared_handle.borrow_mut().error_mode = error_mode;
            return Ok(true);
        }
        ATTR_CASE => {
            let case_mode = read_long_param(attribute_value)?;
            if !matches!(case_mode, CASE_NATURAL | CASE_UPPER | CASE_LOWER) {
                return Err(create_value_error(
                    native_context,
                    "Case folding mode must be one of the PDO::CASE_* constants",
                ));
            }
            shared_handle.borrow_mut().desired_case = case_mode;
            return Ok(true);
        }
        ATTR_ORACLE_NULLS => {
            let null_mode = read_long_param(attribute_value)?;
            if !(NULL_NATURAL..=NULL_TO_STRING).contains(&null_mode) {
                return Err(create_value_error(
                    native_context,
                    "PDO::ATTR_ORACLE_NULLS must be one of the PDO::NULL_* constants",
                ));
            }
            shared_handle.borrow_mut().oracle_nulls = null_mode;
            return Ok(true);
        }
        ATTR_DEFAULT_FETCH_MODE => {
            let fetch_mode = match attribute_value {
                PhpValue::Array(mode_array) => {
                    if let Some(PhpValue::Int(first_mode)) = mode_array.get_value(&ArrayKey::Int(0))
                        && (*first_mode == FETCH_INTO || *first_mode == FETCH_CLASS)
                    {
                        return Err(create_value_error(
                            native_context,
                            "PDO::FETCH_INTO and PDO::FETCH_CLASS cannot be set as the default fetch mode",
                        ));
                    }
                    native_context.convert_to_int(attribute_value)
                }
                _ => read_long_param(attribute_value)?,
            };
            if fetch_mode == 0 {
                return Err(create_value_error(
                    native_context,
                    "Fetch mode must be a bitmask of PDO::FETCH_* constants",
                ));
            }
            shared_handle.borrow_mut().default_fetch_type = fetch_mode;
            return Ok(true);
        }
        ATTR_STRINGIFY_FETCHES => {
            let is_stringify = read_bool_param(attribute_value)?;
            shared_handle.borrow_mut().is_stringify = is_stringify;
            let connection = read_connection(shared_handle);
            let handle_view = shared_handle.borrow().get_handle_view();
            let _ = connection.set_attribute(
                native_context,
                handle_view,
                attribute_id,
                attribute_value,
            );
            return Ok(true);
        }
        ATTR_STATEMENT_CLASS => {
            if shared_handle.borrow().is_persistent {
                raise_impl_error(
                    native_context,
                    shared_handle,
                    None,
                    "HY000",
                    Some("PDO::ATTR_STATEMENT_CLASS cannot be used with persistent PDO instances"),
                )?;
                return Ok(false);
            }
            let create_type_error = |native_context: &mut dyn NativeContext, error_text: &str| {
                native_context.create_argument_error(
                    "TypeError",
                    value_argument_number,
                    value_parameter_name,
                    error_text,
                )
            };
            let PhpValue::Array(class_option) = attribute_value else {
                return Err(create_type_error(
                    native_context,
                    &format!(
                        "PDO::ATTR_STATEMENT_CLASS value must be of type array, {} given",
                        describe_value_name(attribute_value)
                    ),
                ));
            };
            let Some(class_value) = class_option.get_value(&ArrayKey::Int(0)) else {
                return Err(create_value_error(
                    native_context,
                    "PDO::ATTR_STATEMENT_CLASS value must be an array with the format array(classname, constructor_args)",
                ));
            };
            let class_name = match check_statement_class(native_context, class_value) {
                Ok(class_name) => class_name,
                Err(error_text) => return Err(create_type_error(native_context, &error_text)),
            };
            let ctor_args = class_option.get_value(&ArrayKey::Int(1)).cloned();
            if let Some(ctor_value) = &ctor_args
                && !matches!(ctor_value.resolve_reference(), PhpValue::Array(_))
            {
                return Err(create_type_error(
                    native_context,
                    &format!(
                        "PDO::ATTR_STATEMENT_CLASS constructor_args must be of type ?array, {} given",
                        describe_value_name(ctor_value)
                    ),
                ));
            }
            let mut handle_state = shared_handle.borrow_mut();
            handle_state.statement_class_name = class_name;
            handle_state.statement_ctor_args =
                ctor_args.map(|ctor_value| ctor_value.resolve_reference());
            return Ok(true);
        }
        _ => {}
    }
    let connection = read_connection(shared_handle);
    shared_handle.borrow_mut().clear_error();
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.set_attribute(native_context, handle_view, attribute_id, attribute_value) {
        None => {
            raise_impl_error(
                native_context,
                shared_handle,
                None,
                "IM001",
                Some("driver does not support setting attributes"),
            )?;
            Ok(false)
        }
        Some(Ok(true)) => Ok(true),
        Some(Ok(false)) => {
            report_handle_failure(native_context, shared_handle, PdoFailure::Quiet)?;
            Ok(false)
        }
        Some(Err(pdo_failure)) => {
            report_handle_failure(native_context, shared_handle, pdo_failure)?;
            Ok(false)
        }
    }
}

/// `PDO::setAttribute()`.
pub fn run_set_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_id = native_context.read_int_argument(0);
    let attribute_value = native_context.read_argument(1).resolve_reference();
    let (_, shared_handle) = read_this_handle(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let is_set = set_handle_attribute(
        native_context,
        &shared_handle,
        attribute_id,
        &attribute_value,
        2,
    )?;
    Ok(PhpValue::Bool(is_set))
}

/// `PDO::getAttribute()`.
pub fn run_get_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let attribute_id = native_context.read_int_argument(0);
    let (_, shared_handle) = read_this_handle(native_context)?;
    shared_handle.borrow_mut().clear_error();
    {
        let handle_state = shared_handle.borrow();
        match attribute_id {
            ATTR_PERSISTENT => return Ok(PhpValue::Bool(handle_state.is_persistent)),
            ATTR_CASE => return Ok(PhpValue::Int(handle_state.desired_case)),
            ATTR_ORACLE_NULLS => return Ok(PhpValue::Int(handle_state.oracle_nulls)),
            ATTR_ERRMODE => return Ok(PhpValue::Int(handle_state.error_mode)),
            ATTR_DRIVER_NAME => {
                let driver_name = handle_state
                    .driver_entry
                    .map(|driver_entry| driver_entry.driver_name)
                    .unwrap_or_default();
                return Ok(PhpValue::from(driver_name));
            }
            ATTR_STATEMENT_CLASS => {
                let mut class_info = PhpArray::create_empty();
                let _ = class_info
                    .push_value(PhpValue::from(handle_state.statement_class_name.as_str()));
                if let Some(ctor_args) = &handle_state.statement_ctor_args {
                    let _ = class_info.push_value(ctor_args.clone());
                }
                return Ok(PhpValue::Array(class_info));
            }
            ATTR_DEFAULT_FETCH_MODE => return Ok(PhpValue::Int(handle_state.default_fetch_type)),
            ATTR_STRINGIFY_FETCHES => return Ok(PhpValue::Bool(handle_state.is_stringify)),
            _ => {}
        }
    }
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.get_attribute(native_context, handle_view, attribute_id) {
        None => {
            raise_impl_error(
                native_context,
                &shared_handle,
                None,
                "IM001",
                Some("driver does not support getting attributes"),
            )?;
            Ok(PhpValue::Bool(false))
        }
        Some(Ok(Some(attribute_value))) => Ok(attribute_value),
        Some(Ok(None)) => {
            raise_impl_error(
                native_context,
                &shared_handle,
                None,
                "IM001",
                Some("driver does not support that attribute"),
            )?;
            Ok(PhpValue::Bool(false))
        }
        Some(Err(pdo_failure)) => {
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDO::exec()`.
pub fn run_exec(native_context: &mut dyn NativeContext) -> NativeResult {
    let query_text = native_context.read_string_argument(0);
    if query_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "statement",
            "must not be empty",
        ));
    }
    let (_, shared_handle) = read_this_handle(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.execute_direct(native_context, handle_view, &query_text) {
        Ok(affected_count) => Ok(PhpValue::Int(affected_count)),
        Err(pdo_failure) => {
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDO::lastInsertId()`.
pub fn run_last_insert_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let sequence_name = native_context.read_optional_string_argument(0);
    let (_, shared_handle) = read_this_handle(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.read_last_insert_id(native_context, handle_view, sequence_name.as_ref()) {
        None => {
            raise_impl_error(
                native_context,
                &shared_handle,
                None,
                "IM001",
                Some("driver does not support lastInsertId()"),
            )?;
            Ok(PhpValue::Bool(false))
        }
        Some(Ok(last_id)) => Ok(PhpValue::String(last_id)),
        Some(Err(pdo_failure)) => {
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDO::errorCode()`.
pub fn run_error_code(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, shared_handle) = read_this_handle(native_context)?;
    let query_statement = shared_handle.borrow().query_statement.clone();
    if let Some(query_statement) = query_statement {
        return Ok(PhpValue::from(
            pdo_statement::read_error_code(&query_statement).as_str(),
        ));
    }
    let error_code = shared_handle.borrow().error_code.clone();
    if error_code.is_empty() {
        return Ok(PhpValue::Null);
    }
    Ok(PhpValue::from(error_code.as_str()))
}

/// `PDO::errorInfo()`.
pub fn run_error_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, shared_handle) = read_this_handle(native_context)?;
    let mut error_info = PhpArray::create_empty();
    let query_statement = shared_handle.borrow().query_statement.clone();
    let connection = read_connection(&shared_handle);
    match query_statement {
        Some(query_statement) => {
            let statement_code = pdo_statement::read_error_code(&query_statement);
            let _ = error_info.push_value(PhpValue::from(statement_code.as_str()));
            if statement_code != ERR_NONE {
                let statement_driver = pdo_statement::read_statement_driver(&query_statement);
                for error_item in connection.collect_error_items(statement_driver.as_deref()) {
                    let _ = error_info.push_value(error_item);
                }
            }
        }
        None => {
            let error_code = shared_handle.borrow().error_code.clone();
            let _ = error_info.push_value(PhpValue::from(error_code.as_str()));
            if error_code != ERR_NONE {
                for error_item in connection.collect_error_items(None) {
                    let _ = error_info.push_value(error_item);
                }
            }
        }
    }
    while error_info.get_length() < 3 {
        let _ = error_info.push_value(PhpValue::Null);
    }
    Ok(PhpValue::Array(error_info))
}

/// `PDO::query()`.
pub fn run_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let query_text = native_context.read_string_argument(0);
    let fetch_mode = native_context.read_optional_int_argument(1);
    let fetch_argument_items = crate::read_variadic_items(native_context, 2);
    let (this_object, shared_handle) = read_this_handle(native_context)?;
    if query_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "query",
            "must not be empty",
        ));
    }
    shared_handle.borrow_mut().clear_error();
    let (statement_class, statement_ctor_args, default_fetch_type) = {
        let handle_state = shared_handle.borrow();
        (
            handle_state.statement_class_name.clone(),
            handle_state.statement_ctor_args.clone(),
            handle_state.default_fetch_type,
        )
    };
    let statement_object = instantiate_statement(
        native_context,
        &statement_class,
        statement_ctor_args.as_ref(),
    )?;
    pdo_statement::attach_statement(
        &statement_object,
        &shared_handle,
        &this_object,
        query_text.clone(),
        Some(query_text.clone()),
        default_fetch_type,
    );
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.prepare_statement(native_context, handle_view, &query_text, None) {
        Ok(statement_driver) => {
            pdo_statement::set_statement_driver(&statement_object, statement_driver);
            pdo_statement::clear_statement_error(&statement_object);
            let is_mode_set = match fetch_mode {
                None => true,
                Some(fetch_mode) => pdo_statement::setup_fetch_mode(
                    native_context,
                    &statement_object,
                    fetch_mode,
                    2,
                    &fetch_argument_items,
                )?,
            };
            if is_mode_set {
                pdo_statement::clear_statement_error(&statement_object);
                if pdo_statement::execute_for_query(native_context, &statement_object)? {
                    construct_statement(
                        native_context,
                        &statement_object,
                        &query_text,
                        statement_ctor_args.as_ref(),
                    )?;
                    return Ok(PhpValue::Object(statement_object));
                }
            }
            // Something broke: the handle keeps the statement's error.
            shared_handle.borrow_mut().query_statement = Some(statement_object.clone());
            pdo_statement::release_database_object(&statement_object);
            pdo_statement::report_statement_error(native_context, &statement_object)?;
            Ok(PhpValue::Bool(false))
        }
        Err(pdo_failure) => {
            pdo_statement::detach_statement(&statement_object);
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `PDO::quote()`.
pub fn run_quote(native_context: &mut dyn NativeContext) -> NativeResult {
    let unquoted_text = native_context.read_string_argument(0);
    let param_type = native_context
        .read_optional_int_argument(1)
        .unwrap_or(PARAM_STR);
    let (_, shared_handle) = read_this_handle(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let connection = read_connection(&shared_handle);
    let handle_view = shared_handle.borrow().get_handle_view();
    match connection.quote_string(
        native_context,
        handle_view,
        unquoted_text.get_byte_slice(),
        param_type,
    ) {
        None => {
            raise_impl_error(
                native_context,
                &shared_handle,
                None,
                "IM001",
                Some("driver does not support quoting"),
            )?;
            Ok(PhpValue::Bool(false))
        }
        Some(Ok(quoted_bytes)) => Ok(PhpValue::String(PhpString::from(quoted_bytes))),
        Some(Err(pdo_failure)) => {
            report_handle_failure(native_context, &shared_handle, pdo_failure)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `pdo_drivers()` and `PDO::getAvailableDrivers()`.
pub fn run_available_drivers(_native_context: &mut dyn NativeContext) -> NativeResult {
    let mut driver_name_items = PhpArray::create_empty();
    for driver_entry in crate::collect_driver_items() {
        let _ = driver_name_items.push_value(PhpValue::from(driver_entry.driver_name));
    }
    Ok(PhpValue::Array(driver_name_items))
}

/// The connection of a `PDO` object for a driver's own methods
/// (`Pdo\Sqlite::createFunction()`).
pub fn read_this_connection(
    native_context: &mut dyn NativeContext,
) -> Result<(SharedHandle, Rc<dyn PdoConnection>), NativeError> {
    let (_, shared_handle) = read_this_handle(native_context)?;
    let connection = read_connection(&shared_handle);
    Ok((shared_handle, connection))
}
