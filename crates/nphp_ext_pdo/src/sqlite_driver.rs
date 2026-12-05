//! The `pdo_sqlite` driver and the `Pdo\Sqlite` class, ported from
//! php-src's `ext/pdo_sqlite` (`sqlite_driver.c`, `sqlite_statement.c`,
//! `pdo_sqlite.c`) on the bundled SQLite (`nphp_sqlite3_sys`).
//!
//! User functions, aggregates, collations and the authorizer are PHP
//! callables SQLite calls back while a statement runs; the callbacks get
//! the running function's context through [`CALLBACK_CONTEXT`], set
//! around every SQLite call that can call them.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::php_stream::{NativeStreamBackend, NativeStreamOpening, register_native_stream};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, PhpArray, PhpReference, PhpString, PhpValue,
};
use nphp_sqlite3_sys as ffi;

use crate::pdo_driver::{
    ATTR_CLIENT_VERSION, ATTR_CURSOR, ATTR_SERVER_VERSION, ATTR_TIMEOUT, BoundParam, CASE_NATURAL,
    CURSOR_FWDONLY, ColumnInfo, ConnectRequest, ConnectionSetting, ERRMODE_EXCEPTION,
    ERRMODE_WARNING, HandleView, PARAM_BOOL, PARAM_INT, PARAM_LOB, PARAM_NULL, PARAM_STMT,
    PLACEHOLDER_NAMED, PLACEHOLDER_POSITIONAL, ParamEvent, PdoConnection, PdoDriverEntry,
    PdoFailure, PdoStatementDriver, ScannerKind, StatementCore, describe_value_name,
    read_long_param, read_option_int,
};
use crate::pdo_handle;

/// The `pdo_sqlite` extension.
pub static PDO_SQLITE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "pdo_sqlite",
    extension_version: "8.5.13",
    stub_source: include_str!("pdo_sqlite.stub.php"),
    function_items: &[],
    method_items: SQLITE_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The driver (php-src's `pdo_sqlite_driver`).
pub static SQLITE_DRIVER_ENTRY: PdoDriverEntry = PdoDriverEntry {
    driver_name: "sqlite",
    specific_class_name: "Pdo\\Sqlite",
    open_connection: open_sqlite_connection,
    legacy_method_module: Some(&SQLITE_LEGACY_MODULE),
};

/// The methods pdo_sqlite adds to the PDO objects it connects
/// (`PDO_SQLite_Ext`), deprecated in PHP 8.5.
static SQLITE_LEGACY_MODULE: ExtensionModule = ExtensionModule {
    extension_name: "pdo_sqlite",
    extension_version: "8.5.13",
    stub_source: include_str!("sqlite_legacy.stub.php"),
    function_items: &[],
    method_items: &[
        ("PDO", "sqliteCreateAggregate", run_create_aggregate),
        ("PDO", "sqliteCreateCollation", run_create_collation),
        ("PDO", "sqliteCreateFunction", run_create_function),
    ],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// `Pdo\Sqlite`'s attributes (php-src's `pdo_sqlite_attr`).
const ATTR_OPEN_FLAGS: i64 = 1000;
const ATTR_READONLY_STATEMENT: i64 = 1001;
const ATTR_EXTENDED_RESULT_CODES: i64 = 1002;
const ATTR_BUSY_STATEMENT: i64 = 1003;
const ATTR_EXPLAIN_STATEMENT: i64 = 1004;
const ATTR_TRANSACTION_MODE: i64 = 1005;
const TRANSACTION_MODE_DEFERRED: i64 = 0;
const TRANSACTION_MODE_IMMEDIATE: i64 = 1;
const TRANSACTION_MODE_EXCLUSIVE: i64 = 2;

const SQLITE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("Pdo\\Sqlite", "createAggregate", run_create_aggregate),
    ("Pdo\\Sqlite", "createCollation", run_create_collation),
    ("Pdo\\Sqlite", "createFunction", run_create_function),
    ("Pdo\\Sqlite", "loadExtension", run_load_extension),
    ("Pdo\\Sqlite", "openBlob", run_open_blob),
    ("Pdo\\Sqlite", "setAuthorizer", run_set_authorizer),
];

/// The version of the bundled SQLite (`sqlite3_libversion()`).
pub fn read_library_version() -> String {
    // SAFETY: SQLite returns a static NUL-terminated string.
    unsafe { CStr::from_ptr(ffi::sqlite3_libversion()) }
        .to_string_lossy()
        .into_owned()
}

thread_local! {
    /// The context of the built-in function that is running SQLite, for
    /// the PHP callbacks SQLite calls meanwhile.
    static CALLBACK_CONTEXT: Cell<Option<*mut (dyn NativeContext + 'static)>> =
        const { Cell::new(None) };
    /// The first error a PHP callback threw (php-src's `EG(exception)`):
    /// later callbacks don't run while it is pending.
    static CALLBACK_ERROR: RefCell<Option<NativeError>> = const { RefCell::new(None) };
}

/// Runs an SQLite call that may call PHP callbacks, giving them
/// `native_context`; returns the call's result and the error a callback
/// threw.
fn run_with_callbacks<ResultType>(
    native_context: &mut dyn NativeContext,
    sqlite_call: impl FnOnce() -> ResultType,
) -> (ResultType, Option<NativeError>) {
    let context_pointer: *mut (dyn NativeContext + '_) = native_context;
    // SAFETY: the pointer is only used by the callbacks during
    // `sqlite_call`, while `native_context` is borrowed here and nothing
    // else uses it; it is taken away before this returns.
    let context_pointer: *mut (dyn NativeContext + 'static) =
        unsafe { std::mem::transmute(context_pointer) };
    let previous_context =
        CALLBACK_CONTEXT.with(|context_cell| context_cell.replace(Some(context_pointer)));
    let previous_error = CALLBACK_ERROR.with(|error_cell| error_cell.borrow_mut().take());
    let call_result = sqlite_call();
    CALLBACK_CONTEXT.with(|context_cell| context_cell.set(previous_context));
    let callback_error = CALLBACK_ERROR
        .with(|error_cell| std::mem::replace(&mut *error_cell.borrow_mut(), previous_error));
    (call_result, callback_error)
}

/// Runs a callback's body with the running function's context; `None`
/// when there is none or a callback already threw.
fn run_in_callback<ResultType>(
    callback_body: impl FnOnce(&mut dyn NativeContext) -> Result<ResultType, NativeError>,
) -> Option<ResultType> {
    let has_error = CALLBACK_ERROR.with(|error_cell| error_cell.borrow().is_some());
    if has_error {
        return None;
    }
    let context_pointer = CALLBACK_CONTEXT.with(Cell::get)?;
    // SAFETY: set by `run_with_callbacks` for the length of the SQLite
    // call that is calling back.
    let native_context = unsafe { &mut *context_pointer };
    match callback_body(native_context) {
        Ok(callback_result) => Some(callback_result),
        Err(native_error) => {
            CALLBACK_ERROR.with(|error_cell| *error_cell.borrow_mut() = Some(native_error));
            None
        }
    }
}

/// The bytes of a C string SQLite returned, `None` for a null pointer.
fn read_c_bytes(text_pointer: *const c_char) -> Option<Vec<u8>> {
    if text_pointer.is_null() {
        return None;
    }
    // SAFETY: SQLite returns NUL-terminated strings.
    Some(unsafe { CStr::from_ptr(text_pointer) }.to_bytes().to_vec())
}

/// A C string of `text_bytes`, cut at its first NUL as C code sees it.
fn create_c_string(text_bytes: &[u8]) -> CString {
    let cut_length = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..cut_length]).unwrap_or_default()
}

/// A user function or aggregate (php-src's `pdo_sqlite_func`).
struct FunctionEntry {
    function_callable: RefCell<Option<PhpValue>>,
    step_callable: RefCell<Option<PhpValue>>,
    final_callable: RefCell<Option<PhpValue>>,
}

/// A collation (php-src's `pdo_sqlite_collation`).
struct CollationEntry {
    compare_callable: RefCell<Option<PhpValue>>,
}

/// The state of one aggregate call (php-src's `aggregate_context`).
struct AggregateState {
    context_reference: PhpReference,
    row_number: i64,
}

/// The open database (php-src's `pdo_sqlite_db_handle`), shared by the
/// connection and its statements.
struct SqliteDatabase {
    database_pointer: *mut ffi::sqlite3,
    /// `einfo`: the last error's code and message.
    error_code: Cell<c_int>,
    error_message: RefCell<Vec<u8>>,
    transaction_mode: Cell<i64>,
    /// Boxed: SQLite keeps a pointer to each entry.
    #[allow(clippy::vec_box, reason = "SQLite keeps a pointer to each entry")]
    function_items: RefCell<Vec<Box<FunctionEntry>>>,
    #[allow(clippy::vec_box, reason = "SQLite keeps a pointer to each entry")]
    collation_items: RefCell<Vec<Box<CollationEntry>>>,
    authorizer_callable: RefCell<Option<PhpValue>>,
}

impl Drop for SqliteDatabase {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `sqlite3_open_v2` and is closed
        // once; `close_v2` waits for statements and blobs still open.
        unsafe {
            ffi::sqlite3_set_authorizer(self.database_pointer, None, std::ptr::null_mut());
            ffi::sqlite3_close_v2(self.database_pointer);
        }
    }
}

impl SqliteDatabase {
    /// php-src's `pdo_sqlite_error()`: records SQLite's error and gives
    /// its SQLSTATE.
    fn record_error(&self) -> PdoFailure {
        // SAFETY: the handle is open.
        let error_code = unsafe { ffi::sqlite3_errcode(self.database_pointer) };
        self.error_code.set(error_code);
        if error_code == ffi::SQLITE_OK {
            return PdoFailure::SqlState(pdo_handle::ERR_NONE.to_string());
        }
        // SAFETY: as above.
        *self.error_message.borrow_mut() =
            read_c_bytes(unsafe { ffi::sqlite3_errmsg(self.database_pointer) }).unwrap_or_default();
        PdoFailure::SqlState(map_error_state(error_code).to_string())
    }

    /// `sqlite3_exec()` of a statement without results.
    fn execute_text(
        &self,
        native_context: &mut dyn NativeContext,
        sql_bytes: &[u8],
    ) -> Result<(), PdoFailure> {
        let sql_text = create_c_string(sql_bytes);
        let (exec_code, callback_error) = run_with_callbacks(native_context, || {
            // SAFETY: the handle is open and the SQL is NUL-terminated.
            unsafe {
                ffi::sqlite3_exec(
                    self.database_pointer,
                    sql_text.as_ptr(),
                    None,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            }
        });
        if let Some(callback_error) = callback_error {
            return Err(PdoFailure::Native(callback_error));
        }
        if exec_code != ffi::SQLITE_OK {
            return Err(self.record_error());
        }
        Ok(())
    }
}

/// The SQLSTATE of an SQLite error code.
fn map_error_state(error_code: c_int) -> &'static str {
    match error_code {
        ffi::SQLITE_NOTFOUND => "42S02",
        ffi::SQLITE_INTERRUPT => "01002",
        ffi::SQLITE_NOLFS => "HYC00",
        ffi::SQLITE_TOOBIG => "22001",
        ffi::SQLITE_CONSTRAINT => "23000",
        _ => "HY000",
    }
}

/// php-src's `make_filename_safe()`: the path SQLite opens.
fn make_safe_filename(native_context: &mut dyn NativeContext, file_name: &[u8]) -> Option<Vec<u8>> {
    if file_name.len() >= 5 && file_name[..5].eq_ignore_ascii_case(b"file:") {
        return Some(file_name.to_vec());
    }
    if !file_name.is_empty() && file_name != b":memory:" {
        let file_access = native_context.get_file_access();
        return nphp_ext_api::virtual_path::expand_file_path(file_access.as_ref(), file_name);
    }
    Some(file_name.to_vec())
}

/// php-src's `pdo_sqlite_handle_factory()`.
fn open_sqlite_connection(
    native_context: &mut dyn NativeContext,
    connect_request: &ConnectRequest<'_>,
) -> Result<Box<dyn PdoConnection>, NativeError> {
    let data_source = &connect_request.data_source;
    let cut_length = data_source
        .iter()
        .position(|source_byte| *source_byte == 0)
        .unwrap_or(data_source.len());
    let Some(file_name) = make_safe_filename(native_context, &data_source[..cut_length]) else {
        return Err(pdo_handle::create_simple_exception(
            native_context,
            &format!(
                "open_basedir prohibits opening {}",
                String::from_utf8_lossy(&data_source[..cut_length])
            ),
        ));
    };
    let option_map = connect_request.driver_option_map;
    let open_flags = read_option_int(
        native_context,
        option_map,
        ATTR_OPEN_FLAGS,
        i64::from(ffi::SQLITE_OPEN_READWRITE | ffi::SQLITE_OPEN_CREATE),
    ) as c_int
        | ffi::SQLITE_OPEN_URI;
    let file_text = create_c_string(&file_name);
    let mut database_pointer: *mut ffi::sqlite3 = std::ptr::null_mut();
    // SAFETY: the name is NUL-terminated; SQLite writes the handle.
    let open_code = unsafe {
        ffi::sqlite3_open_v2(
            file_text.as_ptr(),
            &mut database_pointer,
            open_flags,
            std::ptr::null(),
        )
    };
    if open_code != ffi::SQLITE_OK {
        // SAFETY: SQLite gives a handle (or null) even when it fails.
        let (error_code, error_message) = unsafe {
            let error_code = if database_pointer.is_null() {
                open_code
            } else {
                ffi::sqlite3_errcode(database_pointer)
            };
            let error_message = if database_pointer.is_null() {
                read_c_bytes(ffi::sqlite3_errstr(open_code)).unwrap_or_default()
            } else {
                read_c_bytes(ffi::sqlite3_errmsg(database_pointer)).unwrap_or_default()
            };
            ffi::sqlite3_close_v2(database_pointer);
            (error_code, error_message)
        };
        return Err(pdo_handle::create_connect_exception(
            native_context,
            i64::from(error_code),
            &String::from_utf8_lossy(&error_message),
            map_error_state(error_code),
        ));
    }
    let sqlite_database = Rc::new(SqliteDatabase {
        database_pointer,
        error_code: Cell::new(0),
        error_message: RefCell::new(Vec::new()),
        transaction_mode: Cell::new(TRANSACTION_MODE_DEFERRED),
        function_items: RefCell::new(Vec::new()),
        collation_items: RefCell::new(Vec::new()),
        authorizer_callable: RefCell::new(None),
    });
    // SAFETY: the authorizer's data is the database, which outlives the
    // handle's use (the authorizer is removed before it closes).
    unsafe {
        ffi::sqlite3_set_authorizer(
            database_pointer,
            Some(call_authorizer),
            Rc::as_ptr(&sqlite_database) as *mut c_void,
        );
    }
    let timeout_seconds = read_option_int(native_context, option_map, ATTR_TIMEOUT, 60);
    // SAFETY: the handle is open.
    unsafe {
        ffi::sqlite3_busy_timeout(
            database_pointer,
            timeout_seconds.saturating_mul(1000) as c_int,
        );
    }
    Ok(Box::new(SqliteConnection { sqlite_database }))
}

/// A connection (php-src's `sqlite_methods`).
struct SqliteConnection {
    sqlite_database: Rc<SqliteDatabase>,
}

impl PdoConnection for SqliteConnection {
    fn get_connection_setting(&self) -> ConnectionSetting {
        ConnectionSetting {
            alloc_own_columns: true,
            skipped_param_events: 0x7F ^ (1 << ParamEvent::ExecPre as u8),
            native_case: CASE_NATURAL,
            max_escaped_char_length: 2,
        }
    }

    fn get_scanner_kind(&self) -> ScannerKind {
        ScannerKind::Sqlite
    }

    fn prepare_statement(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        query_text: &PhpString,
        driver_option_map: Option<&PhpArray>,
    ) -> Result<Box<dyn PdoStatementDriver>, PdoFailure> {
        let sqlite_database = &self.sqlite_database;
        if read_option_int(
            native_context,
            driver_option_map,
            ATTR_CURSOR,
            CURSOR_FWDONLY,
        ) != CURSOR_FWDONLY
        {
            sqlite_database.error_code.set(ffi::SQLITE_ERROR);
            return Err(sqlite_database.record_error());
        }
        let query_bytes = query_text.get_byte_slice();
        let mut statement_pointer: *mut ffi::sqlite3_stmt = std::ptr::null_mut();
        let (prepare_code, callback_error) = run_with_callbacks(native_context, || {
            // SAFETY: the handle is open; the length bounds the SQL.
            unsafe {
                ffi::sqlite3_prepare_v2(
                    sqlite_database.database_pointer,
                    query_bytes.as_ptr().cast(),
                    c_int::try_from(query_bytes.len()).unwrap_or(c_int::MAX),
                    &mut statement_pointer,
                    std::ptr::null_mut(),
                )
            }
        });
        if let Some(callback_error) = callback_error {
            // SAFETY: a statement SQLite made is finalized once.
            unsafe { ffi::sqlite3_finalize(statement_pointer) };
            return Err(PdoFailure::Native(callback_error));
        }
        if prepare_code != ffi::SQLITE_OK {
            // SAFETY: as above (null is allowed).
            unsafe { ffi::sqlite3_finalize(statement_pointer) };
            return Err(sqlite_database.record_error());
        }
        Ok(Box::new(SqliteStatement {
            sqlite_database: sqlite_database.clone(),
            statement_pointer,
            is_pre_fetched: Cell::new(false),
            is_done: Cell::new(false),
        }))
    }

    fn execute_direct(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        query_text: &PhpString,
    ) -> Result<i64, PdoFailure> {
        self.sqlite_database
            .execute_text(native_context, query_text.get_byte_slice())?;
        // SAFETY: the handle is open.
        Ok(unsafe { ffi::sqlite3_changes64(self.sqlite_database.database_pointer) })
    }

    fn quote_string(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        unquoted_bytes: &[u8],
        _param_type: i64,
    ) -> Option<Result<Vec<u8>, PdoFailure>> {
        if unquoted_bytes.len() > (i32::MAX as usize - 3) / 2 {
            return Some(Err(PdoFailure::Quiet));
        }
        if unquoted_bytes.contains(&0) {
            let error_text = "SQLite PDO::quote does not support null bytes";
            if handle_view.error_mode == ERRMODE_EXCEPTION {
                return Some(Err(PdoFailure::Native(
                    pdo_handle::create_simple_exception(native_context, error_text),
                )));
            }
            if handle_view.error_mode == ERRMODE_WARNING {
                native_context.report_warning(error_text);
            }
            return Some(Err(PdoFailure::Quiet));
        }
        let mut quoted_bytes = Vec::with_capacity(unquoted_bytes.len() + 2);
        quoted_bytes.push(b'\'');
        for unquoted_byte in unquoted_bytes {
            if *unquoted_byte == b'\'' {
                quoted_bytes.push(b'\'');
            }
            quoted_bytes.push(*unquoted_byte);
        }
        quoted_bytes.push(b'\'');
        Some(Ok(quoted_bytes))
    }

    fn begin_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Option<Result<(), PdoFailure>> {
        let begin_text: &[u8] = match self.sqlite_database.transaction_mode.get() {
            TRANSACTION_MODE_DEFERRED => b"BEGIN DEFERRED TRANSACTION",
            TRANSACTION_MODE_IMMEDIATE => b"BEGIN IMMEDIATE TRANSACTION",
            TRANSACTION_MODE_EXCLUSIVE => b"BEGIN EXCLUSIVE TRANSACTION",
            _ => b"BEGIN",
        };
        Some(
            self.sqlite_database
                .execute_text(native_context, begin_text),
        )
    }

    fn commit_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Result<(), PdoFailure> {
        self.sqlite_database.execute_text(native_context, b"COMMIT")
    }

    fn roll_back_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Result<(), PdoFailure> {
        self.sqlite_database
            .execute_text(native_context, b"ROLLBACK")
    }

    fn check_in_transaction(&self) -> Option<bool> {
        // SAFETY: the handle is open.
        Some(unsafe { ffi::sqlite3_get_autocommit(self.sqlite_database.database_pointer) } == 0)
    }

    fn set_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        attribute_id: i64,
        attribute_value: &PhpValue,
    ) -> Option<Result<bool, PdoFailure>> {
        let database_pointer = self.sqlite_database.database_pointer;
        let read_value = || read_long_param(attribute_value).map_err(PdoFailure::Native);
        Some(match attribute_id {
            ATTR_TIMEOUT => read_value().map(|timeout_seconds| {
                // SAFETY: the handle is open.
                unsafe {
                    ffi::sqlite3_busy_timeout(
                        database_pointer,
                        timeout_seconds.saturating_mul(1000) as c_int,
                    )
                };
                true
            }),
            ATTR_EXTENDED_RESULT_CODES => read_value().map(|is_on| {
                // SAFETY: the handle is open.
                unsafe { ffi::sqlite3_extended_result_codes(database_pointer, is_on as c_int) };
                true
            }),
            ATTR_TRANSACTION_MODE => read_value().map(|transaction_mode| match transaction_mode {
                TRANSACTION_MODE_DEFERRED
                | TRANSACTION_MODE_IMMEDIATE
                | TRANSACTION_MODE_EXCLUSIVE => {
                    self.sqlite_database.transaction_mode.set(transaction_mode);
                    true
                }
                _ => false,
            }),
            _ => Ok(false),
        })
    }

    fn get_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        attribute_id: i64,
    ) -> Option<Result<Option<PhpValue>, PdoFailure>> {
        Some(Ok(match attribute_id {
            ATTR_CLIENT_VERSION | ATTR_SERVER_VERSION => {
                Some(PhpValue::from(read_library_version().as_str()))
            }
            ATTR_TRANSACTION_MODE => {
                Some(PhpValue::Int(self.sqlite_database.transaction_mode.get()))
            }
            _ => None,
        }))
    }

    fn read_last_insert_id(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        _sequence_name: Option<&PhpString>,
    ) -> Option<Result<PhpString, PdoFailure>> {
        // SAFETY: the handle is open.
        let row_id =
            unsafe { ffi::sqlite3_last_insert_rowid(self.sqlite_database.database_pointer) };
        Some(Ok(PhpString::from(row_id.to_string().as_str())))
    }

    fn collect_error_items(
        &self,
        _statement_driver: Option<&dyn PdoStatementDriver>,
    ) -> Vec<PhpValue> {
        let error_code = self.sqlite_database.error_code.get();
        if error_code == 0 {
            return Vec::new();
        }
        vec![
            PhpValue::Int(i64::from(error_code)),
            PhpValue::String(PhpString::from(
                self.sqlite_database.error_message.borrow().clone(),
            )),
        ]
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn take_owned_values(&self) -> Vec<PhpValue> {
        let sqlite_database = &self.sqlite_database;
        let mut owned_value_items = Vec::new();
        if let Some(authorizer_callable) = sqlite_database.authorizer_callable.borrow_mut().take() {
            owned_value_items.push(authorizer_callable);
        }
        for function_entry in sqlite_database.function_items.borrow().iter() {
            for callable_cell in [
                &function_entry.function_callable,
                &function_entry.step_callable,
                &function_entry.final_callable,
            ] {
                if let Some(callable_value) = callable_cell.borrow_mut().take() {
                    owned_value_items.push(callable_value);
                }
            }
        }
        for collation_entry in sqlite_database.collation_items.borrow().iter() {
            if let Some(callable_value) = collation_entry.compare_callable.borrow_mut().take() {
                owned_value_items.push(callable_value);
            }
        }
        owned_value_items
    }
}

/// A prepared statement (php-src's `pdo_sqlite_stmt`).
struct SqliteStatement {
    sqlite_database: Rc<SqliteDatabase>,
    statement_pointer: *mut ffi::sqlite3_stmt,
    is_pre_fetched: Cell<bool>,
    is_done: Cell<bool>,
}

impl Drop for SqliteStatement {
    fn drop(&mut self) {
        // SAFETY: the statement was prepared and is finalized once.
        unsafe { ffi::sqlite3_finalize(self.statement_pointer) };
    }
}

impl SqliteStatement {
    /// `sqlite3_step()` with the callbacks' context.
    fn step_statement(&self, native_context: &mut dyn NativeContext) -> Result<c_int, PdoFailure> {
        let (step_code, callback_error) = run_with_callbacks(native_context, || {
            // SAFETY: the statement is prepared.
            unsafe { ffi::sqlite3_step(self.statement_pointer) }
        });
        if let Some(callback_error) = callback_error {
            // SAFETY: as above.
            unsafe { ffi::sqlite3_reset(self.statement_pointer) };
            self.is_done.set(true);
            return Err(PdoFailure::Native(callback_error));
        }
        Ok(step_code)
    }

    fn reset_statement(&self) {
        // SAFETY: the statement is prepared.
        unsafe { ffi::sqlite3_reset(self.statement_pointer) };
    }

    /// The result of a bind call: an error unless it is `SQLITE_OK`.
    fn check_bind(&self, bind_code: c_int) -> Result<(), PdoFailure> {
        if bind_code == ffi::SQLITE_OK {
            return Ok(());
        }
        Err(self.sqlite_database.record_error())
    }

    fn bind_null(&self, parameter_index: c_int) -> Result<(), PdoFailure> {
        // SAFETY: the statement is prepared.
        self.check_bind(unsafe { ffi::sqlite3_bind_null(self.statement_pointer, parameter_index) })
    }

    /// Binds a text (or BLOB) copy of `value_bytes`.
    fn bind_bytes(
        &self,
        parameter_index: c_int,
        value_bytes: &[u8],
        is_blob: bool,
    ) -> Result<(), PdoFailure> {
        // SAFETY: the statement is prepared; SQLite copies the bytes.
        let bind_code = unsafe {
            if is_blob {
                ffi::sqlite3_bind_blob64(
                    self.statement_pointer,
                    parameter_index,
                    value_bytes.as_ptr().cast(),
                    value_bytes.len() as u64,
                    ffi::SQLITE_TRANSIENT,
                )
            } else {
                ffi::sqlite3_bind_text64(
                    self.statement_pointer,
                    parameter_index,
                    value_bytes.as_ptr().cast(),
                    value_bytes.len() as u64,
                    ffi::SQLITE_TRANSIENT,
                    ffi::SQLITE_UTF8 as u8,
                )
            }
        };
        if is_blob {
            // php-src returns failure for a BLOB without recording the
            // error.
            return if bind_code == ffi::SQLITE_OK {
                Ok(())
            } else {
                Err(PdoFailure::Quiet)
            };
        }
        self.check_bind(bind_code)
    }

    /// php-src's `pdo_sqlite_stmt_param_hook()` at `EXEC_PRE`.
    fn bind_parameter(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &StatementCore,
        bound_param: &mut BoundParam,
    ) -> Result<(), PdoFailure> {
        if statement_core.is_executed && !self.is_done.get() {
            self.reset_statement();
            self.is_done.set(true);
        }
        if !bound_param.is_param {
            return Ok(());
        }
        if bound_param.param_number == -1 {
            let param_name = bound_param
                .param_name
                .as_ref()
                .map(|param_name| create_c_string(param_name.get_byte_slice()))
                .unwrap_or_default();
            // SAFETY: the statement is prepared; the name is NUL-terminated.
            bound_param.param_number = i64::from(unsafe {
                ffi::sqlite3_bind_parameter_index(self.statement_pointer, param_name.as_ptr())
            }) - 1;
        }
        let parameter_index = (bound_param.param_number + 1) as c_int;
        let base_type = bound_param.param_type & !crate::pdo_driver::PARAM_FLAG_MASK;
        let param_value = bound_param.read_param_value();
        match base_type {
            PARAM_STMT => Err(PdoFailure::Quiet),
            PARAM_NULL => self.bind_null(parameter_index),
            PARAM_INT | PARAM_BOOL => {
                if matches!(param_value, PhpValue::Null) {
                    return self.bind_null(parameter_index);
                }
                let int_value = native_context.convert_to_int(&param_value);
                bound_param.write_param_value(PhpValue::Int(int_value));
                // SAFETY: the statement is prepared.
                self.check_bind(unsafe {
                    ffi::sqlite3_bind_int64(self.statement_pointer, parameter_index, int_value)
                })
            }
            PARAM_LOB => {
                let lob_bytes = match &param_value {
                    PhpValue::Resource(stream_resource) => {
                        match nphp_ext_api::php_stream::PhpStream::find_resource_stream(
                            stream_resource,
                        ) {
                            Some(lob_stream) => lob_stream.read_remaining(native_context, None),
                            None => {
                                return Err(PdoFailure::SqlState("HY105".to_string()));
                            }
                        }
                    }
                    PhpValue::Null => return self.bind_null(parameter_index),
                    other_value => native_context
                        .convert_to_string(other_value)?
                        .get_byte_slice()
                        .to_vec(),
                };
                bound_param.write_param_value(PhpValue::String(PhpString::from(lob_bytes.clone())));
                self.bind_bytes(parameter_index, &lob_bytes, true)
            }
            _ => {
                if matches!(param_value, PhpValue::Null) {
                    return self.bind_null(parameter_index);
                }
                let string_value = match &param_value {
                    PhpValue::String(string_value) => string_value.clone(),
                    other_value => {
                        let string_value = native_context.convert_to_string(other_value)?;
                        bound_param.write_param_value(PhpValue::String(string_value.clone()));
                        string_value
                    }
                };
                self.bind_bytes(parameter_index, string_value.get_byte_slice(), false)
            }
        }
    }
}

impl PdoStatementDriver for SqliteStatement {
    fn get_placeholder_support(&self) -> u8 {
        PLACEHOLDER_POSITIONAL | PLACEHOLDER_NAMED
    }

    fn execute_statement(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        _active_query: Option<&PhpString>,
    ) -> Result<(), PdoFailure> {
        if statement_core.is_executed && !self.is_done.get() {
            self.reset_statement();
        }
        self.is_done.set(false);
        match self.step_statement(native_context)? {
            ffi::SQLITE_ROW => {
                self.is_pre_fetched.set(true);
                // SAFETY: the statement is prepared.
                statement_core.set_column_count(i64::from(unsafe {
                    ffi::sqlite3_data_count(self.statement_pointer)
                }));
                Ok(())
            }
            ffi::SQLITE_DONE => {
                // SAFETY: as above.
                unsafe {
                    statement_core.set_column_count(i64::from(ffi::sqlite3_column_count(
                        self.statement_pointer,
                    )));
                    statement_core.row_count =
                        ffi::sqlite3_changes64(self.sqlite_database.database_pointer);
                }
                self.reset_statement();
                self.is_done.set(true);
                Ok(())
            }
            _ => {
                self.reset_statement();
                Err(self.sqlite_database.record_error())
            }
        }
    }

    fn fetch_row(
        &self,
        native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        _fetch_orientation: i64,
        _fetch_offset: i64,
    ) -> Result<bool, PdoFailure> {
        if self.is_pre_fetched.get() {
            self.is_pre_fetched.set(false);
            return Ok(true);
        }
        if self.is_done.get() {
            return Ok(false);
        }
        match self.step_statement(native_context)? {
            ffi::SQLITE_ROW => Ok(true),
            ffi::SQLITE_DONE => {
                self.is_done.set(true);
                self.reset_statement();
                Ok(false)
            }
            step_code => {
                if step_code == ffi::SQLITE_ERROR {
                    self.reset_statement();
                }
                Err(self.sqlite_database.record_error())
            }
        }
    }

    fn describe_column(
        &self,
        _statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Result<ColumnInfo, PdoFailure> {
        // SAFETY: the statement is prepared.
        if column_number >= i64::from(unsafe { ffi::sqlite3_column_count(self.statement_pointer) })
        {
            return Err(self.sqlite_database.record_error());
        }
        // SAFETY: the column exists.
        let column_name = read_c_bytes(unsafe {
            ffi::sqlite3_column_name(self.statement_pointer, column_number as c_int)
        })
        .unwrap_or_default();
        Ok(ColumnInfo {
            column_name: PhpString::from(column_name),
            max_length: None,
            precision_value: 0,
        })
    }

    fn read_column(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        column_number: i64,
        _requested_type: Option<i64>,
    ) -> Result<PhpValue, PdoFailure> {
        let statement_pointer = self.statement_pointer;
        // SAFETY: the statement is prepared.
        if column_number >= i64::from(unsafe { ffi::sqlite3_data_count(statement_pointer) }) {
            return Err(self.sqlite_database.record_error());
        }
        let column_index = column_number as c_int;
        // SAFETY: the column exists in the current row; the text and BLOB
        // pointers are read before any other call on the statement.
        unsafe {
            Ok(
                match ffi::sqlite3_column_type(statement_pointer, column_index) {
                    ffi::SQLITE_NULL => PhpValue::Null,
                    ffi::SQLITE_INTEGER => {
                        PhpValue::Int(ffi::sqlite3_column_int64(statement_pointer, column_index))
                    }
                    ffi::SQLITE_FLOAT => {
                        PhpValue::Float(ffi::sqlite3_column_double(statement_pointer, column_index))
                    }
                    column_type => {
                        let data_pointer: *const u8 = if column_type == ffi::SQLITE_BLOB {
                            ffi::sqlite3_column_blob(statement_pointer, column_index).cast()
                        } else {
                            ffi::sqlite3_column_text(statement_pointer, column_index)
                        };
                        let byte_count = ffi::sqlite3_column_bytes(statement_pointer, column_index);
                        let column_bytes = if data_pointer.is_null() || byte_count <= 0 {
                            Vec::new()
                        } else {
                            std::slice::from_raw_parts(data_pointer, byte_count as usize).to_vec()
                        };
                        PhpValue::String(PhpString::from(column_bytes))
                    }
                },
            )
        }
    }

    fn run_param_hook(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        bound_param: &mut BoundParam,
        param_event: ParamEvent,
    ) -> Result<(), PdoFailure> {
        if param_event != ParamEvent::ExecPre {
            return Ok(());
        }
        self.bind_parameter(native_context, statement_core, bound_param)
    }

    fn has_param_hook(&self) -> bool {
        true
    }

    fn set_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        attribute_id: i64,
        attribute_value: &PhpValue,
    ) -> Option<Result<bool, PdoFailure>> {
        if attribute_id != ATTR_EXPLAIN_STATEMENT {
            return Some(Ok(false));
        }
        let PhpValue::Int(explain_mode) = attribute_value.resolve_reference() else {
            return Some(Err(PdoFailure::Native(NativeError::create_type_error(
                format!(
                    "explain mode must be of type int, {} given",
                    describe_value_name(attribute_value)
                ),
            ))));
        };
        if !(0..=2).contains(&explain_mode) {
            return Some(Err(PdoFailure::Native(NativeError::create_value_error(
                "explain mode must be one of the Pdo\\Sqlite::EXPLAIN_MODE_* constants",
            ))));
        }
        // SAFETY: the statement is prepared.
        let explain_code =
            unsafe { ffi::sqlite3_stmt_explain(self.statement_pointer, explain_mode as c_int) };
        Some(Ok(explain_code == ffi::SQLITE_OK))
    }

    fn get_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        attribute_id: i64,
    ) -> Option<Result<Option<PhpValue>, PdoFailure>> {
        let statement_pointer = self.statement_pointer;
        // SAFETY: the statement is prepared.
        Some(Ok(unsafe {
            match attribute_id {
                ATTR_READONLY_STATEMENT => Some(PhpValue::Bool(
                    ffi::sqlite3_stmt_readonly(statement_pointer) != 0,
                )),
                ATTR_BUSY_STATEMENT => Some(PhpValue::Bool(
                    ffi::sqlite3_stmt_busy(statement_pointer) != 0,
                )),
                ATTR_EXPLAIN_STATEMENT => Some(PhpValue::Int(i64::from(
                    ffi::sqlite3_stmt_isexplain(statement_pointer),
                ))),
                _ => None,
            }
        }))
    }

    fn read_column_meta(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Option<Result<PhpArray, PdoFailure>> {
        let statement_pointer = self.statement_pointer;
        if !statement_core.is_executed {
            return Some(Err(PdoFailure::Quiet));
        }
        // SAFETY: the statement is prepared.
        if column_number >= i64::from(unsafe { ffi::sqlite3_column_count(statement_pointer) }) {
            return Some(Err(self.sqlite_database.record_error()));
        }
        let column_index = column_number as c_int;
        let mut column_meta = PhpArray::create_empty();
        let mut flag_items = PhpArray::create_empty();
        let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
            column_meta.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
        };
        // SAFETY: the column exists.
        match unsafe { ffi::sqlite3_column_type(statement_pointer, column_index) } {
            ffi::SQLITE_NULL => {
                set_entry("native_type", PhpValue::from("null"));
                set_entry("pdo_type", PhpValue::Int(PARAM_NULL));
            }
            ffi::SQLITE_FLOAT => {
                set_entry("native_type", PhpValue::from("double"));
                set_entry("pdo_type", PhpValue::Int(crate::pdo_driver::PARAM_STR));
            }
            ffi::SQLITE_BLOB => {
                let _ = flag_items.push_value(PhpValue::from("blob"));
                set_entry("native_type", PhpValue::from("string"));
                set_entry("pdo_type", PhpValue::Int(crate::pdo_driver::PARAM_STR));
            }
            ffi::SQLITE_TEXT => {
                set_entry("native_type", PhpValue::from("string"));
                set_entry("pdo_type", PhpValue::Int(crate::pdo_driver::PARAM_STR));
            }
            ffi::SQLITE_INTEGER => {
                set_entry("native_type", PhpValue::from("integer"));
                set_entry("pdo_type", PhpValue::Int(PARAM_INT));
            }
            _ => {}
        }
        // SAFETY: the column exists.
        if let Some(declared_type) =
            read_c_bytes(unsafe { ffi::sqlite3_column_decltype(statement_pointer, column_index) })
        {
            set_entry(
                "sqlite:decl_type",
                PhpValue::String(PhpString::from(declared_type)),
            );
        }
        // SAFETY: the column exists.
        if let Some(table_name) =
            read_c_bytes(unsafe { ffi::sqlite3_column_table_name(statement_pointer, column_index) })
        {
            set_entry("table", PhpValue::String(PhpString::from(table_name)));
        }
        set_entry("flags", PhpValue::Array(flag_items));
        Some(Ok(column_meta))
    }

    fn close_cursor(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
    ) -> Option<Result<(), PdoFailure>> {
        self.reset_statement();
        Some(Ok(()))
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The SQLite database of the `Pdo\Sqlite` object a method runs on.
fn read_this_database(
    native_context: &mut dyn NativeContext,
) -> Result<Rc<SqliteDatabase>, NativeError> {
    let (_, connection) = pdo_handle::read_this_connection(native_context)?;
    connection
        .as_any()
        .downcast_ref::<SqliteConnection>()
        .map(|sqlite_connection| sqlite_connection.sqlite_database.clone())
        .ok_or_else(|| NativeError::create_throw("Error", "Pdo\\Sqlite object is uninitialized"))
}

/// The PHP value of an SQLite function argument.
///
/// # Safety
///
/// `function_value` is a valid argument of the running call.
unsafe fn read_function_argument(function_value: *mut ffi::sqlite3_value) -> PhpValue {
    // SAFETY: as the caller promises.
    unsafe {
        match ffi::sqlite3_value_type(function_value) {
            ffi::SQLITE_INTEGER => PhpValue::Int(ffi::sqlite3_value_int64(function_value)),
            ffi::SQLITE_FLOAT => PhpValue::Float(ffi::sqlite3_value_double(function_value)),
            ffi::SQLITE_NULL => PhpValue::Null,
            _ => {
                let text_pointer = ffi::sqlite3_value_text(function_value);
                let byte_count = ffi::sqlite3_value_bytes(function_value);
                let value_bytes = if text_pointer.is_null() || byte_count <= 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(text_pointer, byte_count as usize).to_vec()
                };
                PhpValue::String(PhpString::from(value_bytes))
            }
        }
    }
}

/// Gives SQLite a callback's return value (php-src's `do_callback()`
/// for a scalar function or an aggregate's end).
///
/// # Safety
///
/// `function_context` is the running call's context.
unsafe fn set_function_result(
    native_context: &mut dyn NativeContext,
    function_context: *mut ffi::sqlite3_context,
    return_value: &PhpValue,
) -> Result<(), NativeError> {
    // SAFETY: as the caller promises; SQLite copies the text.
    unsafe {
        match return_value.resolve_reference() {
            PhpValue::Int(int_value) => ffi::sqlite3_result_int64(function_context, int_value),
            PhpValue::Null => ffi::sqlite3_result_null(function_context),
            PhpValue::Float(float_value) => {
                ffi::sqlite3_result_double(function_context, float_value)
            }
            other_value => {
                let text_value = native_context.convert_to_string(&other_value)?;
                let text_bytes = text_value.get_byte_slice();
                ffi::sqlite3_result_text64(
                    function_context,
                    text_bytes.as_ptr().cast(),
                    text_bytes.len() as u64,
                    ffi::SQLITE_TRANSIENT,
                    ffi::SQLITE_UTF8 as u8,
                );
            }
        }
    }
    Ok(())
}

/// Reports a callback that didn't run (or threw) to SQLite.
///
/// # Safety
///
/// `function_context` is the running call's context.
unsafe fn set_failed_result(function_context: *mut ffi::sqlite3_context) {
    // SAFETY: as the caller promises.
    unsafe {
        ffi::sqlite3_result_error(function_context, c"failed to invoke callback".as_ptr(), 0);
    }
}

/// The arguments SQLite passes, as PHP values.
///
/// # Safety
///
/// `argument_pointer` holds `argument_count` valid values.
unsafe fn collect_function_arguments(
    argument_count: c_int,
    argument_pointer: *mut *mut ffi::sqlite3_value,
) -> Vec<PhpValue> {
    (0..argument_count.max(0) as usize)
        // SAFETY: as the caller promises.
        .map(|argument_index| unsafe {
            read_function_argument(*argument_pointer.add(argument_index))
        })
        .collect()
}

/// `xFunc` of a user function (php-src's `php_sqlite3_func_callback`).
unsafe extern "C" fn call_scalar_function(
    function_context: *mut ffi::sqlite3_context,
    argument_count: c_int,
    argument_pointer: *mut *mut ffi::sqlite3_value,
) {
    // SAFETY: the user data is the `FunctionEntry` the connection keeps.
    let function_entry =
        unsafe { &*(ffi::sqlite3_user_data(function_context) as *const FunctionEntry) };
    // SAFETY: SQLite passes valid arguments.
    let argument_items = unsafe { collect_function_arguments(argument_count, argument_pointer) };
    let callable_value = function_entry.function_callable.borrow().clone();
    let is_done = run_in_callback(|native_context| {
        let Some(callable_value) = callable_value else {
            return Ok(false);
        };
        let return_value = native_context.call_value(&callable_value, argument_items)?;
        // SAFETY: the context is the running call's.
        unsafe { set_function_result(native_context, function_context, &return_value)? };
        Ok(true)
    });
    if is_done != Some(true) {
        // SAFETY: as above.
        unsafe { set_failed_result(function_context) };
    }
}

/// The aggregate state of a call, made the first time.
///
/// # Safety
///
/// `function_context` is an aggregate call's context.
unsafe fn read_aggregate_state(
    function_context: *mut ffi::sqlite3_context,
) -> Option<*mut AggregateState> {
    // SAFETY: SQLite gives zeroed memory of the size asked, the same for
    // every call of one aggregate.
    unsafe {
        let slot_pointer = ffi::sqlite3_aggregate_context(
            function_context,
            std::mem::size_of::<*mut AggregateState>() as c_int,
        ) as *mut *mut AggregateState;
        if slot_pointer.is_null() {
            return None;
        }
        if (*slot_pointer).is_null() {
            *slot_pointer = Box::into_raw(Box::new(AggregateState {
                context_reference: PhpReference::create_reference(PhpValue::Null),
                row_number: 0,
            }));
        }
        Some(*slot_pointer)
    }
}

/// `xStep` of an aggregate (php-src's `php_sqlite3_func_step_callback`).
unsafe extern "C" fn call_aggregate_step(
    function_context: *mut ffi::sqlite3_context,
    argument_count: c_int,
    argument_pointer: *mut *mut ffi::sqlite3_value,
) {
    // SAFETY: the user data is the `FunctionEntry` the connection keeps.
    let function_entry =
        unsafe { &*(ffi::sqlite3_user_data(function_context) as *const FunctionEntry) };
    // SAFETY: an aggregate call's context.
    let Some(state_pointer) = (unsafe { read_aggregate_state(function_context) }) else {
        return;
    };
    // SAFETY: the state lives until the aggregate's end.
    let aggregate_state = unsafe { &mut *state_pointer };
    aggregate_state.row_number += 1;
    let mut argument_items = vec![
        PhpValue::Reference(aggregate_state.context_reference.clone()),
        PhpValue::Int(aggregate_state.row_number),
    ];
    // SAFETY: SQLite passes valid arguments.
    argument_items.extend(unsafe { collect_function_arguments(argument_count, argument_pointer) });
    let callable_value = function_entry.step_callable.borrow().clone();
    let context_reference = aggregate_state.context_reference.clone();
    let is_done = run_in_callback(|native_context| {
        let Some(callable_value) = callable_value else {
            return Ok(false);
        };
        let return_value = native_context.call_value(&callable_value, argument_items)?;
        context_reference.set_value(return_value);
        Ok(true)
    });
    if is_done != Some(true) {
        // SAFETY: the running call's context.
        unsafe { set_failed_result(function_context) };
    }
}

/// `xFinal` of an aggregate (php-src's `php_sqlite3_func_final_callback`).
unsafe extern "C" fn call_aggregate_final(function_context: *mut ffi::sqlite3_context) {
    // SAFETY: the user data is the `FunctionEntry` the connection keeps.
    let function_entry =
        unsafe { &*(ffi::sqlite3_user_data(function_context) as *const FunctionEntry) };
    // SAFETY: an aggregate call's context.
    let Some(state_pointer) = (unsafe { read_aggregate_state(function_context) }) else {
        return;
    };
    // SAFETY: made by `read_aggregate_state`, freed only here.
    let mut aggregate_state = unsafe { Box::from_raw(state_pointer) };
    aggregate_state.row_number += 1;
    let argument_items = vec![
        PhpValue::Reference(aggregate_state.context_reference.clone()),
        PhpValue::Int(aggregate_state.row_number),
    ];
    let callable_value = function_entry.final_callable.borrow().clone();
    let is_done = run_in_callback(|native_context| {
        let Some(callable_value) = callable_value else {
            return Ok(false);
        };
        let return_value = native_context.call_value(&callable_value, argument_items)?;
        // SAFETY: the running call's context.
        unsafe { set_function_result(native_context, function_context, &return_value)? };
        Ok(true)
    });
    if is_done != Some(true) {
        // SAFETY: as above.
        unsafe { set_failed_result(function_context) };
    }
}

/// A collation's comparison (php-src's `php_sqlite_collation_callback`).
unsafe extern "C" fn call_collation(
    collation_pointer: *mut c_void,
    first_length: c_int,
    first_pointer: *const c_void,
    second_length: c_int,
    second_pointer: *const c_void,
) -> c_int {
    // SAFETY: the user data is the `CollationEntry` the connection keeps.
    let collation_entry = unsafe { &*(collation_pointer as *const CollationEntry) };
    let read_bytes = |text_pointer: *const c_void, text_length: c_int| {
        if text_pointer.is_null() || text_length <= 0 {
            return Vec::new();
        }
        // SAFETY: SQLite passes the strings' lengths.
        unsafe { std::slice::from_raw_parts(text_pointer as *const u8, text_length as usize) }
            .to_vec()
    };
    let argument_items = vec![
        PhpValue::String(PhpString::from(read_bytes(first_pointer, first_length))),
        PhpValue::String(PhpString::from(read_bytes(second_pointer, second_length))),
    ];
    let callable_value = collation_entry.compare_callable.borrow().clone();
    run_in_callback(|native_context| {
        let Some(callable_value) = callable_value else {
            return Ok(0);
        };
        let return_value = native_context.call_value(&callable_value, argument_items)?;
        match return_value.resolve_reference() {
            PhpValue::Int(compare_result) => Ok(compare_result.signum() as c_int),
            other_value => Err(NativeError::create_type_error(format!(
                "{}(): Return value of the collation callback must be of type int, {} returned",
                native_context.get_function_name(),
                describe_value_name(&other_value)
            ))),
        }
    })
    .unwrap_or(-1)
}

/// The authorizer (php-src's `authorizer()`): calls the user's callback,
/// if any.
unsafe extern "C" fn call_authorizer(
    database_pointer: *mut c_void,
    access_type: c_int,
    first_argument: *const c_char,
    second_argument: *const c_char,
    third_argument: *const c_char,
    fourth_argument: *const c_char,
) -> c_int {
    // SAFETY: the authorizer's data is the open database.
    let sqlite_database = unsafe { &*(database_pointer as *const SqliteDatabase) };
    let Some(authorizer_callable) = sqlite_database.authorizer_callable.borrow().clone() else {
        return ffi::SQLITE_OK;
    };
    let read_argument = |text_pointer: *const c_char| match read_c_bytes(text_pointer) {
        Some(text_bytes) => PhpValue::String(PhpString::from(text_bytes)),
        None => PhpValue::Null,
    };
    let argument_items = vec![
        PhpValue::Int(i64::from(access_type)),
        read_argument(first_argument),
        read_argument(second_argument),
        read_argument(third_argument),
        read_argument(fourth_argument),
    ];
    run_in_callback(|native_context| {
        let return_value = native_context.call_value(&authorizer_callable, argument_items)?;
        let function_name = native_context.get_function_name();
        match return_value.resolve_reference() {
            PhpValue::Int(authorizer_result)
                if [ffi::SQLITE_OK, ffi::SQLITE_IGNORE, ffi::SQLITE_DENY]
                    .contains(&(authorizer_result as c_int))
                    && authorizer_result == i64::from(authorizer_result as c_int) =>
            {
                Ok(authorizer_result as c_int)
            }
            PhpValue::Int(_) => Err(NativeError::create_value_error(format!(
                "{function_name}(): Return value of the authorizer callback must be one of Pdo\\Sqlite::OK, Pdo\\Sqlite::DENY, or Pdo\\Sqlite::IGNORE"
            ))),
            other_value => Err(NativeError::create_type_error(format!(
                "{function_name}(): Return value of the authorizer callback must be of type int, {} returned",
                describe_value_name(&other_value)
            ))),
        }
    })
    .unwrap_or(ffi::SQLITE_DENY)
}

/// `Pdo\Sqlite::createFunction()`.
fn run_create_function(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_name = native_context.read_string_argument(0);
    let function_callable = native_context.read_argument(1).resolve_reference();
    let argument_count = native_context.read_optional_int_argument(2).unwrap_or(-1);
    let function_flags = native_context.read_optional_int_argument(3).unwrap_or(0);
    let sqlite_database = read_this_database(native_context)?;
    let function_entry = Box::new(FunctionEntry {
        function_callable: RefCell::new(Some(function_callable)),
        step_callable: RefCell::new(None),
        final_callable: RefCell::new(None),
    });
    let name_text = create_c_string(function_name.get_byte_slice());
    // SAFETY: the entry is kept (boxed) as long as the connection.
    let create_code = unsafe {
        ffi::sqlite3_create_function_v2(
            sqlite_database.database_pointer,
            name_text.as_ptr(),
            argument_count as c_int,
            function_flags as c_int | ffi::SQLITE_UTF8,
            &*function_entry as *const FunctionEntry as *mut c_void,
            Some(call_scalar_function),
            None,
            None,
            None,
        )
    };
    if create_code != ffi::SQLITE_OK {
        return Ok(PhpValue::Bool(false));
    }
    sqlite_database
        .function_items
        .borrow_mut()
        .push(function_entry);
    Ok(PhpValue::Bool(true))
}

/// `Pdo\Sqlite::createAggregate()`.
fn run_create_aggregate(native_context: &mut dyn NativeContext) -> NativeResult {
    let function_name = native_context.read_string_argument(0);
    let step_callable = native_context.read_argument(1).resolve_reference();
    let final_callable = native_context.read_argument(2).resolve_reference();
    let argument_count = native_context.read_optional_int_argument(3).unwrap_or(-1);
    let sqlite_database = read_this_database(native_context)?;
    let function_entry = Box::new(FunctionEntry {
        function_callable: RefCell::new(None),
        step_callable: RefCell::new(Some(step_callable)),
        final_callable: RefCell::new(Some(final_callable)),
    });
    let name_text = create_c_string(function_name.get_byte_slice());
    // SAFETY: the entry is kept (boxed) as long as the connection.
    let create_code = unsafe {
        ffi::sqlite3_create_function_v2(
            sqlite_database.database_pointer,
            name_text.as_ptr(),
            argument_count as c_int,
            ffi::SQLITE_UTF8,
            &*function_entry as *const FunctionEntry as *mut c_void,
            None,
            Some(call_aggregate_step),
            Some(call_aggregate_final),
            None,
        )
    };
    if create_code != ffi::SQLITE_OK {
        return Ok(PhpValue::Bool(false));
    }
    sqlite_database
        .function_items
        .borrow_mut()
        .push(function_entry);
    Ok(PhpValue::Bool(true))
}

/// `Pdo\Sqlite::createCollation()`.
fn run_create_collation(native_context: &mut dyn NativeContext) -> NativeResult {
    let collation_name = native_context.read_string_argument(0);
    let compare_callable = native_context.read_argument(1).resolve_reference();
    let sqlite_database = read_this_database(native_context)?;
    let collation_entry = Box::new(CollationEntry {
        compare_callable: RefCell::new(Some(compare_callable)),
    });
    let name_text = create_c_string(collation_name.get_byte_slice());
    // SAFETY: the entry is kept (boxed) as long as the connection.
    let create_code = unsafe {
        ffi::sqlite3_create_collation_v2(
            sqlite_database.database_pointer,
            name_text.as_ptr(),
            ffi::SQLITE_UTF8,
            &*collation_entry as *const CollationEntry as *mut c_void,
            Some(call_collation),
            None,
        )
    };
    if create_code != ffi::SQLITE_OK {
        return Ok(PhpValue::Bool(false));
    }
    sqlite_database
        .collation_items
        .borrow_mut()
        .push(collation_entry);
    Ok(PhpValue::Bool(true))
}

/// `Pdo\Sqlite::loadExtension()`: the bundled SQLite is built without
/// extension loading (a static binary has no `dlopen()`), so loading
/// fails as SQLite's own refusal does.
fn run_load_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = native_context.read_string_argument(0);
    if extension_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "name",
            "must not be empty",
        ));
    }
    read_this_database(native_context)?;
    let extension_path = std::path::Path::new(std::ffi::OsStr::new(&*String::from_utf8_lossy(
        extension_name.get_byte_slice(),
    )))
    .to_path_buf();
    let error_text = if std::fs::canonicalize(&extension_path).is_err() {
        extension_name.convert_to_lossy_text()
    } else {
        "not authorized".to_string()
    };
    Err(pdo_handle::create_simple_exception(
        native_context,
        &format!("Unable to load extension \"{error_text}\""),
    ))
}

/// `Pdo\Sqlite::setAuthorizer()`.
fn run_set_authorizer(native_context: &mut dyn NativeContext) -> NativeResult {
    let authorizer_callable = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Null => None,
        callable_value => Some(callable_value),
    };
    let sqlite_database = read_this_database(native_context)?;
    *sqlite_database.authorizer_callable.borrow_mut() = authorizer_callable;
    Ok(PhpValue::Null)
}

/// `Pdo\Sqlite::openBlob()`: a stream over a BLOB (php-src's
/// `php_stream_pdosqlite3_ops`).
fn run_open_blob(native_context: &mut dyn NativeContext) -> NativeResult {
    let table_name = native_context.read_string_argument(0);
    let column_name = native_context.read_string_argument(1);
    let row_id = native_context.read_int_argument(2);
    let database_name = native_context
        .read_optional_string_argument(3)
        .unwrap_or_else(|| PhpString::from("main"));
    let open_flags = native_context
        .read_optional_int_argument(4)
        .unwrap_or(i64::from(ffi::SQLITE_OPEN_READONLY));
    for (argument_number, parameter_name, argument_value) in [
        (1, "table", &table_name),
        (2, "column", &column_name),
        (4, "dbname", &database_name),
    ] {
        if argument_value.get_byte_slice().contains(&0) {
            return Err(native_context.create_argument_error(
                "ValueError",
                argument_number,
                parameter_name,
                "must not contain any null bytes",
            ));
        }
    }
    let sqlite_database = read_this_database(native_context)?;
    let is_writable = open_flags & i64::from(ffi::SQLITE_OPEN_READWRITE) != 0;
    let table_text = create_c_string(table_name.get_byte_slice());
    let column_text = create_c_string(column_name.get_byte_slice());
    let database_text = create_c_string(database_name.get_byte_slice());
    let mut blob_pointer: *mut ffi::sqlite3_blob = std::ptr::null_mut();
    // SAFETY: the handle is open and the names are NUL-terminated.
    let open_code = unsafe {
        ffi::sqlite3_blob_open(
            sqlite_database.database_pointer,
            database_text.as_ptr(),
            table_text.as_ptr(),
            column_text.as_ptr(),
            row_id,
            c_int::from(is_writable),
            &mut blob_pointer,
        )
    };
    if open_code != ffi::SQLITE_OK {
        // SAFETY: as above.
        let error_message =
            read_c_bytes(unsafe { ffi::sqlite3_errmsg(sqlite_database.database_pointer) })
                .unwrap_or_default();
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Warning,
            format!(
                "Unable to open blob: {}",
                String::from_utf8_lossy(&error_message)
            ),
        );
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: the BLOB is open.
    let blob_size = unsafe { ffi::sqlite3_blob_bytes(blob_pointer) }.max(0) as usize;
    let blob_stream = BlobStream {
        _sqlite_database: sqlite_database,
        blob_pointer,
        blob_position: 0,
        blob_size,
        open_flags,
    };
    let stream_resource = register_native_stream(
        NativeStreamOpening {
            stream_backend: Box::new(blob_stream),
            stream_type: "PDOSQLite",
            is_unbuffered: false,
            opened_path: None,
        },
        if is_writable { b"r+b" } else { b"rb" },
    );
    Ok(PhpValue::Resource(stream_resource))
}

/// php-src's `php_stream_pdosqlite3_data`.
struct BlobStream {
    /// Keeps the database open while the stream is.
    _sqlite_database: Rc<SqliteDatabase>,
    blob_pointer: *mut ffi::sqlite3_blob,
    blob_position: usize,
    blob_size: usize,
    open_flags: i64,
}

impl NativeStreamBackend for BlobStream {
    fn read_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
    ) -> (Option<usize>, bool) {
        let mut read_count = read_buffer.len();
        let mut is_at_end = false;
        if self.blob_position + read_count >= self.blob_size {
            read_count = self.blob_size - self.blob_position;
            is_at_end = true;
        }
        if read_count > 0 {
            // SAFETY: the BLOB is open; the range is inside it and the
            // buffer.
            let read_code = unsafe {
                ffi::sqlite3_blob_read(
                    self.blob_pointer,
                    read_buffer.as_mut_ptr().cast(),
                    read_count as c_int,
                    self.blob_position as c_int,
                )
            };
            if read_code != ffi::SQLITE_OK {
                return (None, is_at_end);
            }
            self.blob_position += read_count;
        }
        (Some(read_count), is_at_end)
    }

    fn write_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize> {
        if self.open_flags & i64::from(ffi::SQLITE_OPEN_READONLY) != 0 {
            native_context.report_warning("Can't write to blob stream: is open as read only");
            return None;
        }
        if self.blob_position + written_bytes.len() > self.blob_size {
            native_context.report_warning("It is not possible to increase the size of a BLOB");
            return None;
        }
        // SAFETY: the BLOB is open; the range is inside it.
        let write_code = unsafe {
            ffi::sqlite3_blob_write(
                self.blob_pointer,
                written_bytes.as_ptr().cast(),
                written_bytes.len() as c_int,
                self.blob_position as c_int,
            )
        };
        if write_code != ffi::SQLITE_OK {
            return None;
        }
        self.blob_position = (self.blob_position + written_bytes.len()).min(self.blob_size);
        Some(written_bytes.len())
    }

    fn seek_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64> {
        let blob_size = self.blob_size as i64;
        let current_position = self.blob_position as i64;
        let (target_position, fallback_position) = match seek_whence {
            1 => (
                current_position.checked_add(seek_offset),
                if seek_offset < 0 { 0 } else { blob_size },
            ),
            0 => (Some(seek_offset), blob_size),
            2 => (
                blob_size.checked_add(seek_offset),
                if seek_offset > 0 { blob_size } else { 0 },
            ),
            _ => return None,
        };
        match target_position {
            Some(target_position)
                if (0..=blob_size).contains(&target_position)
                    && !(seek_whence == 0 && seek_offset < 0) =>
            {
                self.blob_position = target_position as usize;
                Some(target_position)
            }
            _ => {
                self.blob_position = fallback_position as usize;
                None
            }
        }
    }

    fn flush_native(&mut self, _native_context: &mut dyn NativeContext) -> bool {
        true
    }

    fn close_native(&mut self, _native_context: &mut dyn NativeContext) {
        if !self.blob_pointer.is_null() {
            // SAFETY: the BLOB is open and closed once.
            unsafe { ffi::sqlite3_blob_close(self.blob_pointer) };
            self.blob_pointer = std::ptr::null_mut();
        }
    }
}

impl Drop for BlobStream {
    fn drop(&mut self) {
        if !self.blob_pointer.is_null() {
            // SAFETY: the BLOB is open and closed once.
            unsafe { ffi::sqlite3_blob_close(self.blob_pointer) };
        }
    }
}
