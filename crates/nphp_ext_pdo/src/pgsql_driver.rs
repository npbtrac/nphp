//! The `pdo_pgsql` driver and the `Pdo\Pgsql` class, ported from
//! php-src's `ext/pdo_pgsql` (`pgsql_driver.c`, `pgsql_statement.c`,
//! `pdo_pgsql.c`) on the bundled libpq (`nphp_libpq_sys`).
//!
//! libpq calls the notice processor while a query runs; the notices wait
//! in a queue and go to the `Pdo\Pgsql::setNoticeCallback()` callable as
//! soon as the libpq call returns, before anything else happens in PHP.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;
use std::rc::{Rc, Weak};

use nphp_ext_api::php_stream::{
    NativeStreamBackend, NativeStreamOpening, PhpStream, StreamOpenFlag, close_stream_resource,
    open_stream, register_native_stream,
};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, PhpArray, PhpString, PhpValue, ResourceHandle,
};
use nphp_libpq_sys as ffi;

use crate::pdo_driver::{
    ATTR_CLIENT_VERSION, ATTR_CONNECTION_STATUS, ATTR_CURSOR, ATTR_EMULATE_PREPARES, ATTR_PREFETCH,
    ATTR_SERVER_INFO, ATTR_SERVER_VERSION, ATTR_TIMEOUT, BoundParam, CASE_NATURAL, CURSOR_FWDONLY,
    CURSOR_SCROLL, ColumnInfo, ConnectRequest, ConnectionSetting, ERRMODE_EXCEPTION, HandleView,
    PARAM_BOOL, PARAM_FLAG_MASK, PARAM_INT, PARAM_LOB, PARAM_NULL, PARAM_STR, PLACEHOLDER_NAMED,
    PLACEHOLDER_NONE, ParamEvent, PdoConnection, PdoDriverEntry, PdoFailure, PdoStatementDriver,
    ScannerKind, StatementCore, read_bool_param, read_long_param, read_option_int,
};
use crate::pdo_handle::{self, SharedHandle};
use crate::sql_parser::{
    self, ParamMapItems, ParamMapKey, ParseFailure, ParseOutcome, ParseRequest,
};

/// The `pdo_pgsql` extension.
pub static PDO_PGSQL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "pdo_pgsql",
    extension_version: "8.5.13",
    stub_source: include_str!("pdo_pgsql.stub.php"),
    function_items: &[],
    method_items: PGSQL_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The driver (php-src's `pdo_pgsql_driver`).
pub static PGSQL_DRIVER_ENTRY: PdoDriverEntry = PdoDriverEntry {
    driver_name: "pgsql",
    specific_class_name: "Pdo\\Pgsql",
    open_connection: open_pgsql_connection,
    legacy_method_module: Some(&PGSQL_LEGACY_MODULE),
};

/// The methods pdo_pgsql adds to the PDO objects it connects
/// (`PDO_PGSql_Ext`), deprecated in PHP 8.5.
static PGSQL_LEGACY_MODULE: ExtensionModule = ExtensionModule {
    extension_name: "pdo_pgsql",
    extension_version: "8.5.13",
    stub_source: include_str!("pgsql_legacy.stub.php"),
    function_items: &[],
    method_items: &[
        ("PDO", "pgsqlCopyFromArray", run_copy_from_array),
        ("PDO", "pgsqlCopyFromFile", run_copy_from_file),
        ("PDO", "pgsqlCopyToArray", run_copy_to_array),
        ("PDO", "pgsqlCopyToFile", run_copy_to_file),
        ("PDO", "pgsqlGetNotify", run_get_notify),
        ("PDO", "pgsqlGetPid", run_get_pid),
        ("PDO", "pgsqlLOBCreate", run_lob_create),
        ("PDO", "pgsqlLOBOpen", run_lob_open),
        ("PDO", "pgsqlLOBUnlink", run_lob_unlink),
    ],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The version of the bundled libpq as php-src's `pdo_libpq_version()`
/// writes it (`18.6`).
pub fn read_library_version() -> String {
    // SAFETY: PQlibVersion() only returns a constant.
    let version_number = unsafe { ffi::PQlibVersion() };
    let major_version = version_number / 10000;
    if major_version >= 10 {
        format!("{major_version}.{}", version_number % 10000)
    } else {
        format!(
            "{major_version}.{}.{}",
            version_number / 100 % 100,
            version_number % 100
        )
    }
}

/// `Pdo\Pgsql`'s attributes (php-src's `PDO_PGSQL_ATTR_*`).
const ATTR_DISABLE_PREPARES: i64 = 1000;
const ATTR_RESULT_MEMORY_SIZE: i64 = 1001;

/// php-src's `PHP_PDO_PGSQL_CONNECTION_FAILURE_SQLSTATE`.
const CONNECTION_FAILURE_SQLSTATE: &str = "08006";

/// The type OIDs php-src's `pgsql_statement.c` knows.
const BOOL_OID: ffi::Oid = 16;
const BYTEA_OID: ffi::Oid = 17;
const INT8_OID: ffi::Oid = 20;
const INT2_OID: ffi::Oid = 21;
const INT4_OID: ffi::Oid = 23;
const TEXT_OID: ffi::Oid = 25;
const OID_OID: ffi::Oid = 26;
const FLOAT4_OID: ffi::Oid = 700;
const FLOAT8_OID: ffi::Oid = 701;
const VARCHAR_OID: ffi::Oid = 1043;
const DATE_OID: ffi::Oid = 1082;
const TIMESTAMP_OID: ffi::Oid = 1114;

/// php-src's `pdo_fetch_orientation`.
const FETCH_ORI_NEXT: i64 = 0;
const FETCH_ORI_PRIOR: i64 = 1;
const FETCH_ORI_FIRST: i64 = 2;
const FETCH_ORI_LAST: i64 = 3;
const FETCH_ORI_ABS: i64 = 4;
const FETCH_ORI_REL: i64 = 5;

/// `PDO::FETCH_*` for `Pdo\Pgsql::getNotify()`.
const FETCH_USE_DEFAULT: i64 = 0;
const FETCH_ASSOC: i64 = 2;
const FETCH_NUM: i64 = 3;
const FETCH_BOTH: i64 = 4;

/// `PDO::PARAM_INPUT_OUTPUT`.
const PARAM_INPUT_OUTPUT: i64 = 0x8000_0000;

/// The parameter events pdo_pgsql skips (`skip_param_evt`).
const SKIPPED_PARAM_EVENTS: u8 = (1 << ParamEvent::ExecPost as u8)
    | (1 << ParamEvent::FetchPre as u8)
    | (1 << ParamEvent::FetchPost as u8);

/// How [`PgsqlStatementState::finish_statement`] ends a statement
/// (php-src's `FIN_*`).
const FINISH_CLOSE: u8 = 0x2;
const FINISH_ABORT: u8 = 0x4;

const PGSQL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("Pdo\\Pgsql", "copyFromArray", run_copy_from_array),
    ("Pdo\\Pgsql", "copyFromFile", run_copy_from_file),
    ("Pdo\\Pgsql", "copyToArray", run_copy_to_array),
    ("Pdo\\Pgsql", "copyToFile", run_copy_to_file),
    ("Pdo\\Pgsql", "escapeIdentifier", run_escape_identifier),
    ("Pdo\\Pgsql", "getNotify", run_get_notify),
    ("Pdo\\Pgsql", "getPid", run_get_pid),
    ("Pdo\\Pgsql", "lobCreate", run_lob_create),
    ("Pdo\\Pgsql", "lobOpen", run_lob_open),
    ("Pdo\\Pgsql", "lobUnlink", run_lob_unlink),
    ("Pdo\\Pgsql", "setNoticeCallback", run_set_notice_callback),
];

/// php-src's `pdo_pgsql_error_info`: the handle's last error, shared by
/// its statements.
#[derive(Default, Clone)]
struct ErrorInfo {
    /// `errcode`: libpq's `ExecStatusType` (0 for none).
    error_code: i64,
    error_message: Option<Vec<u8>>,
}

/// A large object stream the connection opened, closed with the
/// transaction (php-src's `lob_streams`).
struct LobStreamEntry {
    stream_token: u64,
    stream_resource: nphp_ext_api::nphp_runtime::php_resource::WeakResourceHandle,
    object_id: ffi::Oid,
}

/// The connection and pdo_pgsql's handle data (php-src's
/// `pdo_pgsql_db_handle`), shared by the connection, its statements and
/// its large object streams. Dropping it closes the connection.
struct PgsqlLink {
    connection_pointer: *mut ffi::PGconn,
    /// `einfo`.
    error_info: RefCell<ErrorInfo>,
    /// `stmt_counter`, for statement and cursor names.
    statement_counter: Cell<u32>,
    is_emulated: Cell<bool>,
    is_prepare_disabled: Cell<bool>,
    /// `default_fetching_laziness`.
    is_lazy_default: Cell<bool>,
    /// `running_stmt`: the statement whose unbuffered rows are on the
    /// connection.
    running_statement: RefCell<Option<Weak<PgsqlStatementState>>>,
    notice_callback: RefCell<Option<PhpValue>>,
    /// The notices libpq passed to the notice processor, not yet given to
    /// the callback (boxed: libpq keeps its address).
    notice_queue: Box<RefCell<Vec<Vec<u8>>>>,
    lob_stream_items: RefCell<Vec<LobStreamEntry>>,
    next_stream_token: Cell<u64>,
}

impl Drop for PgsqlLink {
    fn drop(&mut self) {
        if !self.connection_pointer.is_null() {
            // SAFETY: the connection is open and finished once.
            unsafe { ffi::PQfinish(self.connection_pointer) };
            self.connection_pointer = ptr::null_mut();
        }
    }
}

impl PgsqlLink {
    /// php-src's `_pdo_pgsql_error()`: keeps the error (`message`, or
    /// libpq's own trimmed) and gives the SQLSTATE PDO reports.
    fn record_error(
        &self,
        error_code: i64,
        sql_state: Option<&[u8]>,
        error_message: Option<&[u8]>,
    ) -> PdoFailure {
        let mut error_info = self.error_info.borrow_mut();
        error_info.error_code = error_code;
        error_info.error_message = match error_message {
            Some(error_message) => Some(error_message.to_vec()),
            // SAFETY: the connection is open; libpq's message is a
            // NUL-terminated string.
            None => read_c_bytes(unsafe { ffi::PQerrorMessage(self.connection_pointer) })
                .map(|libpq_message| trim_error_message(&libpq_message)),
        };
        PdoFailure::SqlState(match sql_state {
            Some(sql_state) if sql_state.len() < 6 => {
                String::from_utf8_lossy(sql_state).into_owned()
            }
            _ => "HY000".to_string(),
        })
    }

    /// The error of a result: its status as the code and its SQLSTATE
    /// (`pdo_pgsql_error(dbh, status, pdo_pgsql_sqlstate(res))`).
    fn record_result_error(&self, result_pointer: *const ffi::PGresult) -> PdoFailure {
        // SAFETY: libpq takes a null result.
        let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
        let sql_state = read_sql_state(result_pointer);
        self.record_error(i64::from(result_status), sql_state.as_deref(), None)
    }

    /// php-src's `pgsql_handle_in_transaction()`.
    fn is_in_transaction(&self) -> bool {
        // SAFETY: the connection is open.
        unsafe { ffi::PQtransactionStatus(self.connection_pointer) > ffi::PQTRANS_IDLE }
    }

    /// `PQexec()` of bytes (cut at a NUL, as C reads them).
    fn execute_query(&self, query_bytes: &[u8]) -> *mut ffi::PGresult {
        let query_text = create_c_string(query_bytes);
        // SAFETY: the connection is open and the query NUL-terminated.
        unsafe { ffi::PQexec(self.connection_pointer, query_text.as_ptr()) }
    }

    /// Gives the queued notices to the notice callback, in order.
    fn flush_notices(&self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        let notice_items = std::mem::take(&mut *self.notice_queue.borrow_mut());
        if notice_items.is_empty() {
            return Ok(());
        }
        for notice_message in notice_items {
            let notice_callback = self.notice_callback.borrow().clone();
            if let Some(notice_callback) = notice_callback {
                native_context.call_value(
                    &notice_callback,
                    vec![PhpValue::String(PhpString::from(notice_message))],
                )?;
            }
        }
        Ok(())
    }

    /// [`Self::flush_notices`] for a driver call.
    fn flush_driver_notices(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), PdoFailure> {
        self.flush_notices(native_context)
            .map_err(PdoFailure::Native)
    }

    /// php-src's `pdo_pgsql_transaction_cmd()`.
    fn run_transaction_command(&self, command_text: &[u8]) -> Result<(), PdoFailure> {
        let result_pointer = self.execute_query(command_text);
        // SAFETY: libpq takes a null result.
        let command_result =
            if unsafe { ffi::PQresultStatus(result_pointer) } != ffi::PGRES_COMMAND_OK {
                Err(self.record_result_error(result_pointer))
            } else {
                Ok(())
            };
        // SAFETY: the result is libpq's and cleared once.
        unsafe { ffi::PQclear(result_pointer) };
        command_result
    }

    /// php-src's `pdo_pgsql_close_lob_streams()`.
    fn close_lob_streams(&self, native_context: &mut dyn NativeContext) {
        let stream_resource_items: Vec<ResourceHandle> = self
            .lob_stream_items
            .borrow()
            .iter()
            .rev()
            .filter_map(|stream_entry| stream_entry.stream_resource.upgrade_handle())
            .collect();
        for stream_resource in stream_resource_items {
            if !stream_resource.is_closed() {
                close_stream_resource(native_context, &stream_resource);
            }
        }
    }

    /// The large object a stream resource of this connection reads, if it
    /// is one.
    fn find_lob_object_id(&self, stream_resource: &ResourceHandle) -> Option<ffi::Oid> {
        self.lob_stream_items
            .borrow()
            .iter()
            .find(|stream_entry| {
                stream_entry
                    .stream_resource
                    .upgrade_handle()
                    .is_some_and(|entry_resource| entry_resource.is_same_resource(stream_resource))
            })
            .map(|stream_entry| stream_entry.object_id)
    }

    /// The next `pdo_stmt_%08x` or `pdo_crsr_%08x` name.
    fn make_object_name(&self, name_prefix: &str) -> String {
        let next_counter = self.statement_counter.get().wrapping_add(1);
        self.statement_counter.set(next_counter);
        format!("{name_prefix}{next_counter:08x}")
    }
}

/// php-src's `_pdo_pgsql_notice()`: queues libpq's notice for the
/// callback.
///
/// # Safety
///
/// `queue_pointer` is the link's `notice_queue`, and `message_pointer` a
/// NUL-terminated string.
unsafe extern "C" fn queue_notice(queue_pointer: *mut c_void, message_pointer: *const c_char) {
    if queue_pointer.is_null() || message_pointer.is_null() {
        return;
    }
    // SAFETY: as the caller promises; the queue outlives the connection.
    let notice_queue = unsafe { &*(queue_pointer as *const RefCell<Vec<Vec<u8>>>) };
    // SAFETY: as above.
    let message_bytes = unsafe { CStr::from_ptr(message_pointer) }
        .to_bytes()
        .to_vec();
    if let Ok(mut queued_items) = notice_queue.try_borrow_mut() {
        queued_items.push(message_bytes);
    }
}

/// php-src's `_pdo_pgsql_trim_message()`: without the trailing line
/// breaks (and a `.` after one).
fn trim_error_message(error_message: &[u8]) -> Vec<u8> {
    if error_message.is_empty() {
        return Vec::new();
    }
    let mut last_index = error_message.len() - 1;
    if last_index > 1
        && matches!(error_message[last_index - 1], b'\r' | b'\n')
        && error_message[last_index] == b'.'
    {
        last_index -= 1;
    }
    while last_index > 0 && matches!(error_message[last_index], b'\r' | b'\n') {
        last_index -= 1;
    }
    error_message[..=last_index].to_vec()
}

/// The bytes of a C string, `None` for a null pointer.
fn read_c_bytes(text_pointer: *const c_char) -> Option<Vec<u8>> {
    if text_pointer.is_null() {
        return None;
    }
    // SAFETY: libpq's strings are NUL-terminated.
    Some(unsafe { CStr::from_ptr(text_pointer) }.to_bytes().to_vec())
}

/// `pdo_pgsql_sqlstate()`: a result's SQLSTATE.
fn read_sql_state(result_pointer: *const ffi::PGresult) -> Option<Vec<u8>> {
    if result_pointer.is_null() {
        return None;
    }
    // SAFETY: the result is libpq's.
    read_c_bytes(unsafe { ffi::PQresultErrorField(result_pointer, ffi::PG_DIAG_SQLSTATE) })
}

/// A C string of bytes, cut at the first NUL (C reads no further).
fn create_c_string(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

/// The bytes C's `%s` takes: up to the first NUL.
fn cut_at_nul(text_bytes: &[u8]) -> &[u8] {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    &text_bytes[..text_end]
}

/// C's `strtol(text, NULL, 10)` (`ZEND_ATOL`), saturating.
fn parse_c_long(number_text: &[u8]) -> i64 {
    let trimmed_start = number_text
        .iter()
        .position(|text_byte| !text_byte.is_ascii_whitespace())
        .unwrap_or(number_text.len());
    let number_text = &number_text[trimmed_start..];
    let (is_negative, digit_text) = match number_text.first() {
        Some(b'-') => (true, &number_text[1..]),
        Some(b'+') => (false, &number_text[1..]),
        _ => (false, number_text),
    };
    let mut number_value: i128 = 0;
    for digit_byte in digit_text
        .iter()
        .take_while(|text_byte| text_byte.is_ascii_digit())
    {
        number_value =
            (number_value * 10 + i128::from(digit_byte - b'0')).min(i128::from(u64::MAX));
    }
    if is_negative {
        number_value = -number_value;
    }
    number_value.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// C's `strtoul(text, NULL, 10)` cast to an `Oid`.
fn parse_object_id(number_text: &[u8]) -> ffi::Oid {
    let trimmed_start = number_text
        .iter()
        .position(|text_byte| !text_byte.is_ascii_whitespace())
        .unwrap_or(number_text.len());
    let number_text = &number_text[trimmed_start..];
    let (is_negative, digit_text) = match number_text.first() {
        Some(b'-') => (true, &number_text[1..]),
        Some(b'+') => (false, &number_text[1..]),
        _ => (false, number_text),
    };
    let mut number_value: u64 = 0;
    for digit_byte in digit_text
        .iter()
        .take_while(|text_byte| text_byte.is_ascii_digit())
    {
        number_value = match number_value
            .checked_mul(10)
            .and_then(|number_value| number_value.checked_add(u64::from(digit_byte - b'0')))
        {
            Some(number_value) => number_value,
            None => return u64::MAX as ffi::Oid,
        };
    }
    if is_negative {
        number_value = number_value.wrapping_neg();
    }
    number_value as ffi::Oid
}

/// php-src's `_pdo_pgsql_escape_credentials()`: `\` and `'` escaped.
fn escape_credential(credential_bytes: &[u8]) -> Vec<u8> {
    let mut escaped_bytes = Vec::with_capacity(credential_bytes.len() + 2);
    for credential_byte in cut_at_nul(credential_bytes) {
        if matches!(credential_byte, b'\\' | b'\'') {
            escaped_bytes.push(b'\\');
        }
        escaped_bytes.push(*credential_byte);
    }
    escaped_bytes
}

/// Whether `haystack_bytes` (read as a C string) contains `needle_bytes`.
fn contains_c_text(haystack_bytes: &[u8], needle_bytes: &[u8]) -> bool {
    cut_at_nul(haystack_bytes)
        .windows(needle_bytes.len())
        .any(|window_bytes| window_bytes == needle_bytes)
}

/// php-src's `pdo_pgsql_handle_factory()`.
fn open_pgsql_connection(
    native_context: &mut dyn NativeContext,
    connect_request: &ConnectRequest<'_>,
) -> Result<Box<dyn PdoConnection>, NativeError> {
    // libpq separates its settings with spaces, PDO with semicolons.
    let data_source: Vec<u8> = connect_request
        .data_source
        .iter()
        .map(|source_byte| {
            if *source_byte == b';' {
                b' '
            } else {
                *source_byte
            }
        })
        .collect();
    let connect_timeout = if connect_request.driver_option_map.is_some() {
        read_option_int(
            native_context,
            connect_request.driver_option_map,
            ATTR_TIMEOUT,
            30,
        )
    } else {
        30
    };
    let mut connect_text = cut_at_nul(&data_source).to_vec();
    connect_text.extend_from_slice(format!(" connect_timeout={connect_timeout}").as_bytes());
    if !contains_c_text(&data_source, b"user=")
        && let Some(user_name) = &connect_request.user_name
    {
        connect_text.extend_from_slice(b" user='");
        connect_text.extend_from_slice(&escape_credential(user_name));
        connect_text.push(b'\'');
    }
    if !contains_c_text(&data_source, b"password=")
        && let Some(password_text) = &connect_request.password_text
    {
        connect_text.extend_from_slice(b" password='");
        connect_text.extend_from_slice(&escape_credential(password_text));
        connect_text.push(b'\'');
    }
    let connect_string = create_c_string(&connect_text);
    // SAFETY: the string is NUL-terminated.
    let connection_pointer = unsafe { ffi::PQconnectdb(connect_string.as_ptr()) };
    let pgsql_link = Rc::new(PgsqlLink {
        connection_pointer,
        error_info: RefCell::new(ErrorInfo::default()),
        statement_counter: Cell::new(0),
        is_emulated: Cell::new(false),
        is_prepare_disabled: Cell::new(false),
        is_lazy_default: Cell::new(false),
        running_statement: RefCell::new(None),
        notice_callback: RefCell::new(None),
        notice_queue: Box::new(RefCell::new(Vec::new())),
        lob_stream_items: RefCell::new(Vec::new()),
        next_stream_token: Cell::new(0),
    });
    // SAFETY: libpq takes a null connection (out of memory).
    if unsafe { ffi::PQstatus(connection_pointer) } != ffi::CONNECTION_OK {
        let _ = pgsql_link.record_error(
            i64::from(ffi::PGRES_FATAL_ERROR),
            Some(CONNECTION_FAILURE_SQLSTATE.as_bytes()),
            None,
        );
        let error_message = pgsql_link
            .error_info
            .borrow()
            .error_message
            .clone()
            .unwrap_or_default();
        return Err(pdo_handle::create_connect_exception(
            native_context,
            i64::from(ffi::PGRES_FATAL_ERROR),
            &String::from_utf8_lossy(&error_message),
            CONNECTION_FAILURE_SQLSTATE,
        ));
    }
    let queue_pointer = &*pgsql_link.notice_queue as *const RefCell<Vec<Vec<u8>>> as *mut c_void;
    // SAFETY: the queue lives in the link as long as the connection.
    unsafe { ffi::PQsetNoticeProcessor(connection_pointer, Some(queue_notice), queue_pointer) };
    Ok(Box::new(PgsqlConnection { pgsql_link }))
}

/// A connection (php-src's `pgsql_methods`).
struct PgsqlConnection {
    pgsql_link: Rc<PgsqlLink>,
}

impl PdoConnection for PgsqlConnection {
    fn get_connection_setting(&self) -> ConnectionSetting {
        ConnectionSetting {
            alloc_own_columns: true,
            skipped_param_events: SKIPPED_PARAM_EVENTS,
            native_case: CASE_NATURAL,
            max_escaped_char_length: 2,
        }
    }

    fn get_scanner_kind(&self) -> ScannerKind {
        ScannerKind::Pgsql
    }

    fn prepare_statement(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        query_text: &PhpString,
        driver_option_map: Option<&PhpArray>,
    ) -> Result<Box<dyn PdoStatementDriver>, PdoFailure> {
        let pgsql_link = &self.pgsql_link;
        let is_scrollable = read_option_int(
            native_context,
            driver_option_map,
            ATTR_CURSOR,
            CURSOR_FWDONLY,
        ) == CURSOR_SCROLL;
        let mut is_unbuffered = pgsql_link.is_lazy_default.get();
        if let Some(prefetch_value) = driver_option_map
            .and_then(|option_map| option_map.get_value(&ArrayKey::Int(ATTR_PREFETCH)))
        {
            is_unbuffered = read_long_param(prefetch_value).map_err(PdoFailure::Native)? == 0;
        }
        let mut cursor_name = None;
        let mut is_emulated = false;
        let mut is_execute_only = false;
        if is_scrollable {
            is_unbuffered = false;
            cursor_name = Some(pgsql_link.make_object_name("pdo_crsr_"));
            is_emulated = true;
        } else if driver_option_map.is_some() {
            if read_option_int(
                native_context,
                driver_option_map,
                ATTR_EMULATE_PREPARES,
                i64::from(pgsql_link.is_emulated.get()),
            ) == 1
            {
                is_emulated = true;
            }
            if read_option_int(
                native_context,
                driver_option_map,
                ATTR_DISABLE_PREPARES,
                i64::from(pgsql_link.is_prepare_disabled.get()),
            ) == 1
            {
                is_execute_only = true;
            }
        } else {
            is_emulated = pgsql_link.is_emulated.get();
            is_execute_only = pgsql_link.is_prepare_disabled.get();
        }
        let placeholder_support = if is_emulated {
            PLACEHOLDER_NONE
        } else {
            PLACEHOLDER_NAMED
        };
        let mut param_map_items: Option<ParamMapItems> = None;
        let parse_result = {
            let mut quote_bytes = |_: &mut dyn NativeContext,
                                   _: &[u8],
                                   _: i64|
             -> Option<Result<Vec<u8>, ()>> { None };
            sql_parser::parse_query_params(
                native_context,
                query_text,
                ParseRequest {
                    scanner_kind: ScannerKind::Pgsql,
                    placeholder_support,
                    named_rewrite_template: (!is_emulated).then_some("$%d"),
                    bound_param_items: None,
                    param_map_items: &mut param_map_items,
                },
                &mut quote_bytes,
            )
        };
        let prepared_query = match parse_result {
            Ok(ParseOutcome::Unchanged) => query_text.get_byte_slice().to_vec(),
            Ok(ParseOutcome::Rewritten(rewritten_query)) => {
                rewritten_query.get_byte_slice().to_vec()
            }
            Err(ParseFailure::ImplError(sqlstate_code, supplement_text)) => {
                return Err(raise_impl_error(
                    native_context,
                    handle_view,
                    sqlstate_code,
                    supplement_text,
                ));
            }
            Err(ParseFailure::QuoteFailed) => return Err(PdoFailure::Quiet),
            Err(ParseFailure::Native(native_error)) => {
                return Err(PdoFailure::Native(native_error));
            }
        };
        let statement_name =
            (!is_emulated && !is_execute_only).then(|| pgsql_link.make_object_name("pdo_stmt_"));
        Ok(Box::new(PgsqlStatement {
            statement_state: Rc::new(PgsqlStatementState {
                pgsql_link: pgsql_link.clone(),
                result_pointer: Cell::new(ptr::null_mut()),
                column_type_items: RefCell::new(Vec::new()),
                cursor_name,
                statement_name,
                prepared_query,
                param_map_items: param_map_items.clone(),
                param_slot_items: RefCell::new(None),
                current_row: Cell::new(0),
                is_prepared: Cell::new(false),
                is_cursor_declared: Cell::new(false),
                is_unbuffered,
                is_running_unbuffered: Cell::new(false),
            }),
            placeholder_support,
            pending_param_map: RefCell::new(param_map_items),
        }))
    }

    fn execute_direct(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        query_text: &PhpString,
    ) -> Result<i64, PdoFailure> {
        let pgsql_link = &self.pgsql_link;
        let was_in_transaction = pgsql_link.is_in_transaction();
        let result_pointer = pgsql_link.execute_query(query_text.get_byte_slice());
        pgsql_link.flush_driver_notices(native_context)?;
        if result_pointer.is_null() {
            return Err(pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None));
        }
        // SAFETY: the result is libpq's.
        let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
        if result_status != ffi::PGRES_COMMAND_OK && result_status != ffi::PGRES_TUPLES_OK {
            let pdo_failure = pgsql_link.record_result_error(result_pointer);
            // SAFETY: cleared once.
            unsafe { ffi::PQclear(result_pointer) };
            return Err(pdo_failure);
        }
        let affected_count = if result_status == ffi::PGRES_COMMAND_OK {
            // SAFETY: the result is libpq's.
            parse_c_long(
                &read_c_bytes(unsafe { ffi::PQcmdTuples(result_pointer) }).unwrap_or_default(),
            )
        } else {
            0
        };
        // SAFETY: cleared once.
        unsafe { ffi::PQclear(result_pointer) };
        if was_in_transaction && !pgsql_link.is_in_transaction() {
            pgsql_link.close_lob_streams(native_context);
        }
        Ok(affected_count)
    }

    fn quote_string(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        unquoted_bytes: &[u8],
        param_type: i64,
    ) -> Option<Result<Vec<u8>, PdoFailure>> {
        let connection_pointer = self.pgsql_link.connection_pointer;
        if param_type == PARAM_LOB {
            let mut escaped_length = 0usize;
            // SAFETY: the connection is open; the input has its length.
            let escaped_pointer = unsafe {
                ffi::PQescapeByteaConn(
                    connection_pointer,
                    unquoted_bytes.as_ptr(),
                    unquoted_bytes.len(),
                    &mut escaped_length,
                )
            };
            if escaped_pointer.is_null() {
                return Some(Err(PdoFailure::Quiet));
            }
            // The length counts the trailing NUL.
            // SAFETY: libpq made `escaped_length` bytes.
            let escaped_bytes = unsafe {
                std::slice::from_raw_parts(escaped_pointer, escaped_length.saturating_sub(1))
            };
            let mut quoted_bytes = Vec::with_capacity(escaped_bytes.len() + 2);
            quoted_bytes.push(b'\'');
            quoted_bytes.extend_from_slice(escaped_bytes);
            quoted_bytes.push(b'\'');
            // SAFETY: freed once.
            unsafe { ffi::PQfreemem(escaped_pointer.cast()) };
            return Some(Ok(quoted_bytes));
        }
        let mut escaped_bytes = vec![0u8; unquoted_bytes.len() * 2 + 1];
        let mut error_flag: c_int = 0;
        // SAFETY: the buffer has room for twice the input and a NUL.
        let escaped_length = unsafe {
            ffi::PQescapeStringConn(
                connection_pointer,
                escaped_bytes.as_mut_ptr().cast(),
                unquoted_bytes.as_ptr().cast(),
                unquoted_bytes.len(),
                &mut error_flag,
            )
        };
        if error_flag != 0 {
            return Some(Err(PdoFailure::Quiet));
        }
        escaped_bytes.truncate(escaped_length);
        let mut quoted_bytes = Vec::with_capacity(escaped_length + 2);
        quoted_bytes.push(b'\'');
        quoted_bytes.extend_from_slice(&escaped_bytes);
        quoted_bytes.push(b'\'');
        Some(Ok(quoted_bytes))
    }

    fn begin_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Option<Result<(), PdoFailure>> {
        let command_result = self.pgsql_link.run_transaction_command(b"BEGIN");
        Some(
            self.pgsql_link
                .flush_driver_notices(native_context)
                .and(command_result),
        )
    }

    fn commit_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Result<(), PdoFailure> {
        let command_result = self.pgsql_link.run_transaction_command(b"COMMIT");
        self.pgsql_link.flush_driver_notices(native_context)?;
        if command_result.is_ok() {
            self.pgsql_link.close_lob_streams(native_context);
        }
        command_result
    }

    fn roll_back_transaction(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Result<(), PdoFailure> {
        let command_result = self.pgsql_link.run_transaction_command(b"ROLLBACK");
        self.pgsql_link.flush_driver_notices(native_context)?;
        if command_result.is_ok() {
            self.pgsql_link.close_lob_streams(native_context);
        }
        command_result
    }

    fn check_in_transaction(&self) -> Option<bool> {
        Some(self.pgsql_link.is_in_transaction())
    }

    fn set_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        attribute_id: i64,
        attribute_value: &PhpValue,
    ) -> Option<Result<bool, PdoFailure>> {
        let pgsql_link = &self.pgsql_link;
        let read_flag = || read_bool_param(attribute_value).map_err(PdoFailure::Native);
        Some(match attribute_id {
            ATTR_EMULATE_PREPARES => read_flag().map(|is_on| {
                pgsql_link.is_emulated.set(is_on);
                true
            }),
            ATTR_DISABLE_PREPARES => read_flag().map(|is_on| {
                pgsql_link.is_prepare_disabled.set(is_on);
                true
            }),
            ATTR_PREFETCH => read_flag().map(|is_on| {
                pgsql_link.is_lazy_default.set(!is_on);
                true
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
        let pgsql_link = &self.pgsql_link;
        let connection_pointer = pgsql_link.connection_pointer;
        let read_parameter = |parameter_name: &CStr| -> Vec<u8> {
            // SAFETY: the connection is open and the name NUL-terminated.
            read_c_bytes(unsafe {
                ffi::PQparameterStatus(connection_pointer, parameter_name.as_ptr())
            })
            .unwrap_or_default()
        };
        Some(Ok(Some(match attribute_id {
            ATTR_EMULATE_PREPARES => PhpValue::Bool(pgsql_link.is_emulated.get()),
            ATTR_DISABLE_PREPARES => PhpValue::Bool(pgsql_link.is_prepare_disabled.get()),
            ATTR_CLIENT_VERSION => PhpValue::from(read_library_version().as_str()),
            ATTR_SERVER_VERSION => {
                PhpValue::String(PhpString::from(read_parameter(c"server_version")))
            }
            ATTR_CONNECTION_STATUS => {
                // SAFETY: the connection is open.
                let status_text = match unsafe { ffi::PQstatus(connection_pointer) } {
                    ffi::CONNECTION_STARTED => "Waiting for connection to be made.",
                    ffi::CONNECTION_MADE | ffi::CONNECTION_OK => "Connection OK; waiting to send.",
                    ffi::CONNECTION_AWAITING_RESPONSE => "Waiting for a response from the server.",
                    ffi::CONNECTION_AUTH_OK => {
                        "Received authentication; waiting for backend start-up to finish."
                    }
                    ffi::CONNECTION_SSL_STARTUP => "Negotiating SSL encryption.",
                    ffi::CONNECTION_SETENV => "Negotiating environment-driven parameter settings.",
                    ffi::CONNECTION_CONSUME => "Flushing send queue/consuming extra data.",
                    ffi::CONNECTION_GSS_STARTUP => "Negotiating GSSAPI.",
                    ffi::CONNECTION_CHECK_TARGET => {
                        "Connection OK; checking target server properties."
                    }
                    ffi::CONNECTION_CHECK_STANDBY => {
                        "Connection OK; checking if server in standby."
                    }
                    _ => "Bad connection.",
                };
                PhpValue::from(status_text)
            }
            ATTR_SERVER_INFO => {
                // SAFETY: the connection is open.
                let backend_pid = unsafe { ffi::PQbackendPID(connection_pointer) };
                let mut info_text = format!("PID: {backend_pid}; Client Encoding: ").into_bytes();
                info_text.extend_from_slice(&read_parameter(c"client_encoding"));
                info_text.extend_from_slice(b"; Is Superuser: ");
                info_text.extend_from_slice(&read_parameter(c"is_superuser"));
                info_text.extend_from_slice(b"; Session Authorization: ");
                info_text.extend_from_slice(&read_parameter(c"session_authorization"));
                info_text.extend_from_slice(b"; Date Style: ");
                info_text.extend_from_slice(&read_parameter(c"DateStyle"));
                PhpValue::String(PhpString::from(info_text))
            }
            _ => return Some(Ok(None)),
        })))
    }

    fn read_last_insert_id(
        &self,
        native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        sequence_name: Option<&PhpString>,
    ) -> Option<Result<PhpString, PdoFailure>> {
        let pgsql_link = &self.pgsql_link;
        let result_pointer = match sequence_name {
            None => pgsql_link.execute_query(b"SELECT LASTVAL()"),
            Some(sequence_name) => {
                let name_text = create_c_string(sequence_name.get_byte_slice());
                let value_items = [name_text.as_ptr()];
                // SAFETY: the connection is open; one NUL-terminated text
                // parameter.
                unsafe {
                    ffi::PQexecParams(
                        pgsql_link.connection_pointer,
                        c"SELECT CURRVAL($1)".as_ptr(),
                        1,
                        ptr::null(),
                        value_items.as_ptr(),
                        ptr::null(),
                        ptr::null(),
                        0,
                    )
                }
            }
        };
        if let Err(pdo_failure) = pgsql_link.flush_driver_notices(native_context) {
            // SAFETY: cleared once (libpq takes null).
            unsafe { ffi::PQclear(result_pointer) };
            return Some(Err(pdo_failure));
        }
        // SAFETY: libpq takes a null result.
        let last_result = if !result_pointer.is_null()
            && unsafe { ffi::PQresultStatus(result_pointer) } == ffi::PGRES_TUPLES_OK
        {
            // SAFETY: the result has a row and a column.
            let (value_pointer, value_length) = unsafe {
                (
                    ffi::PQgetvalue(result_pointer, 0, 0),
                    ffi::PQgetlength(result_pointer, 0, 0),
                )
            };
            // SAFETY: libpq's value has this length.
            let value_bytes = unsafe {
                std::slice::from_raw_parts(value_pointer.cast::<u8>(), value_length.max(0) as usize)
            };
            Ok(PhpString::from(value_bytes.to_vec()))
        } else {
            Err(pgsql_link.record_result_error(result_pointer))
        };
        // SAFETY: cleared once (libpq takes null).
        unsafe { ffi::PQclear(result_pointer) };
        Some(last_result)
    }

    fn collect_error_items(
        &self,
        _statement_driver: Option<&dyn PdoStatementDriver>,
    ) -> Vec<PhpValue> {
        let error_info = self.pgsql_link.error_info.borrow();
        let mut error_items = vec![if error_info.error_code != 0 {
            PhpValue::Int(error_info.error_code)
        } else {
            PhpValue::Null
        }];
        if let Some(error_message) = &error_info.error_message {
            error_items.push(PhpValue::String(PhpString::from(error_message.clone())));
        }
        error_items
    }

    fn check_liveness(&self) -> bool {
        let connection_pointer = self.pgsql_link.connection_pointer;
        // SAFETY: the connection is open.
        unsafe {
            if ffi::PQconsumeInput(connection_pointer) == 0
                || ffi::PQstatus(connection_pointer) == ffi::CONNECTION_BAD
            {
                ffi::PQreset(connection_pointer);
            }
            ffi::PQstatus(connection_pointer) == ffi::CONNECTION_OK
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn take_owned_values(&self) -> Vec<PhpValue> {
        self.pgsql_link
            .notice_callback
            .borrow_mut()
            .take()
            .into_iter()
            .collect()
    }
}

/// php-src's `pdo_raise_impl_error()` from a preparer, which has no
/// handle: the warning (or the exception) it raises.
fn raise_impl_error(
    native_context: &mut dyn NativeContext,
    handle_view: HandleView,
    sqlstate_code: &str,
    supplement_text: &str,
) -> PdoFailure {
    let description_text = crate::sqlstate_text::find_sqlstate_description(sqlstate_code)
        .unwrap_or("<<Unknown error>>");
    let error_message = format!("SQLSTATE[{sqlstate_code}]: {description_text}: {supplement_text}");
    if handle_view.error_mode != ERRMODE_EXCEPTION {
        native_context.report_warning(&error_message);
        return PdoFailure::SqlState(sqlstate_code.to_string());
    }
    let mut error_info = PhpArray::create_empty();
    let _ = error_info.push_value(PhpValue::from(sqlstate_code));
    let _ = error_info.push_value(PhpValue::Int(0));
    PdoFailure::Native(pdo_handle::create_pdo_exception(
        native_context,
        &error_message,
        PhpValue::from(sqlstate_code),
        Some(error_info),
    ))
}

/// One parameter of a native execution (php-src's `param_values`,
/// `param_lengths`, `param_formats` and `param_types` at one index).
#[derive(Clone, Default)]
struct ParamSlot {
    value_bytes: Option<Vec<u8>>,
    is_binary: bool,
    type_oid: ffi::Oid,
}

/// A statement's data (php-src's `pdo_pgsql_stmt`), shared with the
/// connection while its unbuffered rows are being read.
struct PgsqlStatementState {
    pgsql_link: Rc<PgsqlLink>,
    /// `result`.
    result_pointer: Cell<*mut ffi::PGresult>,
    /// `cols`: each column's type.
    column_type_items: RefCell<Vec<ffi::Oid>>,
    cursor_name: Option<String>,
    /// `stmt_name`: set for a server-side prepared statement.
    statement_name: Option<String>,
    /// `query`: the query with `$n` placeholders.
    prepared_query: Vec<u8>,
    /// `bound_param_map`.
    param_map_items: Option<ParamMapItems>,
    /// The parameters of the next native execution, by position; `None`
    /// until the first is bound (php-src's null arrays).
    param_slot_items: RefCell<Option<Vec<ParamSlot>>>,
    /// `current_row`: one past the row read.
    current_row: Cell<i32>,
    is_prepared: Cell<bool>,
    is_cursor_declared: Cell<bool>,
    is_unbuffered: bool,
    is_running_unbuffered: Cell<bool>,
}

impl PgsqlStatementState {
    /// Whether the connection's running statement is this one.
    fn is_running_statement(&self) -> bool {
        self.pgsql_link
            .running_statement
            .borrow()
            .as_ref()
            .is_some_and(|running_statement| ptr::eq(running_statement.as_ptr(), self))
    }

    /// Frees the result, if any.
    fn clear_result(&self) {
        let result_pointer = self.result_pointer.replace(ptr::null_mut());
        if !result_pointer.is_null() {
            // SAFETY: the result is libpq's and cleared once.
            unsafe { ffi::PQclear(result_pointer) };
        }
    }

    /// Replaces the result.
    fn store_result(&self, result_pointer: *mut ffi::PGresult) {
        self.clear_result();
        self.result_pointer.set(result_pointer);
    }

    /// php-src's `pgsql_stmt_finish()`.
    fn finish_statement(&self, finish_mode: u8) {
        let connection_pointer = self.pgsql_link.connection_pointer;
        let is_running = self.is_running_statement();
        if self.is_running_unbuffered.get()
            && is_running
            && !self.result_pointer.get().is_null()
            && finish_mode & FINISH_ABORT != 0
        {
            let mut error_buffer = [0 as c_char; 256];
            // SAFETY: the connection is open; the buffer has its size.
            unsafe {
                let cancel_pointer = ffi::PQgetCancel(connection_pointer);
                ffi::PQcancel(cancel_pointer, error_buffer.as_mut_ptr(), 256);
                ffi::PQfreeCancel(cancel_pointer);
            }
        }
        self.clear_result();
        if self.is_running_unbuffered.get() && is_running {
            loop {
                // SAFETY: the connection is open.
                let result_pointer = unsafe { ffi::PQgetResult(connection_pointer) };
                if result_pointer.is_null() {
                    break;
                }
                // SAFETY: the result is libpq's and cleared once.
                let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
                unsafe { ffi::PQclear(result_pointer) };
                if result_status == ffi::PGRES_COPY_IN || result_status == ffi::PGRES_COPY_BOTH {
                    let end_message = if result_status == ffi::PGRES_COPY_IN {
                        c"COPY terminated by PDO".as_ptr()
                    } else {
                        ptr::null()
                    };
                    // SAFETY: the connection is open.
                    if unsafe { ffi::PQputCopyEnd(connection_pointer, end_message) } < 0 {
                        break;
                    }
                }
                if result_status == ffi::PGRES_COPY_OUT || result_status == ffi::PGRES_COPY_BOTH {
                    let mut byte_count;
                    loop {
                        let mut copy_buffer: *mut c_char = ptr::null_mut();
                        // SAFETY: the connection is open; the buffer is freed.
                        byte_count =
                            unsafe { ffi::PQgetCopyData(connection_pointer, &mut copy_buffer, 0) };
                        if byte_count <= 0 {
                            break;
                        }
                        // SAFETY: libpq allocated it.
                        unsafe { ffi::PQfreemem(copy_buffer.cast()) };
                    }
                    if byte_count < -1 {
                        break;
                    }
                }
            }
            self.is_running_unbuffered.set(false);
        }
        if let Some(statement_name) = &self.statement_name
            && self.is_prepared.get()
            && finish_mode & FINISH_CLOSE != 0
        {
            let name_text = create_c_string(statement_name.as_bytes());
            // SAFETY: the connection is open; cleared once.
            unsafe {
                let result_pointer = ffi::PQclosePrepared(connection_pointer, name_text.as_ptr());
                ffi::PQclear(result_pointer);
            }
            self.is_prepared.set(false);
        }
    }

    /// The parameters' pointers, lengths, formats and types for libpq;
    /// null pointers when none was bound.
    fn collect_param_arrays(&self) -> ParamArrays {
        let slot_items = self.param_slot_items.borrow();
        let Some(slot_items) = slot_items.as_ref() else {
            return ParamArrays::default();
        };
        let mut param_arrays = ParamArrays {
            value_items: Vec::with_capacity(slot_items.len()),
            length_items: Vec::with_capacity(slot_items.len()),
            format_items: Vec::with_capacity(slot_items.len()),
            type_items: Vec::with_capacity(slot_items.len()),
            has_items: true,
        };
        for param_slot in slot_items {
            param_arrays
                .value_items
                .push(param_slot.value_bytes.clone());
            param_arrays.length_items.push(
                param_slot
                    .value_bytes
                    .as_ref()
                    .map_or(0, |value_bytes| value_bytes.len() as c_int),
            );
            param_arrays
                .format_items
                .push(c_int::from(param_slot.is_binary));
            param_arrays.type_items.push(param_slot.type_oid);
        }
        param_arrays
    }
}

/// What libpq's parameter arrays point into.
#[derive(Default)]
struct ParamArrays {
    value_items: Vec<Option<Vec<u8>>>,
    length_items: Vec<c_int>,
    format_items: Vec<c_int>,
    type_items: Vec<ffi::Oid>,
    has_items: bool,
}

impl ParamArrays {
    /// The value pointers (null for SQL NULL), NUL-terminated copies for
    /// text values.
    fn build_value_pointers(&mut self) -> Vec<*const c_char> {
        for (value_bytes, format_value) in self.value_items.iter_mut().zip(&self.format_items) {
            if let Some(value_bytes) = value_bytes
                && *format_value == 0
            {
                value_bytes.push(0);
            }
        }
        self.value_items
            .iter()
            .map(|value_bytes| {
                value_bytes
                    .as_ref()
                    .map_or(ptr::null(), |value_bytes| value_bytes.as_ptr().cast())
            })
            .collect()
    }
}

/// A statement (php-src's `pgsql_stmt_methods`).
struct PgsqlStatement {
    statement_state: Rc<PgsqlStatementState>,
    /// `supports_placeholders`.
    placeholder_support: u8,
    /// The `bound_param_map` for PDO, until it takes it.
    pending_param_map: RefCell<Option<ParamMapItems>>,
}

impl Drop for PgsqlStatement {
    fn drop(&mut self) {
        let statement_state = &self.statement_state;
        statement_state.finish_statement(FINISH_CLOSE | FINISH_ABORT);
        if statement_state.is_running_statement() {
            *statement_state.pgsql_link.running_statement.borrow_mut() = None;
        }
        if let Some(cursor_name) = &statement_state.cursor_name
            && statement_state.is_cursor_declared.get()
        {
            let name_text = create_c_string(cursor_name.as_bytes());
            // SAFETY: the connection is open; cleared once.
            unsafe {
                ffi::PQclear(ffi::PQclosePortal(
                    statement_state.pgsql_link.connection_pointer,
                    name_text.as_ptr(),
                ));
            }
        }
    }
}

impl PgsqlStatement {
    /// php-src's `pdo_pgsql_error_stmt()` with a result's status and
    /// SQLSTATE.
    fn record_result_error(&self, result_pointer: *const ffi::PGresult) -> PdoFailure {
        self.statement_state
            .pgsql_link
            .record_result_error(result_pointer)
    }

    /// php-src's `pgsql_stmt_param_hook()` at `EXEC_PRE` for a native
    /// statement.
    fn bind_native_param(
        &self,
        native_context: &mut dyn NativeContext,
        bound_param: &mut BoundParam,
    ) -> Result<(), PdoFailure> {
        let statement_state = &self.statement_state;
        let Some(param_map_items) = &statement_state.param_map_items else {
            return Ok(());
        };
        {
            let mut slot_items = statement_state.param_slot_items.borrow_mut();
            if slot_items.is_none() {
                *slot_items = Some(vec![ParamSlot::default(); param_map_items.len()]);
            }
        }
        let Ok(slot_index) = usize::try_from(bound_param.param_number) else {
            return Ok(());
        };
        let base_type = bound_param.param_type & !PARAM_FLAG_MASK;
        let mut param_value = bound_param.read_param_value();
        if base_type == PARAM_LOB
            && let PhpValue::Resource(stream_resource) = &param_value
        {
            let Some(lob_stream) = PhpStream::find_resource_stream(stream_resource) else {
                return Err(statement_state.pgsql_link.record_error(
                    i64::from(ffi::PGRES_FATAL_ERROR),
                    Some(b"HY105"),
                    None,
                ));
            };
            if let Some(object_id) = statement_state
                .pgsql_link
                .find_lob_object_id(stream_resource)
            {
                self.write_param_slot(
                    slot_index,
                    ParamSlot {
                        value_bytes: Some(object_id.to_be_bytes().to_vec()),
                        is_binary: true,
                        type_oid: OID_OID,
                    },
                );
                return Ok(());
            }
            let lob_bytes = lob_stream.read_remaining(native_context, None);
            param_value = PhpValue::String(PhpString::from(lob_bytes));
            bound_param.write_param_value(param_value.clone());
        }
        let mut param_slot = ParamSlot::default();
        if base_type == PARAM_NULL || matches!(param_value, PhpValue::Null) {
            param_slot.value_bytes = None;
        } else if let PhpValue::Bool(bool_value) = param_value {
            param_slot.value_bytes = Some(if bool_value {
                b"t".to_vec()
            } else {
                b"f".to_vec()
            });
        } else {
            let string_value = match &param_value {
                PhpValue::String(string_value) => string_value.clone(),
                other_value => {
                    let string_value = native_context.convert_to_string(other_value)?;
                    bound_param.write_param_value(PhpValue::String(string_value.clone()));
                    string_value
                }
            };
            param_slot.value_bytes = Some(string_value.get_byte_slice().to_vec());
        }
        if base_type == PARAM_LOB {
            param_slot.is_binary = true;
        }
        self.write_param_slot(slot_index, param_slot);
        Ok(())
    }

    fn write_param_slot(&self, slot_index: usize, param_slot: ParamSlot) {
        let mut slot_items = self.statement_state.param_slot_items.borrow_mut();
        if let Some(slot_items) = slot_items.as_mut() {
            if slot_index >= slot_items.len() {
                slot_items.resize(slot_index + 1, ParamSlot::default());
            }
            slot_items[slot_index] = param_slot;
        }
    }

    /// The column's current value, with its length (php-src's
    /// `PQgetvalue()` and `PQgetlength()` of `current_row - 1`).
    fn read_cell_bytes(&self, column_number: i64) -> Option<&[u8]> {
        let result_pointer = self.statement_state.result_pointer.get();
        let row_number = self.statement_state.current_row.get() - 1;
        let column_number = column_number as c_int;
        // SAFETY: the result is libpq's; libpq checks the indexes.
        unsafe {
            if ffi::PQgetisnull(result_pointer, row_number, column_number) != 0 {
                return None;
            }
            let value_pointer = ffi::PQgetvalue(result_pointer, row_number, column_number);
            if value_pointer.is_null() {
                return None;
            }
            let value_length = ffi::PQgetlength(result_pointer, row_number, column_number);
            Some(std::slice::from_raw_parts(
                value_pointer.cast::<u8>(),
                value_length.max(0) as usize,
            ))
        }
    }

    /// php-src's `pdo_pgsql_translate_oid_to_table()`.
    fn find_table_name(&self, table_oid: ffi::Oid) -> Option<Vec<u8>> {
        let query_text = format!(
            "SELECT RELNAME FROM PG_CLASS WHERE OID={}",
            table_oid as i32
        );
        let result_pointer = self
            .statement_state
            .pgsql_link
            .execute_query(query_text.as_bytes());
        // SAFETY: libpq takes a null result; cleared once.
        unsafe {
            let table_name = if !result_pointer.is_null()
                && ffi::PQresultStatus(result_pointer) == ffi::PGRES_TUPLES_OK
                && ffi::PQgetisnull(result_pointer, 0, 0) != 1
            {
                read_c_bytes(ffi::PQgetvalue(result_pointer, 0, 0))
            } else {
                None
            };
            ffi::PQclear(result_pointer);
            table_name
        }
    }
}

impl PdoStatementDriver for PgsqlStatement {
    fn get_placeholder_support(&self) -> u8 {
        self.placeholder_support
    }

    fn get_named_rewrite_template(&self) -> Option<&'static str> {
        (self.placeholder_support == PLACEHOLDER_NAMED).then_some("$%d")
    }

    fn execute_statement(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        active_query: Option<&PhpString>,
    ) -> Result<(), PdoFailure> {
        let statement_state = &self.statement_state;
        let pgsql_link = &statement_state.pgsql_link;
        let connection_pointer = pgsql_link.connection_pointer;
        let was_in_transaction = pgsql_link.is_in_transaction();
        if statement_state.is_unbuffered {
            let running_statement = pgsql_link
                .running_statement
                .borrow_mut()
                .take()
                .and_then(|running_statement| running_statement.upgrade());
            if let Some(running_statement) = running_statement {
                running_statement.finish_statement(FINISH_CLOSE);
            }
        }
        statement_state.finish_statement(0);
        statement_state.current_row.set(0);
        let active_bytes = active_query
            .map(|active_query| active_query.get_byte_slice().to_vec())
            .unwrap_or_else(|| statement_state.prepared_query.clone());
        let bound_count = statement_core.bound_param_items.len() as c_int;
        let mut dispatch_result: c_int = 1;
        if let Some(cursor_name) = &statement_state.cursor_name {
            if statement_state.is_cursor_declared.get() {
                let name_text = create_c_string(cursor_name.as_bytes());
                // SAFETY: the connection is open; cleared once.
                unsafe {
                    let result_pointer = ffi::PQclosePortal(connection_pointer, name_text.as_ptr());
                    if ffi::PQresultStatus(result_pointer) == ffi::PGRES_COMMAND_OK {
                        statement_state.is_cursor_declared.set(false);
                    }
                    ffi::PQclear(result_pointer);
                }
            }
            let mut declare_query =
                format!("DECLARE {cursor_name} SCROLL CURSOR WITH HOLD FOR ").into_bytes();
            declare_query.extend_from_slice(cut_at_nul(&active_bytes));
            statement_state.store_result(pgsql_link.execute_query(&declare_query));
            pgsql_link.flush_driver_notices(native_context)?;
            // SAFETY: libpq takes a null result.
            let result_status =
                unsafe { ffi::PQresultStatus(statement_state.result_pointer.get()) };
            if result_status != ffi::PGRES_COMMAND_OK && result_status != ffi::PGRES_TUPLES_OK {
                return Err(self.record_result_error(statement_state.result_pointer.get()));
            }
            statement_state.clear_result();
            statement_state.is_cursor_declared.set(true);
            let fetch_query = format!("FETCH FORWARD 0 FROM {cursor_name}");
            statement_state.store_result(pgsql_link.execute_query(fetch_query.as_bytes()));
        } else if let Some(statement_name) = &statement_state.statement_name {
            let name_text = create_c_string(statement_name.as_bytes());
            let mut param_arrays = statement_state.collect_param_arrays();
            if !statement_state.is_prepared.get() {
                let query_text = create_c_string(&statement_state.prepared_query);
                loop {
                    // SAFETY: the connection is open; the type array (if
                    // any) has an entry for every slot, at least as many
                    // as the bound parameters.
                    let result_pointer = unsafe {
                        ffi::PQprepare(
                            connection_pointer,
                            name_text.as_ptr(),
                            query_text.as_ptr(),
                            bound_count.min(param_arrays.type_items.len() as c_int).max(
                                if param_arrays.has_items {
                                    0
                                } else {
                                    bound_count
                                },
                            ),
                            if param_arrays.has_items {
                                param_arrays.type_items.as_ptr()
                            } else {
                                ptr::null()
                            },
                        )
                    };
                    statement_state.store_result(result_pointer);
                    pgsql_link.flush_driver_notices(native_context)?;
                    // SAFETY: libpq takes a null result.
                    let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
                    if result_status == ffi::PGRES_COMMAND_OK
                        || result_status == ffi::PGRES_TUPLES_OK
                    {
                        statement_state.is_prepared.set(true);
                        statement_state.clear_result();
                        break;
                    }
                    if read_sql_state(result_pointer).as_deref() == Some(b"42P05") {
                        // SAFETY: the connection is open; cleared once.
                        unsafe {
                            ffi::PQclear(ffi::PQclosePrepared(
                                connection_pointer,
                                name_text.as_ptr(),
                            ));
                        }
                        continue;
                    }
                    return Err(self.record_result_error(result_pointer));
                }
            }
            let param_count = if param_arrays.has_items {
                bound_count.min(param_arrays.value_items.len() as c_int)
            } else {
                bound_count
            };
            let value_pointers = param_arrays.build_value_pointers();
            let (value_pointer, length_pointer, format_pointer) = if param_arrays.has_items {
                (
                    value_pointers.as_ptr(),
                    param_arrays.length_items.as_ptr(),
                    param_arrays.format_items.as_ptr(),
                )
            } else {
                (ptr::null(), ptr::null(), ptr::null())
            };
            if statement_state.is_unbuffered {
                // SAFETY: the connection is open; the arrays have
                // `param_count` entries (or are null).
                dispatch_result = unsafe {
                    ffi::PQsendQueryPrepared(
                        connection_pointer,
                        name_text.as_ptr(),
                        param_count,
                        value_pointer,
                        length_pointer,
                        format_pointer,
                        0,
                    )
                };
            } else {
                // SAFETY: as above.
                statement_state.store_result(unsafe {
                    ffi::PQexecPrepared(
                        connection_pointer,
                        name_text.as_ptr(),
                        param_count,
                        value_pointer,
                        length_pointer,
                        format_pointer,
                        0,
                    )
                });
            }
        } else if self.placeholder_support == PLACEHOLDER_NAMED {
            let query_text = create_c_string(&statement_state.prepared_query);
            let mut param_arrays = statement_state.collect_param_arrays();
            let param_count = if param_arrays.has_items {
                bound_count.min(param_arrays.value_items.len() as c_int)
            } else {
                bound_count
            };
            let value_pointers = param_arrays.build_value_pointers();
            let (value_pointer, length_pointer, format_pointer, type_pointer) =
                if param_arrays.has_items {
                    (
                        value_pointers.as_ptr(),
                        param_arrays.length_items.as_ptr(),
                        param_arrays.format_items.as_ptr(),
                        param_arrays.type_items.as_ptr(),
                    )
                } else {
                    (ptr::null(), ptr::null(), ptr::null(), ptr::null())
                };
            if statement_state.is_unbuffered {
                // SAFETY: the connection is open; the arrays have
                // `param_count` entries (or are null).
                dispatch_result = unsafe {
                    ffi::PQsendQueryParams(
                        connection_pointer,
                        query_text.as_ptr(),
                        param_count,
                        type_pointer,
                        value_pointer,
                        length_pointer,
                        format_pointer,
                        0,
                    )
                };
            } else {
                // SAFETY: as above.
                statement_state.store_result(unsafe {
                    ffi::PQexecParams(
                        connection_pointer,
                        query_text.as_ptr(),
                        param_count,
                        type_pointer,
                        value_pointer,
                        length_pointer,
                        format_pointer,
                        0,
                    )
                });
            }
        } else if statement_state.is_unbuffered {
            let query_text = create_c_string(&active_bytes);
            // SAFETY: the connection is open.
            dispatch_result = unsafe { ffi::PQsendQuery(connection_pointer, query_text.as_ptr()) };
        } else {
            statement_state.store_result(pgsql_link.execute_query(&active_bytes));
        }
        *pgsql_link.running_statement.borrow_mut() = Some(Rc::downgrade(statement_state));
        if statement_state.is_unbuffered {
            if dispatch_result == 0 {
                let pdo_failure = pgsql_link.record_error(0, None, None);
                *pgsql_link.running_statement.borrow_mut() = None;
                pgsql_link.flush_driver_notices(native_context)?;
                return Err(pdo_failure);
            }
            statement_state.is_running_unbuffered.set(true);
            // SAFETY: the connection is open; libpq falls back to whole
            // results when it can't.
            unsafe {
                ffi::PQsetSingleRowMode(connection_pointer);
                statement_state.store_result(ffi::PQgetResult(connection_pointer));
            }
        }
        pgsql_link.flush_driver_notices(native_context)?;
        let result_pointer = statement_state.result_pointer.get();
        // SAFETY: libpq takes a null result.
        let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
        if result_status != ffi::PGRES_COMMAND_OK
            && result_status != ffi::PGRES_TUPLES_OK
            && result_status != ffi::PGRES_SINGLE_TUPLE
        {
            return Err(self.record_result_error(result_pointer));
        }
        // SAFETY: the result is libpq's.
        let column_count = unsafe { ffi::PQnfields(result_pointer) };
        statement_core.set_column_count(i64::from(column_count));
        {
            let mut column_type_items = statement_state.column_type_items.borrow_mut();
            if column_type_items.len() < column_count.max(0) as usize {
                column_type_items.resize(column_count.max(0) as usize, 0);
            }
        }
        if result_status == ffi::PGRES_COMMAND_OK {
            // SAFETY: the result is libpq's.
            statement_core.row_count = parse_c_long(
                &read_c_bytes(unsafe { ffi::PQcmdTuples(result_pointer) }).unwrap_or_default(),
            );
        } else {
            // SAFETY: as above.
            statement_core.row_count = i64::from(unsafe { ffi::PQntuples(result_pointer) });
        }
        if was_in_transaction && !pgsql_link.is_in_transaction() {
            pgsql_link.close_lob_streams(native_context);
        }
        Ok(())
    }

    fn fetch_row(
        &self,
        native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        fetch_orientation: i64,
        fetch_offset: i64,
    ) -> Result<bool, PdoFailure> {
        let statement_state = &self.statement_state;
        let pgsql_link = &statement_state.pgsql_link;
        if let Some(cursor_name) = &statement_state.cursor_name {
            let orientation_text = match fetch_orientation {
                FETCH_ORI_NEXT => "NEXT".to_string(),
                FETCH_ORI_PRIOR => "BACKWARD".to_string(),
                FETCH_ORI_FIRST => "FIRST".to_string(),
                FETCH_ORI_LAST => "LAST".to_string(),
                FETCH_ORI_ABS => format!("ABSOLUTE {fetch_offset}"),
                FETCH_ORI_REL => format!("RELATIVE {fetch_offset}"),
                _ => return Ok(false),
            };
            statement_state.clear_result();
            let fetch_query = format!("FETCH {orientation_text} FROM {cursor_name}");
            statement_state.store_result(pgsql_link.execute_query(fetch_query.as_bytes()));
            pgsql_link.flush_driver_notices(native_context)?;
            let result_pointer = statement_state.result_pointer.get();
            // SAFETY: libpq takes a null result.
            let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
            if result_status != ffi::PGRES_COMMAND_OK && result_status != ffi::PGRES_TUPLES_OK {
                return Err(self.record_result_error(result_pointer));
            }
            // SAFETY: the result is libpq's.
            if unsafe { ffi::PQntuples(result_pointer) } != 0 {
                statement_state.current_row.set(1);
                return Ok(true);
            }
            return Ok(false);
        }
        if statement_state.is_running_unbuffered.get()
            && statement_state.is_running_statement()
            && i64::from(statement_state.current_row.get()) >= statement_core.row_count
        {
            statement_state.clear_result();
            // SAFETY: the connection is open.
            let result_pointer = unsafe { ffi::PQgetResult(pgsql_link.connection_pointer) };
            statement_state.result_pointer.set(result_pointer);
            pgsql_link.flush_driver_notices(native_context)?;
            if result_pointer.is_null() {
                statement_state.is_running_unbuffered.set(false);
                statement_core.row_count = 0;
                statement_state.current_row.set(0);
                return Ok(false);
            }
            // SAFETY: the result is libpq's.
            let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
            if result_status != ffi::PGRES_COMMAND_OK
                && result_status != ffi::PGRES_TUPLES_OK
                && result_status != ffi::PGRES_SINGLE_TUPLE
            {
                return Err(self.record_result_error(result_pointer));
            }
            // SAFETY: as above.
            statement_core.row_count = i64::from(unsafe { ffi::PQntuples(result_pointer) });
            statement_state.current_row.set(0);
            if statement_core.row_count == 0 {
                statement_state.finish_statement(0);
            }
        }
        if !statement_state.result_pointer.get().is_null()
            && i64::from(statement_state.current_row.get()) < statement_core.row_count
        {
            statement_state
                .current_row
                .set(statement_state.current_row.get() + 1);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn describe_column(
        &self,
        _statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Result<ColumnInfo, PdoFailure> {
        let statement_state = &self.statement_state;
        let result_pointer = statement_state.result_pointer.get();
        if result_pointer.is_null() {
            return Err(PdoFailure::Quiet);
        }
        let field_number = column_number as c_int;
        // SAFETY: the result is libpq's; libpq checks the index.
        let (column_name, field_size, field_modifier, field_type) = unsafe {
            (
                read_c_bytes(ffi::PQfname(result_pointer, field_number)).unwrap_or_default(),
                ffi::PQfsize(result_pointer, field_number),
                ffi::PQfmod(result_pointer, field_number),
                ffi::PQftype(result_pointer, field_number),
            )
        };
        let mut column_type_items = statement_state.column_type_items.borrow_mut();
        if let Some(type_slot) = column_type_items.get_mut(column_number as usize) {
            *type_slot = field_type;
        }
        Ok(ColumnInfo {
            column_name: PhpString::from(column_name),
            max_length: u64::try_from(field_size).ok(),
            precision_value: i64::from(field_modifier),
        })
    }

    fn read_column(
        &self,
        native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        column_number: i64,
        requested_type: Option<i64>,
    ) -> Result<PhpValue, PdoFailure> {
        let statement_state = &self.statement_state;
        if statement_state.result_pointer.get().is_null() {
            return Err(PdoFailure::Quiet);
        }
        let Some(cell_bytes) = self.read_cell_bytes(column_number) else {
            return Ok(PhpValue::Null);
        };
        let column_type = statement_state
            .column_type_items
            .borrow()
            .get(column_number as usize)
            .copied()
            .unwrap_or(0);
        Ok(match column_type {
            BOOL_OID => PhpValue::Bool(cell_bytes.first() == Some(&b't')),
            INT2_OID | INT4_OID | INT8_OID => PhpValue::Int(parse_c_long(cell_bytes)),
            FLOAT4_OID | FLOAT8_OID => PhpValue::Float(parse_float_text(cell_bytes)),
            OID_OID => {
                let object_id = parse_object_id(cell_bytes);
                if requested_type == Some(PARAM_LOB) {
                    let pgsql_link = &statement_state.pgsql_link;
                    // SAFETY: the connection is open.
                    let object_fd = unsafe {
                        ffi::lo_open(pgsql_link.connection_pointer, object_id, ffi::INV_READ)
                    };
                    if object_fd >= 0 {
                        return Ok(create_lob_stream(pgsql_link, object_fd, object_id));
                    }
                    return Err(PdoFailure::Quiet);
                }
                PhpValue::Int(i64::from(object_id))
            }
            BYTEA_OID => {
                let escaped_text = create_c_string(cell_bytes);
                let mut unescaped_length = 0usize;
                // SAFETY: the text is NUL-terminated; the result is freed.
                let unescaped_pointer = unsafe {
                    ffi::PQunescapeBytea(escaped_text.as_ptr().cast(), &mut unescaped_length)
                };
                if unescaped_pointer.is_null() {
                    return Err(PdoFailure::Quiet);
                }
                // SAFETY: libpq made `unescaped_length` bytes.
                let unescaped_bytes = unsafe {
                    std::slice::from_raw_parts(unescaped_pointer, unescaped_length).to_vec()
                };
                // SAFETY: freed once.
                unsafe { ffi::PQfreemem(unescaped_pointer.cast()) };
                crate::pdo_statement::create_memory_stream(
                    native_context,
                    &PhpString::from(unescaped_bytes),
                )?
            }
            _ => PhpValue::String(PhpString::from(cell_bytes.to_vec())),
        })
    }

    fn run_param_hook(
        &self,
        native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        bound_param: &mut BoundParam,
        param_event: ParamEvent,
    ) -> Result<(), PdoFailure> {
        let statement_state = &self.statement_state;
        if self.placeholder_support == PLACEHOLDER_NAMED && bound_param.is_param {
            match param_event {
                ParamEvent::Normalize => {
                    if let Some(param_name) = bound_param.param_name.clone() {
                        let name_bytes = param_name.get_byte_slice();
                        if name_bytes.first() == Some(&b'$') {
                            bound_param.param_number = parse_c_long(&name_bytes[1..]);
                        } else {
                            let mapped_name = statement_state.param_map_items.as_ref().and_then(
                                |param_map_items| {
                                    sql_parser::find_map_value(
                                        param_map_items,
                                        &ParamMapKey::Name(param_name.clone()),
                                    )
                                },
                            );
                            match mapped_name {
                                Some(mapped_name) => {
                                    bound_param.param_number =
                                        parse_c_long(&mapped_name.get_byte_slice()[1..]) - 1;
                                }
                                None => {
                                    return Err(statement_state.pgsql_link.record_error(
                                        0,
                                        Some(b"HY093"),
                                        Some(name_bytes),
                                    ));
                                }
                            }
                        }
                    }
                    Ok(())
                }
                ParamEvent::Alloc => {
                    let Some(param_map_items) = &statement_state.param_map_items else {
                        return Ok(());
                    };
                    if sql_parser::find_map_value(
                        param_map_items,
                        &ParamMapKey::Position(bound_param.param_number),
                    )
                    .is_none()
                    {
                        return Err(statement_state.pgsql_link.record_error(
                            0,
                            Some(b"HY093"),
                            Some(b"parameter was not defined"),
                        ));
                    }
                    Ok(())
                }
                ParamEvent::ExecPre => self.bind_native_param(native_context, bound_param),
                _ => Ok(()),
            }
        } else {
            if bound_param.is_param
                && param_event == ParamEvent::Normalize
                && bound_param.param_type & !PARAM_FLAG_MASK == PARAM_BOOL
                && bound_param.param_type & PARAM_INPUT_OUTPUT != PARAM_INPUT_OUTPUT
            {
                let is_true = native_context.convert_to_bool(&bound_param.read_param_value());
                bound_param.param_type = PARAM_STR;
                bound_param.param_value = PhpValue::from(if is_true { "t" } else { "f" });
            }
            Ok(())
        }
    }

    fn has_param_hook(&self) -> bool {
        true
    }

    fn get_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        attribute_id: i64,
    ) -> Option<Result<Option<PhpValue>, PdoFailure>> {
        if attribute_id != ATTR_RESULT_MEMORY_SIZE {
            return Some(Ok(None));
        }
        let statement_state = &self.statement_state;
        if statement_core.is_executed {
            let result_pointer = statement_state.result_pointer.get();
            let memory_size = if result_pointer.is_null() {
                0
            } else {
                // SAFETY: the result is libpq's.
                unsafe { ffi::PQresultMemorySize(result_pointer) }
            };
            return Some(Ok(Some(PhpValue::Int(memory_size as i64))));
        }
        let error_message = format!(
            "statement '{}' has not been executed yet",
            statement_state
                .statement_name
                .as_deref()
                .unwrap_or("(null)")
        );
        if let PdoFailure::SqlState(sqlstate_code) = statement_state.pgsql_link.record_error(
            0,
            Some(b"HY000"),
            Some(error_message.as_bytes()),
        ) {
            statement_core.error_code = sqlstate_code;
        }
        Some(Ok(Some(PhpValue::Null)))
    }

    fn read_column_meta(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Option<Result<PhpArray, PdoFailure>> {
        let statement_state = &self.statement_state;
        let result_pointer = statement_state.result_pointer.get();
        if result_pointer.is_null() || column_number >= statement_core.column_count {
            return Some(Err(PdoFailure::Quiet));
        }
        let column_type = statement_state
            .column_type_items
            .borrow()
            .get(column_number as usize)
            .copied()
            .unwrap_or(0);
        let mut column_meta = PhpArray::create_empty();
        let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
            column_meta.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
        };
        set_entry("pgsql:oid", PhpValue::Int(i64::from(column_type)));
        // SAFETY: the result is libpq's; libpq checks the index.
        let table_oid = unsafe { ffi::PQftable(result_pointer, column_number as c_int) };
        set_entry("pgsql:table_oid", PhpValue::Int(i64::from(table_oid)));
        if let Some(table_name) = self.find_table_name(table_oid) {
            set_entry("table", PhpValue::String(PhpString::from(table_name)));
        }
        let native_type: Option<Vec<u8>> = match column_type {
            BOOL_OID => Some(b"bool".to_vec()),
            BYTEA_OID => Some(b"bytea".to_vec()),
            INT8_OID => Some(b"int8".to_vec()),
            INT2_OID => Some(b"int2".to_vec()),
            INT4_OID => Some(b"int4".to_vec()),
            FLOAT4_OID => Some(b"float4".to_vec()),
            FLOAT8_OID => Some(b"float8".to_vec()),
            TEXT_OID => Some(b"text".to_vec()),
            VARCHAR_OID => Some(b"varchar".to_vec()),
            DATE_OID => Some(b"date".to_vec()),
            TIMESTAMP_OID => Some(b"timestamp".to_vec()),
            _ => {
                let type_query = format!("SELECT TYPNAME FROM PG_TYPE WHERE OID={column_type}");
                let type_result = statement_state
                    .pgsql_link
                    .execute_query(type_query.as_bytes());
                // SAFETY: libpq takes a null result; cleared once.
                unsafe {
                    let type_name = if ffi::PQresultStatus(type_result) == ffi::PGRES_TUPLES_OK
                        && ffi::PQntuples(type_result) == 1
                    {
                        read_c_bytes(ffi::PQgetvalue(type_result, 0, 0))
                    } else {
                        None
                    };
                    ffi::PQclear(type_result);
                    type_name
                }
            }
        };
        if let Some(native_type) = native_type {
            set_entry(
                "native_type",
                PhpValue::String(PhpString::from(native_type)),
            );
        }
        let pdo_type = match column_type {
            BOOL_OID => PARAM_BOOL,
            INT2_OID | INT4_OID | INT8_OID => PARAM_INT,
            OID_OID | BYTEA_OID => PARAM_LOB,
            _ => PARAM_STR,
        };
        set_entry("pdo_type", PhpValue::Int(pdo_type));
        Some(Ok(column_meta))
    }

    fn close_cursor(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
    ) -> Option<Result<(), PdoFailure>> {
        Some(Ok(()))
    }

    fn take_param_map_items(&self) -> Option<ParamMapItems> {
        self.pending_param_map.borrow_mut().take()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// php-src's float columns: `Infinity`, `-Infinity`, `NaN` or
/// `zend_strtod()`.
fn parse_float_text(float_text: &[u8]) -> f64 {
    let is_prefix_of = |known_text: &[u8]| known_text.starts_with(float_text);
    if is_prefix_of(b"Infinity") {
        return f64::INFINITY;
    }
    if is_prefix_of(b"-Infinity") {
        return f64::NEG_INFINITY;
    }
    if is_prefix_of(b"NaN") {
        return f64::NAN;
    }
    let float_text = String::from_utf8_lossy(float_text);
    let trimmed_text = float_text.trim_start();
    let mut prefix_end = 0;
    for (char_index, text_char) in trimmed_text.char_indices() {
        let is_float_char = text_char.is_ascii_digit()
            || matches!(text_char, '.' | 'e' | 'E')
            || (matches!(text_char, '-' | '+')
                && (char_index == 0
                    || matches!(trimmed_text.as_bytes()[char_index - 1], b'e' | b'E')));
        if !is_float_char {
            break;
        }
        prefix_end = char_index + text_char.len_utf8();
    }
    let mut prefix_text = &trimmed_text[..prefix_end];
    while !prefix_text.is_empty() {
        if let Ok(float_value) = prefix_text.parse::<f64>() {
            return float_value;
        }
        prefix_text = &prefix_text[..prefix_text.len() - 1];
    }
    0.0
}

/// A stream over a large object (php-src's `pdo_pgsql_lob_stream_ops`).
struct LobStream {
    pgsql_link: Rc<PgsqlLink>,
    object_fd: c_int,
    stream_token: u64,
}

impl NativeStreamBackend for LobStream {
    fn read_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
    ) -> (Option<usize>, bool) {
        // SAFETY: the connection is open; the buffer has its length.
        let read_count = unsafe {
            ffi::lo_read(
                self.pgsql_link.connection_pointer,
                self.object_fd,
                read_buffer.as_mut_ptr().cast(),
                read_buffer.len(),
            )
        };
        (usize::try_from(read_count).ok(), false)
    }

    fn write_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize> {
        // SAFETY: the connection is open; the bytes have their length.
        let written_count = unsafe {
            ffi::lo_write(
                self.pgsql_link.connection_pointer,
                self.object_fd,
                written_bytes.as_ptr().cast(),
                written_bytes.len(),
            )
        };
        usize::try_from(written_count).ok()
    }

    fn seek_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64> {
        // SAFETY: the connection is open.
        let new_position = unsafe {
            ffi::lo_lseek64(
                self.pgsql_link.connection_pointer,
                self.object_fd,
                seek_offset,
                seek_whence as c_int,
            )
        };
        (new_position >= 0).then_some(new_position)
    }

    fn flush_native(&mut self, _native_context: &mut dyn NativeContext) -> bool {
        true
    }

    fn close_native(&mut self, _native_context: &mut dyn NativeContext) {
        if self.object_fd >= 0 {
            // SAFETY: the connection is open; closed once.
            unsafe { ffi::lo_close(self.pgsql_link.connection_pointer, self.object_fd) };
            self.object_fd = -1;
        }
        let stream_token = self.stream_token;
        self.pgsql_link
            .lob_stream_items
            .borrow_mut()
            .retain(|stream_entry| stream_entry.stream_token != stream_token);
    }
}

/// php-src's `pdo_pgsql_create_lob_stream()`.
fn create_lob_stream(
    pgsql_link: &Rc<PgsqlLink>,
    object_fd: c_int,
    object_id: ffi::Oid,
) -> PhpValue {
    let stream_token = pgsql_link.next_stream_token.get() + 1;
    pgsql_link.next_stream_token.set(stream_token);
    let stream_resource = register_native_stream(
        NativeStreamOpening {
            stream_backend: Box::new(LobStream {
                pgsql_link: pgsql_link.clone(),
                object_fd,
                stream_token,
            }),
            stream_type: "pdo_pgsql lob stream",
            is_unbuffered: false,
            opened_path: None,
        },
        b"r+b",
    );
    pgsql_link
        .lob_stream_items
        .borrow_mut()
        .push(LobStreamEntry {
            stream_token,
            stream_resource: stream_resource.downgrade_handle(),
            object_id,
        });
    PhpValue::Resource(stream_resource)
}

/// The handle and the link of `$this` (php-src's `PDO_CONSTRUCT_CHECK`).
fn read_this_link(
    native_context: &mut dyn NativeContext,
) -> Result<(SharedHandle, Rc<PgsqlLink>), NativeError> {
    let (shared_handle, connection) = pdo_handle::read_this_connection(native_context)?;
    let pgsql_link = connection
        .as_any()
        .downcast_ref::<PgsqlConnection>()
        .map(|pgsql_connection| pgsql_connection.pgsql_link.clone())
        .ok_or_else(|| NativeError::create_throw("Error", "Pdo\\Pgsql object is uninitialized"))?;
    Ok((shared_handle, pgsql_link))
}

/// php-src's `_pdo_pgsql_send_copy_data()`: one row of `COPY ... FROM
/// STDIN`, ended by a newline; false when libpq refuses it.
fn send_copy_line(
    native_context: &mut dyn NativeContext,
    pgsql_link: &PgsqlLink,
    row_value: &PhpValue,
) -> Result<bool, NativeError> {
    let mut line_bytes = native_context
        .convert_to_string(row_value)?
        .get_byte_slice()
        .to_vec();
    if !line_bytes.is_empty() && line_bytes.last() != Some(&b'\n') {
        line_bytes.push(b'\n');
    }
    // SAFETY: the connection is open; the bytes have their length.
    let put_result = unsafe {
        ffi::PQputCopyData(
            pgsql_link.connection_pointer,
            line_bytes.as_ptr().cast(),
            line_bytes.len() as c_int,
        )
    };
    Ok(put_result == 1)
}

/// php-src's `PDO_HANDLE_DBH_ERR()` after a driver error, then `false`.
fn report_link_failure(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    pdo_failure: PdoFailure,
) -> NativeResult {
    pdo_handle::report_handle_failure(native_context, shared_handle, pdo_failure)?;
    Ok(PhpValue::Bool(false))
}

/// The `COPY` query of the copy methods (php-src's pre-9.0 syntax).
fn build_copy_query(
    table_name: &PhpString,
    field_list: Option<&PhpString>,
    is_from_stdin: bool,
    separator_text: &PhpString,
    null_text: &PhpString,
) -> Vec<u8> {
    let mut query_bytes = b"COPY ".to_vec();
    query_bytes.extend_from_slice(cut_at_nul(table_name.get_byte_slice()));
    if let Some(field_list) = field_list {
        query_bytes.extend_from_slice(b" (");
        query_bytes.extend_from_slice(cut_at_nul(field_list.get_byte_slice()));
        query_bytes.push(b')');
    }
    query_bytes.extend_from_slice(if is_from_stdin {
        b" FROM STDIN WITH DELIMITER E'"
    } else {
        b" TO STDIN WITH DELIMITER E'"
    });
    query_bytes.push(
        separator_text
            .get_byte_slice()
            .first()
            .copied()
            .unwrap_or(b'\t'),
    );
    query_bytes.extend_from_slice(b"' NULL AS E'");
    if null_text.is_empty() {
        query_bytes.extend_from_slice(b"\\\\N");
    } else {
        query_bytes.extend_from_slice(cut_at_nul(null_text.get_byte_slice()));
    }
    query_bytes.push(b'\'');
    query_bytes
}

/// The separator, null text and field list arguments of a copy method,
/// from `first_index`.
fn read_copy_arguments(
    native_context: &mut dyn NativeContext,
    first_index: usize,
) -> (PhpString, PhpString, Option<PhpString>) {
    (
        native_context.read_string_argument(first_index),
        native_context.read_string_argument(first_index + 1),
        native_context.read_optional_string_argument(first_index + 2),
    )
}

/// Throws away the results left on the connection.
fn discard_results(pgsql_link: &PgsqlLink) {
    loop {
        // SAFETY: the connection is open; cleared once.
        let result_pointer = unsafe { ffi::PQgetResult(pgsql_link.connection_pointer) };
        if result_pointer.is_null() {
            break;
        }
        // SAFETY: as above.
        unsafe { ffi::PQclear(result_pointer) };
    }
}

/// Starts a `COPY`: true when the server waits for (or sends) the data;
/// otherwise the error is recorded.
fn start_copy(
    native_context: &mut dyn NativeContext,
    pgsql_link: &PgsqlLink,
    copy_query: &[u8],
    expected_status: ffi::ExecStatusType,
) -> Result<Result<(), PdoFailure>, NativeError> {
    discard_results(pgsql_link);
    let result_pointer = pgsql_link.execute_query(copy_query);
    pgsql_link.flush_notices(native_context)?;
    // SAFETY: libpq takes a null result.
    let result_status = unsafe { ffi::PQresultStatus(result_pointer) };
    let start_result = if !result_pointer.is_null() && result_status == expected_status {
        Ok(())
    } else {
        let sql_state = read_sql_state(result_pointer);
        Err(pgsql_link.record_error(
            i64::from(ffi::PGRES_FATAL_ERROR),
            sql_state.as_deref(),
            None,
        ))
    };
    // SAFETY: cleared once (libpq takes null).
    unsafe { ffi::PQclear(result_pointer) };
    Ok(start_result)
}

/// Ends a `COPY ... FROM STDIN`: whether every result is a success.
fn finish_copy_in(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    pgsql_link: &PgsqlLink,
) -> NativeResult {
    // SAFETY: the connection is open.
    if unsafe { ffi::PQputCopyEnd(pgsql_link.connection_pointer, ptr::null()) } != 1 {
        let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
        return report_link_failure(native_context, shared_handle, pdo_failure);
    }
    let mut has_failed = false;
    let mut last_failure = None;
    loop {
        // SAFETY: the connection is open.
        let result_pointer = unsafe { ffi::PQgetResult(pgsql_link.connection_pointer) };
        if result_pointer.is_null() {
            break;
        }
        // SAFETY: the result is libpq's.
        if unsafe { ffi::PQresultStatus(result_pointer) } != ffi::PGRES_COMMAND_OK {
            let sql_state = read_sql_state(result_pointer);
            last_failure = Some(pgsql_link.record_error(
                i64::from(ffi::PGRES_FATAL_ERROR),
                sql_state.as_deref(),
                None,
            ));
            has_failed = true;
        }
        // SAFETY: cleared once.
        unsafe { ffi::PQclear(result_pointer) };
    }
    pgsql_link.flush_notices(native_context)?;
    if let Some(PdoFailure::SqlState(sqlstate_code)) = last_failure {
        shared_handle.borrow_mut().error_code = sqlstate_code;
    }
    if shared_handle.borrow().error_code != pdo_handle::ERR_NONE {
        pdo_handle::handle_error(native_context, shared_handle, None)?;
    }
    Ok(PhpValue::Bool(!has_failed))
}

/// `Pdo\Pgsql::copyFromArray()`.
fn run_copy_from_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let table_name = native_context.read_string_argument(0);
    // An array, or (`PDO::pgsqlCopyFromArray()`) a Traversable.
    let row_source = native_context.read_argument(1).resolve_reference();
    let (separator_text, null_text, field_list) = read_copy_arguments(native_context, 2);
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let copy_query = build_copy_query(
        &table_name,
        field_list.as_ref(),
        true,
        &separator_text,
        &null_text,
    );
    if let Err(pdo_failure) =
        start_copy(native_context, &pgsql_link, &copy_query, ffi::PGRES_COPY_IN)?
    {
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    }
    let is_sent = match &row_source {
        PhpValue::Object(row_object) => {
            let row_iterator = native_context.resolve_iterator(row_object)?;
            native_context.call_method(&row_iterator, "rewind", Vec::new())?;
            let mut is_sent = true;
            loop {
                let valid_value = native_context.call_method(&row_iterator, "valid", Vec::new())?;
                if !native_context.convert_to_bool(&valid_value) {
                    break;
                }
                let row_value = native_context.call_method(&row_iterator, "current", Vec::new())?;
                if !send_copy_line(native_context, &pgsql_link, &row_value)? {
                    is_sent = false;
                    break;
                }
                native_context.call_method(&row_iterator, "next", Vec::new())?;
            }
            is_sent
        }
        _ => {
            let row_items = native_context.read_array_argument(1);
            let mut is_sent = true;
            for (_, row_value) in row_items.iterate_entry_items() {
                if !send_copy_line(native_context, &pgsql_link, &row_value.resolve_reference())? {
                    is_sent = false;
                    break;
                }
            }
            is_sent
        }
    };
    if !is_sent {
        let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    }
    finish_copy_in(native_context, &shared_handle, &pgsql_link)
}

/// The ValueError of a path argument with a NUL byte (php-src's `p`).
fn check_path_argument(
    native_context: &mut dyn NativeContext,
    path_name: &PhpString,
) -> Result<(), NativeError> {
    if path_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "filename",
            "must not contain any null bytes",
        ));
    }
    Ok(())
}

/// Opens a file for the copy methods, without warnings.
fn open_copy_file(
    native_context: &mut dyn NativeContext,
    path_name: &PhpString,
    mode_bytes: &[u8],
) -> Result<Option<Rc<PhpStream>>, NativeError> {
    let Some(stream_resource) = open_stream(
        native_context,
        path_name.get_byte_slice(),
        mode_bytes,
        StreamOpenFlag {
            use_include_path: false,
            report_errors: false,
            is_for_include: false,
            is_header_only: false,
        },
        None,
    )?
    else {
        return Ok(None);
    };
    Ok(PhpStream::find_resource_stream(&stream_resource))
}

/// `Pdo\Pgsql::copyFromFile()`.
fn run_copy_from_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let table_name = native_context.read_string_argument(0);
    let path_name = native_context.read_string_argument(1);
    check_path_argument(native_context, &path_name)?;
    let (separator_text, null_text, field_list) = read_copy_arguments(native_context, 2);
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let Some(copy_stream) = open_copy_file(native_context, &path_name, b"rb")? else {
        let pdo_failure = pgsql_link.record_error(
            i64::from(ffi::PGRES_FATAL_ERROR),
            None,
            Some(b"Unable to open the file"),
        );
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    };
    let copy_query = build_copy_query(
        &table_name,
        field_list.as_ref(),
        true,
        &separator_text,
        &null_text,
    );
    if let Err(pdo_failure) =
        start_copy(native_context, &pgsql_link, &copy_query, ffi::PGRES_COPY_IN)?
    {
        copy_stream.close_stream(native_context);
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    }
    while let Some(line_bytes) = copy_stream.read_line(native_context, None) {
        // SAFETY: the connection is open; the bytes have their length.
        let put_result = unsafe {
            ffi::PQputCopyData(
                pgsql_link.connection_pointer,
                line_bytes.as_ptr().cast(),
                line_bytes.len() as c_int,
            )
        };
        if put_result != 1 {
            let pdo_failure =
                pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
            copy_stream.close_stream(native_context);
            return report_link_failure(native_context, &shared_handle, pdo_failure);
        }
    }
    copy_stream.close_stream(native_context);
    finish_copy_in(native_context, &shared_handle, &pgsql_link)
}

/// Reads the rows of a `COPY ... TO STDIN`, giving each to `take_row`;
/// `Ok(false)` when a row couldn't be taken.
fn read_copy_rows(
    native_context: &mut dyn NativeContext,
    shared_handle: &SharedHandle,
    pgsql_link: &PgsqlLink,
    take_row: &mut dyn FnMut(&mut dyn NativeContext, &[u8]) -> bool,
) -> Result<Option<NativeResult>, NativeError> {
    loop {
        let mut copy_buffer: *mut c_char = ptr::null_mut();
        // SAFETY: the connection is open; the buffer is freed.
        let byte_count =
            unsafe { ffi::PQgetCopyData(pgsql_link.connection_pointer, &mut copy_buffer, 0) };
        if byte_count == -1 {
            break;
        }
        if byte_count > 0 {
            // SAFETY: libpq made `byte_count` bytes.
            let row_bytes = unsafe {
                std::slice::from_raw_parts(copy_buffer.cast::<u8>(), byte_count as usize)
            }
            .to_vec();
            // SAFETY: freed once.
            unsafe { ffi::PQfreemem(copy_buffer.cast()) };
            if !take_row(native_context, &row_bytes) {
                let pdo_failure = pgsql_link.record_error(
                    i64::from(ffi::PGRES_FATAL_ERROR),
                    None,
                    Some(b"Unable to write to file"),
                );
                return Ok(Some(report_link_failure(
                    native_context,
                    shared_handle,
                    pdo_failure,
                )));
            }
        } else {
            let pdo_failure =
                pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
            return Ok(Some(report_link_failure(
                native_context,
                shared_handle,
                pdo_failure,
            )));
        }
    }
    discard_results(pgsql_link);
    pgsql_link.flush_notices(native_context)?;
    Ok(None)
}

/// `Pdo\Pgsql::copyToArray()`.
fn run_copy_to_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let table_name = native_context.read_string_argument(0);
    let (separator_text, null_text, field_list) = read_copy_arguments(native_context, 1);
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let copy_query = build_copy_query(
        &table_name,
        field_list.as_ref(),
        false,
        &separator_text,
        &null_text,
    );
    if let Err(pdo_failure) = start_copy(
        native_context,
        &pgsql_link,
        &copy_query,
        ffi::PGRES_COPY_OUT,
    )? {
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    }
    let mut row_items = PhpArray::create_empty();
    let mut take_row = |_: &mut dyn NativeContext, row_bytes: &[u8]| -> bool {
        let _ = row_items.push_value(PhpValue::String(PhpString::from(row_bytes.to_vec())));
        true
    };
    if let Some(failed_result) =
        read_copy_rows(native_context, &shared_handle, &pgsql_link, &mut take_row)?
    {
        return failed_result;
    }
    Ok(PhpValue::Array(row_items))
}

/// `Pdo\Pgsql::copyToFile()`.
fn run_copy_to_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let table_name = native_context.read_string_argument(0);
    let path_name = native_context.read_string_argument(1);
    check_path_argument(native_context, &path_name)?;
    let (separator_text, null_text, field_list) = read_copy_arguments(native_context, 2);
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    let Some(copy_stream) = open_copy_file(native_context, &path_name, b"wb")? else {
        let pdo_failure = pgsql_link.record_error(
            i64::from(ffi::PGRES_FATAL_ERROR),
            None,
            Some(b"Unable to open the file for writing"),
        );
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    };
    discard_results(&pgsql_link);
    let copy_query = build_copy_query(
        &table_name,
        field_list.as_ref(),
        false,
        &separator_text,
        &null_text,
    );
    if let Err(pdo_failure) = start_copy(
        native_context,
        &pgsql_link,
        &copy_query,
        ffi::PGRES_COPY_OUT,
    )? {
        copy_stream.close_stream(native_context);
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    }
    let mut take_row = |native_context: &mut dyn NativeContext, row_bytes: &[u8]| -> bool {
        copy_stream.write_bytes(native_context, row_bytes) == Some(row_bytes.len())
    };
    let read_result = read_copy_rows(native_context, &shared_handle, &pgsql_link, &mut take_row);
    copy_stream.close_stream(native_context);
    if let Some(failed_result) = read_result? {
        return failed_result;
    }
    Ok(PhpValue::Bool(true))
}

/// `Pdo\Pgsql::escapeIdentifier()`.
fn run_escape_identifier(native_context: &mut dyn NativeContext) -> NativeResult {
    let identifier_text = native_context.read_string_argument(0);
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    // SAFETY: the connection is open; the input has its length.
    let escaped_pointer = unsafe {
        ffi::PQescapeIdentifier(
            pgsql_link.connection_pointer,
            identifier_text.get_byte_slice().as_ptr().cast(),
            identifier_text.get_byte_slice().len(),
        )
    };
    if escaped_pointer.is_null() {
        let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
        pdo_handle::report_handle_failure(native_context, &shared_handle, pdo_failure)?;
        return Ok(PhpValue::Null);
    }
    let escaped_bytes = read_c_bytes(escaped_pointer).unwrap_or_default();
    // SAFETY: freed once.
    unsafe { ffi::PQfreemem(escaped_pointer.cast()) };
    Ok(PhpValue::String(PhpString::from(escaped_bytes)))
}

/// `Pdo\Pgsql::getNotify()`.
fn run_get_notify(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut fetch_mode = native_context
        .read_optional_int_argument(0)
        .unwrap_or(FETCH_USE_DEFAULT);
    let mut timeout_milliseconds = native_context.read_optional_int_argument(1).unwrap_or(0);
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    if fetch_mode == FETCH_USE_DEFAULT {
        fetch_mode = shared_handle.borrow().default_fetch_type;
    }
    if !matches!(fetch_mode, FETCH_BOTH | FETCH_ASSOC | FETCH_NUM) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "fetchMode",
            "must be one of PDO::FETCH_BOTH, PDO::FETCH_ASSOC, or PDO::FETCH_NUM",
        ));
    }
    if timeout_milliseconds < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "timeoutMilliseconds",
            "must be greater than or equal to 0",
        ));
    }
    if timeout_milliseconds > i64::from(i32::MAX) {
        native_context.report_warning(&format!("Timeout was shrunk to {}", i32::MAX));
        timeout_milliseconds = i64::from(i32::MAX);
    }
    let connection_pointer = pgsql_link.connection_pointer;
    // SAFETY: the connection is open.
    if unsafe { ffi::PQconsumeInput(connection_pointer) } == 0 {
        let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
        return report_link_failure(native_context, &shared_handle, pdo_failure);
    }
    // SAFETY: as above.
    let mut notify_pointer = unsafe { ffi::PQnotifies(connection_pointer) };
    if timeout_milliseconds != 0 && notify_pointer.is_null() {
        let mut poll_item = libc::pollfd {
            // SAFETY: as above.
            fd: unsafe { ffi::PQsocket(connection_pointer) },
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        unsafe { libc::poll(&mut poll_item, 1, timeout_milliseconds as c_int) };
        // SAFETY: the connection is open.
        if unsafe { ffi::PQconsumeInput(connection_pointer) } == 0 {
            let pdo_failure =
                pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
            return report_link_failure(native_context, &shared_handle, pdo_failure);
        }
        // SAFETY: as above.
        notify_pointer = unsafe { ffi::PQnotifies(connection_pointer) };
    }
    pgsql_link.flush_notices(native_context)?;
    if notify_pointer.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: libpq's notification, freed below.
    let (channel_name, backend_pid, payload_text) = unsafe {
        let notify_item = &*notify_pointer;
        (
            read_c_bytes(notify_item.relname).unwrap_or_default(),
            notify_item.be_pid,
            read_c_bytes(notify_item.extra).filter(|payload_text| !payload_text.is_empty()),
        )
    };
    // SAFETY: freed once.
    unsafe { ffi::PQfreemem(notify_pointer.cast()) };
    let mut notify_array = PhpArray::create_empty();
    if fetch_mode == FETCH_NUM || fetch_mode == FETCH_BOTH {
        notify_array.set_value(
            ArrayKey::Int(0),
            PhpValue::String(PhpString::from(channel_name.clone())),
        );
        notify_array.set_value(ArrayKey::Int(1), PhpValue::Int(i64::from(backend_pid)));
        if let Some(payload_text) = &payload_text {
            notify_array.set_value(
                ArrayKey::Int(2),
                PhpValue::String(PhpString::from(payload_text.clone())),
            );
        }
    }
    if fetch_mode == FETCH_ASSOC || fetch_mode == FETCH_BOTH {
        notify_array.set_value(
            ArrayKey::String(PhpString::from("message")),
            PhpValue::String(PhpString::from(channel_name)),
        );
        notify_array.set_value(
            ArrayKey::String(PhpString::from("pid")),
            PhpValue::Int(i64::from(backend_pid)),
        );
        if let Some(payload_text) = payload_text {
            notify_array.set_value(
                ArrayKey::String(PhpString::from("payload")),
                PhpValue::String(PhpString::from(payload_text)),
            );
        }
    }
    Ok(PhpValue::Array(notify_array))
}

/// `Pdo\Pgsql::getPid()`.
fn run_get_pid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, pgsql_link) = read_this_link(native_context)?;
    // SAFETY: the connection is open.
    Ok(PhpValue::Int(i64::from(unsafe {
        ffi::PQbackendPID(pgsql_link.connection_pointer)
    })))
}

/// `Pdo\Pgsql::lobCreate()`.
fn run_lob_create(native_context: &mut dyn NativeContext) -> NativeResult {
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    // SAFETY: the connection is open.
    let object_id = unsafe {
        ffi::lo_creat(
            pgsql_link.connection_pointer,
            ffi::INV_READ | ffi::INV_WRITE,
        )
    };
    pgsql_link.flush_notices(native_context)?;
    if object_id != ffi::INVALID_OID {
        return Ok(PhpValue::from(object_id.to_string().as_str()));
    }
    let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
    report_link_failure(native_context, &shared_handle, pdo_failure)
}

/// `Pdo\Pgsql::lobOpen()`.
fn run_lob_open(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_text = native_context.read_string_argument(0);
    let mode_text = native_context
        .read_optional_string_argument(1)
        .unwrap_or_else(|| PhpString::from("rb"));
    let object_id = parse_object_id(object_text.get_byte_slice());
    let open_mode = if cut_at_nul(mode_text.get_byte_slice())
        .iter()
        .any(|mode_byte| matches!(mode_byte, b'+' | b'w'))
    {
        ffi::INV_READ | ffi::INV_WRITE
    } else {
        ffi::INV_READ
    };
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    // SAFETY: the connection is open.
    let object_fd = unsafe { ffi::lo_open(pgsql_link.connection_pointer, object_id, open_mode) };
    pgsql_link.flush_notices(native_context)?;
    if object_fd >= 0 {
        return Ok(create_lob_stream(&pgsql_link, object_fd, object_id));
    }
    let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
    report_link_failure(native_context, &shared_handle, pdo_failure)
}

/// `Pdo\Pgsql::lobUnlink()`.
fn run_lob_unlink(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_text = native_context.read_string_argument(0);
    let object_id = parse_object_id(object_text.get_byte_slice());
    let (shared_handle, pgsql_link) = read_this_link(native_context)?;
    shared_handle.borrow_mut().clear_error();
    // SAFETY: the connection is open.
    let unlink_result = unsafe { ffi::lo_unlink(pgsql_link.connection_pointer, object_id) };
    pgsql_link.flush_notices(native_context)?;
    if unlink_result == 1 {
        return Ok(PhpValue::Bool(true));
    }
    let pdo_failure = pgsql_link.record_error(i64::from(ffi::PGRES_FATAL_ERROR), None, None);
    report_link_failure(native_context, &shared_handle, pdo_failure)
}

/// `Pdo\Pgsql::setNoticeCallback()`.
fn run_set_notice_callback(native_context: &mut dyn NativeContext) -> NativeResult {
    let notice_callback = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Null => None,
        callable_value => Some(callable_value),
    };
    let (_, pgsql_link) = read_this_link(native_context)?;
    *pgsql_link.notice_callback.borrow_mut() = notice_callback;
    Ok(PhpValue::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trim_error_message_drops_line_breaks() {
        assert_eq!(trim_error_message(b"ERROR:  oops\n"), b"ERROR:  oops");
        assert_eq!(trim_error_message(b"failed\n."), b"failed");
        assert_eq!(trim_error_message(b""), b"");
        assert_eq!(trim_error_message(b"x"), b"x");
    }

    #[test]
    fn test_escape_credential_escapes_quotes() {
        assert_eq!(escape_credential(b"a'b\\c"), b"a\\'b\\\\c");
    }

    #[test]
    fn test_parse_float_text_reads_special_values() {
        assert_eq!(parse_float_text(b"Infinity"), f64::INFINITY);
        assert_eq!(parse_float_text(b"-Infinity"), f64::NEG_INFINITY);
        assert!(parse_float_text(b"NaN").is_nan());
        assert_eq!(parse_float_text(b"1.5e-05"), 1.5e-05);
    }

    #[test]
    fn test_library_version_is_bundled_libpq() {
        assert_eq!(read_library_version(), "18.6");
    }
}
