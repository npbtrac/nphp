//! The `pdo_mysql` driver and the `Pdo\Mysql` class, ported from
//! php-src's `ext/pdo_mysql` (`mysql_driver.c`, `mysql_statement.c`,
//! `pdo_mysql.c`) as it runs on mysqlnd, whose protocol is
//! [`crate::mysql_protocol`]. Also the `mysqlnd` extension module itself,
//! which php loads before `pdo_mysql`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ExtensionModule, IniEntry, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, PhpArray, PhpString, PhpValue,
};

use crate::mysql_charset;
use crate::mysql_protocol::{
    self, CR_COMMANDS_OUT_OF_SYNC, CR_PARAMS_NOT_BOUND, CellValue, ConnectSetting, ErrorInfo,
    FieldInfo, MysqlSession, ParamValue, PreparedInfo, ResultHeader,
};
use crate::pdo_driver::{
    ATTR_AUTOCOMMIT, ATTR_CLIENT_VERSION, ATTR_CONNECTION_STATUS, ATTR_DEFAULT_STR_PARAM,
    ATTR_EMULATE_PREPARES, ATTR_FETCH_TABLE_NAMES, ATTR_MAX_COLUMN_LEN, ATTR_SERVER_INFO,
    ATTR_SERVER_VERSION, ATTR_STRINGIFY_FETCHES, ATTR_TIMEOUT, BoundParam, CASE_NATURAL,
    ColumnInfo, ConnectRequest, ConnectionSetting, ERRMODE_EXCEPTION, HandleView, PARAM_FLAG_MASK,
    PARAM_INT, PARAM_LOB, PARAM_NULL, PARAM_STMT, PARAM_STR, PARAM_STR_CHAR, PARAM_STR_NATL,
    PLACEHOLDER_NONE, PLACEHOLDER_POSITIONAL, ParamEvent, PdoConnection, PdoDriverEntry,
    PdoFailure, PdoStatementDriver, ScannerKind, StatementCore, parse_data_source, read_bool_param,
    read_long_param, read_option_int, read_option_string,
};
use crate::pdo_handle;
use crate::sql_parser::{self, ParamMapItems, ParseFailure, ParseOutcome, ParseRequest};

/// The `mysqlnd` extension: the client library, with no functions of its
/// own.
pub static MYSQLND_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "mysqlnd",
    extension_version: CLIENT_VERSION,
    stub_source: include_str!("mysqlnd.stub.php"),
    function_items: &[],
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: MYSQLND_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
};

/// The `pdo_mysql` extension.
pub static PDO_MYSQL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "pdo_mysql",
    extension_version: "8.5.13",
    stub_source: include_str!("pdo_mysql.stub.php"),
    function_items: &[],
    method_items: MYSQL_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: &[IniEntry {
        setting_name: "pdo_mysql.default_socket",
        default_value: "/var/run/mysqld/mysqld.sock",
        check_value: None,
        setting_deprecation: None,
    }],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
};

/// The driver (php-src's `pdo_mysql_driver`).
pub static MYSQL_DRIVER_ENTRY: PdoDriverEntry = PdoDriverEntry {
    driver_name: "mysql",
    specific_class_name: "Pdo\\Mysql",
    open_connection: open_mysql_connection,
    legacy_method_module: None,
};

/// `mysqlnd_get_client_info()`.
const CLIENT_VERSION: &str = "mysqlnd 8.5.13";

/// `Pdo\Mysql`'s attributes (php-src's `pdo_mysql_attr`).
const ATTR_USE_BUFFERED_QUERY: i64 = 1000;
const ATTR_LOCAL_INFILE: i64 = 1001;
const ATTR_INIT_COMMAND: i64 = 1002;
const ATTR_FOUND_ROWS: i64 = 1004;
const ATTR_IGNORE_SPACE: i64 = 1005;
const ATTR_SSL_KEY: i64 = 1006;
const ATTR_SSL_CERT: i64 = 1007;
const ATTR_SSL_CA: i64 = 1008;
const ATTR_SSL_CAPATH: i64 = 1009;
const ATTR_SSL_CIPHER: i64 = 1010;
const ATTR_SERVER_PUBLIC_KEY: i64 = 1011;
const ATTR_MULTI_STATEMENTS: i64 = 1012;
const ATTR_SSL_VERIFY_SERVER_CERT: i64 = 1013;
const ATTR_LOCAL_INFILE_DIRECTORY: i64 = 1014;

/// The parameter events pdo_mysql skips (`skip_param_evt`).
const SKIPPED_PARAM_EVENTS: u8 = (1 << ParamEvent::Free as u8)
    | (1 << ParamEvent::ExecPost as u8)
    | (1 << ParamEvent::FetchPre as u8)
    | (1 << ParamEvent::FetchPost as u8)
    | (1 << ParamEvent::Normalize as u8);

const MYSQL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] =
    &[("Pdo\\Mysql", "getWarningCount", run_get_warning_count)];

/// mysqlnd's settings (`mysqlnd.c`'s `PHP_INI_BEGIN`).
const MYSQLND_INI_ITEMS: &[IniEntry] = &[
    create_ini_entry("mysqlnd.collect_statistics", "1"),
    create_ini_entry("mysqlnd.collect_memory_statistics", "0"),
    create_ini_entry("mysqlnd.debug", ""),
    create_ini_entry("mysqlnd.trace_alloc", ""),
    create_ini_entry("mysqlnd.net_cmd_buffer_size", "4096"),
    create_ini_entry("mysqlnd.net_read_buffer_size", "32768"),
    create_ini_entry("mysqlnd.net_read_timeout", "86400"),
    create_ini_entry("mysqlnd.log_mask", "0"),
    create_ini_entry("mysqlnd.mempool_default_size", "16000"),
    create_ini_entry("mysqlnd.sha256_server_public_key", ""),
];

const fn create_ini_entry(setting_name: &'static str, default_value: &'static str) -> IniEntry {
    IniEntry {
        setting_name,
        default_value,
        check_value: None,
        setting_deprecation: None,
    }
}

/// The connection and pdo_mysql's handle data (php-src's
/// `pdo_mysql_db_handle`), shared by the connection and its statements.
struct MysqlLink {
    mysql_session: RefCell<MysqlSession>,
    /// `einfo`: the connection's last error (number 0 when none).
    error_info: RefCell<ErrorInfo>,
    is_buffered: Cell<bool>,
    is_emulated: Cell<bool>,
    is_fetch_table_names: Cell<bool>,
    is_national_default: Cell<bool>,
    /// `dbh->auto_commit`, which pdo_mysql keeps itself.
    is_auto_commit: Cell<bool>,
    is_local_infile: bool,
    local_infile_directory: Option<PhpString>,
}

impl MysqlLink {
    /// php-src's `pdo_mysql_error()`: copies the session's error into
    /// `error_info` (with pdo_mysql's own texts) and gives its SQLSTATE.
    fn record_error(&self, error_info: &RefCell<ErrorInfo>) -> PdoFailure {
        let mysql_session = self.mysql_session.borrow();
        let mut session_error = mysql_session.error_info.clone();
        if session_error.error_number == 0 {
            *error_info.borrow_mut() = ErrorInfo::default();
            return PdoFailure::SqlState(pdo_handle::ERR_NONE.to_string());
        }
        if session_error.error_number == CR_COMMANDS_OUT_OF_SYNC {
            session_error.error_message = if mysql_session.has_more_results() {
                b"Cannot execute queries while there are pending result sets. Consider unsetting the previous PDOStatement or calling PDOStatement::closeCursor()".to_vec()
            } else {
                b"Cannot execute queries while other unbuffered queries are active.  Consider using PDOStatement::fetchAll().  Alternatively, if your code is only ever going to run against mysql, you may enable query buffering by setting the Pdo\\Mysql::ATTR_USE_BUFFERED_QUERY attribute.".to_vec()
            };
        }
        let sql_state = session_error.sql_state.clone();
        *error_info.borrow_mut() = session_error;
        PdoFailure::SqlState(sql_state)
    }

    /// The connection's error (`pdo_mysql_error(dbh)`).
    fn record_link_error(&self) -> PdoFailure {
        self.record_error(&self.error_info)
    }

    /// php-src's `mysql_handle_doer()`: the affected rows, -1 on an error.
    fn execute_doer(&self, query_bytes: &[u8]) -> Result<i64, PdoFailure> {
        let query_result = self.mysql_session.borrow_mut().send_query(query_bytes);
        match query_result {
            Err(_) => Err(self.record_link_error()),
            Ok(ResultHeader::ResultSet(_)) => {
                // A result set: mysqlnd's affected rows are -1 and no error,
                // so the rows stay to be read.
                let _ = self.record_link_error();
                Ok(0)
            }
            Ok(ResultHeader::Upsert) => {
                let affected_rows = self.mysql_session.borrow().affected_rows.unwrap_or(0);
                loop {
                    let next_result = {
                        let mut mysql_session = self.mysql_session.borrow_mut();
                        if !mysql_session.has_more_results() {
                            break;
                        }
                        match mysql_session.move_next_result() {
                            Ok(Some(ResultHeader::ResultSet(_))) => {
                                mysql_session.skip_rows().map(|_| true)
                            }
                            Ok(Some(ResultHeader::Upsert)) => Ok(true),
                            Ok(None) => Ok(false),
                            Err(command_failed) => Err(command_failed),
                        }
                    };
                    match next_result {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(_) => return Err(self.record_link_error()),
                    }
                }
                Ok(i64::from(affected_rows as i32))
            }
        }
    }

    /// A query whose result doesn't matter (`COMMIT`, `SET AUTOCOMMIT`).
    fn run_simple_query(&self, query_bytes: &[u8]) -> Result<(), PdoFailure> {
        let query_result = self
            .mysql_session
            .borrow_mut()
            .run_discarded_query(query_bytes);
        query_result.map_err(|_| self.record_link_error())
    }
}

/// php-src's `pdo_mysql_handle_factory()`.
fn open_mysql_connection(
    native_context: &mut dyn NativeContext,
    connect_request: &ConnectRequest<'_>,
) -> Result<Box<dyn PdoConnection>, NativeError> {
    let option_map = connect_request.driver_option_map;
    let mut connect_flags = mysql_protocol::CLIENT_MULTI_RESULTS;
    if option_map.is_none()
        || read_option_int(native_context, option_map, ATTR_MULTI_STATEMENTS, 1) != 0
    {
        connect_flags |= mysql_protocol::CLIENT_MULTI_STATEMENTS;
    }
    let source_item_map = parse_data_source(
        &connect_request.data_source,
        &[
            "charset",
            "dbname",
            "host",
            "port",
            "unix_socket",
            "user",
            "password",
        ],
    );
    let mut is_buffered = true;
    let mut is_emulated = true;
    let mut is_national_default = false;
    let mut is_local_infile = false;
    let mut local_infile_directory = None;
    let mut connect_setting = ConnectSetting::default();
    if option_map.is_some() {
        let connect_timeout = read_option_int(native_context, option_map, ATTR_TIMEOUT, 30);
        is_buffered = read_option_int(native_context, option_map, ATTR_USE_BUFFERED_QUERY, 1) != 0;
        is_emulated = read_option_int(native_context, option_map, ATTR_EMULATE_PREPARES, 1) != 0;
        is_national_default =
            read_option_int(native_context, option_map, ATTR_DEFAULT_STR_PARAM, 0)
                == PARAM_STR_NATL;
        if read_option_int(native_context, option_map, ATTR_FOUND_ROWS, 0) != 0 {
            connect_flags |= mysql_protocol::CLIENT_FOUND_ROWS;
        }
        if read_option_int(native_context, option_map, ATTR_IGNORE_SPACE, 0) != 0 {
            connect_flags |= mysql_protocol::CLIENT_IGNORE_SPACE;
        }
        connect_setting.connect_timeout = Some(connect_timeout.max(0) as u64);
        if read_option_int(native_context, option_map, ATTR_LOCAL_INFILE, 0) != 0 {
            is_local_infile = true;
        }
        // mysqlnd keeps no directory for an empty one.
        local_infile_directory =
            read_option_string(native_context, option_map, ATTR_LOCAL_INFILE_DIRECTORY)?
                .filter(|infile_directory| !infile_directory.is_empty());
        if let Some(init_command) =
            read_option_string(native_context, option_map, ATTR_INIT_COMMAND)?
        {
            connect_setting
                .init_command_items
                .push(init_command.get_byte_slice().to_vec());
        }
        // mysql_ssl_set(): any of these asks the server for TLS.
        let tls_setting = &mut connect_setting.tls_setting;
        for (ssl_attribute, option_slot) in [
            (ATTR_SSL_KEY, &mut tls_setting.key_path),
            (ATTR_SSL_CERT, &mut tls_setting.cert_path),
            (ATTR_SSL_CA, &mut tls_setting.ca_file_path),
            (ATTR_SSL_CAPATH, &mut tls_setting.ca_directory_path),
            (ATTR_SSL_CIPHER, &mut tls_setting.cipher_list),
        ] {
            *option_slot = read_option_string(native_context, option_map, ssl_attribute)?
                .map(|option_text| option_text.get_byte_slice().to_vec());
        }
        if tls_setting.has_tls_option() {
            connect_flags |= mysql_protocol::CLIENT_SSL;
            // The defaults of ext/openssl's stream transport.
            for (ini_name, default_slot) in [
                ("openssl.cafile", &mut tls_setting.default_ca_file),
                ("openssl.capath", &mut tls_setting.default_ca_directory),
            ] {
                *default_slot = native_context
                    .read_ini_value(ini_name)
                    .map(|ini_value| ini_value.get_byte_slice().to_vec());
            }
        }
        if let Some(key_path) =
            read_option_string(native_context, option_map, ATTR_SERVER_PUBLIC_KEY)?
        {
            connect_setting.server_public_key = read_public_key(key_path.get_byte_slice());
        }
        let verify_certificate =
            read_option_int(native_context, option_map, ATTR_SSL_VERIFY_SERVER_CERT, -1);
        if verify_certificate != -1 {
            connect_flags |= if verify_certificate != 0 {
                mysql_protocol::CLIENT_SSL_VERIFY_SERVER_CERT
            } else {
                mysql_protocol::CLIENT_ODBC
            };
        }
    }
    let is_stringify = read_option_int(native_context, option_map, ATTR_STRINGIFY_FETCHES, 0) != 0;
    connect_setting.is_int_and_float_native = !is_stringify;
    if let Some(charset_name) = &source_item_map[0] {
        match mysql_charset::find_charset_by_name(charset_name) {
            Some(charset_entry) => connect_setting.charset_entry = Some(charset_entry),
            None => {
                return Err(pdo_handle::create_connect_exception(
                    native_context,
                    i64::from(mysql_protocol::CR_CANT_FIND_CHARSET),
                    "Unknown character set",
                    mysql_protocol::UNKNOWN_SQLSTATE,
                ));
            }
        }
    }
    let host_name = source_item_map[2]
        .clone()
        .unwrap_or_else(|| b"localhost".to_vec());
    connect_setting.database_name = source_item_map[1].clone().unwrap_or_default();
    connect_setting.port_number = match &source_item_map[3] {
        Some(port_text) => parse_c_int(port_text) as u32,
        None => 3306,
    };
    if host_name == b"localhost" {
        connect_setting.socket_path = match &source_item_map[4] {
            Some(socket_path) => Some(socket_path.clone()),
            None => native_context
                .read_ini_value("pdo_mysql.default_socket")
                .map(|socket_path| socket_path.get_byte_slice().to_vec())
                .filter(|socket_path| !socket_path.is_empty()),
        };
    }
    connect_setting.user_name = connect_request
        .user_name
        .clone()
        .or_else(|| source_item_map[5].clone())
        .unwrap_or_default();
    connect_setting.password_bytes = connect_request
        .password_text
        .clone()
        .or_else(|| source_item_map[6].clone())
        .unwrap_or_default();
    if connect_setting.server_public_key.is_none()
        && let Some(key_path) = native_context.read_ini_value("mysqlnd.sha256_server_public_key")
        && !key_path.is_empty()
    {
        connect_setting.server_public_key = read_public_key(key_path.get_byte_slice());
    }
    connect_setting.host_name = host_name;
    connect_setting.client_flags = connect_flags;
    let mysql_session = match MysqlSession::open_session(&connect_setting) {
        Ok(mysql_session) => mysql_session,
        Err(error_info) => {
            return Err(pdo_handle::create_connect_exception(
                native_context,
                i64::from(error_info.error_number),
                &String::from_utf8_lossy(&error_info.error_message),
                &error_info.sql_state,
            ));
        }
    };
    let mysql_link = Rc::new(MysqlLink {
        mysql_session: RefCell::new(mysql_session),
        error_info: RefCell::new(ErrorInfo::default()),
        is_buffered: Cell::new(is_buffered),
        is_emulated: Cell::new(is_emulated),
        is_fetch_table_names: Cell::new(false),
        is_national_default: Cell::new(is_national_default),
        is_auto_commit: Cell::new(connect_request.is_auto_commit),
        is_local_infile,
        local_infile_directory,
    });
    if !connect_request.is_auto_commit {
        let _ = mysql_link.run_simple_query(b"SET AUTOCOMMIT=0");
    }
    Ok(Box::new(MysqlConnection { mysql_link }))
}

/// The PEM key in a file (mysqlnd reads `MYSQL_SERVER_PUBLIC_KEY`'s file
/// when it needs it; a file it can't read means asking the server).
fn read_public_key(key_path: &[u8]) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    std::fs::read(std::ffi::OsStr::from_bytes(key_path)).ok()
}

/// C's `atoi()`.
fn parse_c_int(number_text: &[u8]) -> i64 {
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
    let number_value = digit_text
        .iter()
        .take_while(|text_byte| text_byte.is_ascii_digit())
        .fold(0_i64, |number_value, digit_byte| {
            number_value
                .wrapping_mul(10)
                .wrapping_add(i64::from(digit_byte - b'0'))
        });
    if is_negative {
        number_value.wrapping_neg()
    } else {
        number_value
    }
}

/// A connection (php-src's `mysql_methods`).
struct MysqlConnection {
    mysql_link: Rc<MysqlLink>,
}

impl PdoConnection for MysqlConnection {
    fn get_connection_setting(&self) -> ConnectionSetting {
        ConnectionSetting {
            alloc_own_columns: true,
            skipped_param_events: SKIPPED_PARAM_EVENTS,
            native_case: CASE_NATURAL,
            max_escaped_char_length: 2,
        }
    }

    fn get_scanner_kind(&self) -> ScannerKind {
        ScannerKind::Mysql
    }

    fn prepare_statement(
        &self,
        native_context: &mut dyn NativeContext,
        handle_view: HandleView,
        query_text: &PhpString,
        driver_option_map: Option<&PhpArray>,
    ) -> Result<Box<dyn PdoStatementDriver>, PdoFailure> {
        let mysql_link = &self.mysql_link;
        let mut mysql_statement = MysqlStatement {
            mysql_link: mysql_link.clone(),
            prepared_info: None,
            placeholder_support: PLACEHOLDER_NONE,
            param_map_items: RefCell::new(None),
            param_value_items: RefCell::new(Vec::new()),
            result_cursor: RefCell::new(None),
            current_row: RefCell::new(None),
            error_info: RefCell::new(ErrorInfo::default()),
            is_done: Cell::new(false),
        };
        let server_version = mysql_link
            .mysql_session
            .borrow()
            .get_server_version_number();
        if mysql_link.is_emulated.get() || server_version < 40100 {
            return Ok(Box::new(mysql_statement));
        }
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
                    scanner_kind: ScannerKind::Mysql,
                    placeholder_support: PLACEHOLDER_POSITIONAL,
                    named_rewrite_template: None,
                    bound_param_items: None,
                    param_map_items: &mut param_map_items,
                },
                &mut quote_bytes,
            )
        };
        let prepared_query = match parse_result {
            Ok(ParseOutcome::Unchanged) => query_text.clone(),
            Ok(ParseOutcome::Rewritten(rewritten_query)) => rewritten_query,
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
        let prepare_result = mysql_link
            .mysql_session
            .borrow_mut()
            .prepare_statement(prepared_query.get_byte_slice());
        match prepare_result {
            Ok(prepared_info) => {
                *mysql_statement.param_map_items.get_mut() = param_map_items;
                mysql_statement.param_value_items =
                    RefCell::new(vec![None; usize::from(prepared_info.param_count)]);
                mysql_statement.prepared_info = Some(prepared_info);
                mysql_statement.placeholder_support = PLACEHOLDER_POSITIONAL;
                let _ = read_option_int(native_context, driver_option_map, ATTR_MAX_COLUMN_LEN, 0);
                Ok(Box::new(mysql_statement))
            }
            Err(_) => {
                if mysql_link.mysql_session.borrow().error_info.error_number == 1295 {
                    // Not preparable: emulated instead.
                    return Ok(Box::new(mysql_statement));
                }
                Err(mysql_link.record_link_error())
            }
        }
    }

    fn execute_direct(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        query_text: &PhpString,
    ) -> Result<i64, PdoFailure> {
        self.mysql_link.execute_doer(query_text.get_byte_slice())
    }

    fn quote_string(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        unquoted_bytes: &[u8],
        param_type: i64,
    ) -> Option<Result<Vec<u8>, PdoFailure>> {
        let mut is_national = false;
        let mut is_binary = false;
        if param_type & PARAM_LOB == PARAM_LOB {
            is_binary = true;
        } else {
            if self.mysql_link.is_national_default.get() {
                is_national = true;
            }
            if param_type & PARAM_STR_NATL == PARAM_STR_NATL {
                is_national = true;
            }
            if param_type & PARAM_STR_CHAR == PARAM_STR_CHAR {
                is_national = false;
            }
        }
        let escaped_bytes = self
            .mysql_link
            .mysql_session
            .borrow()
            .escape_string(unquoted_bytes);
        let mut quoted_bytes = Vec::with_capacity(escaped_bytes.len() + 10);
        if is_national {
            quoted_bytes.extend_from_slice(b"N'");
        } else if is_binary {
            quoted_bytes.extend_from_slice(b"_binary'");
        } else {
            quoted_bytes.push(b'\'');
        }
        quoted_bytes.extend_from_slice(&escaped_bytes);
        quoted_bytes.push(b'\'');
        Some(Ok(quoted_bytes))
    }

    fn begin_transaction(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Option<Result<(), PdoFailure>> {
        Some(
            self.mysql_link
                .execute_doer(b"START TRANSACTION")
                .map(|_| ()),
        )
    }

    fn commit_transaction(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Result<(), PdoFailure> {
        self.mysql_link.run_simple_query(b"COMMIT")
    }

    fn roll_back_transaction(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
    ) -> Result<(), PdoFailure> {
        self.mysql_link.run_simple_query(b"ROLLBACK")
    }

    fn check_in_transaction(&self) -> Option<bool> {
        Some(
            self.mysql_link.mysql_session.borrow().server_status
                & mysql_protocol::SERVER_STATUS_IN_TRANS
                != 0,
        )
    }

    fn set_attribute(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        attribute_id: i64,
        attribute_value: &PhpValue,
    ) -> Option<Result<bool, PdoFailure>> {
        let mysql_link = &self.mysql_link;
        let read_flag = || read_bool_param(attribute_value).map_err(PdoFailure::Native);
        Some(match attribute_id {
            ATTR_AUTOCOMMIT => read_flag().and_then(|is_on| {
                if mysql_link.is_auto_commit.get() != is_on {
                    mysql_link.is_auto_commit.set(is_on);
                    mysql_link.run_simple_query(if is_on {
                        b"SET AUTOCOMMIT=1"
                    } else {
                        b"SET AUTOCOMMIT=0"
                    })?;
                }
                Ok(true)
            }),
            ATTR_DEFAULT_STR_PARAM => read_long_param(attribute_value)
                .map_err(PdoFailure::Native)
                .map(|param_type| {
                    mysql_link
                        .is_national_default
                        .set(param_type == PARAM_STR_NATL);
                    true
                }),
            ATTR_USE_BUFFERED_QUERY => read_flag().map(|is_on| {
                mysql_link.is_buffered.set(is_on);
                true
            }),
            ATTR_EMULATE_PREPARES => read_flag().map(|is_on| {
                mysql_link.is_emulated.set(is_on);
                true
            }),
            ATTR_FETCH_TABLE_NAMES => read_flag().map(|is_on| {
                mysql_link.is_fetch_table_names.set(is_on);
                true
            }),
            ATTR_STRINGIFY_FETCHES => read_flag().map(|is_on| {
                mysql_link
                    .mysql_session
                    .borrow_mut()
                    .is_int_and_float_native = !is_on;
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
        let mysql_link = &self.mysql_link;
        Some(Ok(Some(match attribute_id {
            ATTR_CLIENT_VERSION => PhpValue::from(CLIENT_VERSION),
            ATTR_SERVER_VERSION => {
                PhpValue::from(mysql_link.mysql_session.borrow().server_version.as_str())
            }
            ATTR_CONNECTION_STATUS => {
                PhpValue::from(mysql_link.mysql_session.borrow().host_info.as_str())
            }
            ATTR_SERVER_INFO => {
                let statistics_result = mysql_link.mysql_session.borrow_mut().read_statistics();
                match statistics_result {
                    Ok(statistics_text) => PhpValue::String(PhpString::from(statistics_text)),
                    Err(_) => return Some(Err(mysql_link.record_link_error())),
                }
            }
            ATTR_AUTOCOMMIT => PhpValue::Bool(mysql_link.is_auto_commit.get()),
            ATTR_DEFAULT_STR_PARAM => PhpValue::Int(if mysql_link.is_national_default.get() {
                PARAM_STR_NATL
            } else {
                PARAM_STR_CHAR
            }),
            ATTR_USE_BUFFERED_QUERY => PhpValue::Bool(mysql_link.is_buffered.get()),
            ATTR_EMULATE_PREPARES => PhpValue::Bool(mysql_link.is_emulated.get()),
            ATTR_LOCAL_INFILE => PhpValue::Bool(mysql_link.is_local_infile),
            ATTR_LOCAL_INFILE_DIRECTORY => match &mysql_link.local_infile_directory {
                Some(infile_directory) => PhpValue::String(infile_directory.clone()),
                None => PhpValue::Null,
            },
            ATTR_FETCH_TABLE_NAMES => PhpValue::Bool(mysql_link.is_fetch_table_names.get()),
            _ => return Some(Ok(None)),
        })))
    }

    fn read_last_insert_id(
        &self,
        _native_context: &mut dyn NativeContext,
        _handle_view: HandleView,
        _sequence_name: Option<&PhpString>,
    ) -> Option<Result<PhpString, PdoFailure>> {
        let last_insert_id = self.mysql_link.mysql_session.borrow().last_insert_id;
        Some(Ok(PhpString::from(last_insert_id.to_string().as_str())))
    }

    fn collect_error_items(
        &self,
        statement_driver: Option<&dyn PdoStatementDriver>,
    ) -> Vec<PhpValue> {
        let statement_error = statement_driver
            .and_then(|statement_driver| statement_driver.as_any().downcast_ref::<MysqlStatement>())
            .map(|mysql_statement| mysql_statement.error_info.borrow().clone());
        let error_info = match statement_error {
            Some(statement_error) => statement_error,
            None if statement_driver.is_some() => return Vec::new(),
            None => self.mysql_link.error_info.borrow().clone(),
        };
        if error_info.error_number == 0 {
            return Vec::new();
        }
        vec![
            PhpValue::Int(i64::from(error_info.error_number)),
            PhpValue::String(PhpString::from(error_info.error_message)),
        ]
    }

    fn check_liveness(&self) -> bool {
        self.mysql_link
            .mysql_session
            .borrow_mut()
            .send_ping()
            .is_ok()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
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

/// The rows of a result set (php-src's `S->result`).
struct ResultCursor {
    field_items: Vec<FieldInfo>,
    /// Binary protocol rows (a server-side prepared statement's).
    is_binary: bool,
    /// The rows read ahead (`mysql_store_result()`); `None` while they
    /// stay on the connection (`mysql_use_result()`).
    buffered_rows: Option<VecDeque<Vec<u8>>>,
    /// An unbuffered result's rows were all read.
    is_exhausted: bool,
}

/// A statement (php-src's `pdo_mysql_stmt`).
struct MysqlStatement {
    mysql_link: Rc<MysqlLink>,
    /// The server-side statement (`S->stmt`); `None` when emulated.
    prepared_info: Option<PreparedInfo>,
    placeholder_support: u8,
    param_map_items: RefCell<Option<ParamMapItems>>,
    /// The parameters bound for the next execution, by position.
    param_value_items: RefCell<Vec<Option<ParamValue>>>,
    result_cursor: RefCell<Option<ResultCursor>>,
    current_row: RefCell<Option<Vec<CellValue>>>,
    /// `einfo`: the statement's last error.
    error_info: RefCell<ErrorInfo>,
    is_done: Cell<bool>,
}

impl Drop for MysqlStatement {
    fn drop(&mut self) {
        self.free_result();
        if !self.is_done.get() {
            let _ = self.mysql_link.mysql_session.borrow_mut().skip_results();
        }
        if let Some(prepared_info) = &self.prepared_info {
            self.mysql_link
                .mysql_session
                .borrow_mut()
                .close_statement(prepared_info.statement_id);
        }
    }
}

impl MysqlStatement {
    /// php-src's `pdo_mysql_error_stmt()`.
    fn record_error(&self) -> PdoFailure {
        self.mysql_link.record_error(&self.error_info)
    }

    /// php-src's `pdo_mysql_free_result()`: the rest of an unbuffered
    /// result is read and thrown away.
    fn free_result(&self) {
        *self.current_row.borrow_mut() = None;
        if let Some(result_cursor) = self.result_cursor.borrow_mut().take()
            && result_cursor.buffered_rows.is_none()
            && !result_cursor.is_exhausted
        {
            let _ = self.mysql_link.mysql_session.borrow_mut().skip_rows();
        }
    }

    /// Takes a result set (php-src's `pdo_mysql_fill_stmt_from_result()`
    /// and the prepared statement's `after_execute`).
    fn fill_from_result(
        &self,
        statement_core: &mut StatementCore,
        result_header: ResultHeader,
    ) -> Result<(), PdoFailure> {
        let is_binary = self.prepared_info.is_some();
        match result_header {
            ResultHeader::Upsert => {
                if is_binary {
                    statement_core.set_column_count(0);
                }
                if let Some(affected_rows) = self.mysql_link.mysql_session.borrow().affected_rows {
                    statement_core.row_count = affected_rows as i64;
                }
                Ok(())
            }
            ResultHeader::ResultSet(field_items) => {
                let mut buffered_rows = None;
                if self.mysql_link.is_buffered.get() {
                    let mut row_items = VecDeque::new();
                    loop {
                        let row_result =
                            self.mysql_link.mysql_session.borrow_mut().read_row_packet();
                        match row_result {
                            Ok(Some(row_packet)) => row_items.push_back(row_packet),
                            Ok(None) => break,
                            Err(_) => return Err(self.record_error()),
                        }
                    }
                    statement_core.row_count = row_items.len() as i64;
                    buffered_rows = Some(row_items);
                } else if !is_binary {
                    statement_core.row_count = 0;
                }
                statement_core.set_column_count(field_items.len() as i64);
                *self.result_cursor.borrow_mut() = Some(ResultCursor {
                    field_items,
                    is_binary,
                    buffered_rows,
                    is_exhausted: false,
                });
                Ok(())
            }
        }
    }

    /// The parameters of a server-side execution, by position.
    fn collect_param_items(&self) -> Option<Vec<ParamValue>> {
        self.param_value_items.borrow().iter().cloned().collect()
    }

    /// php-src's `pdo_mysql_stmt_param_hook()` at `EXEC_PRE` (mysqlnd's
    /// `mysqlnd_stmt_bind_one_param()`).
    fn bind_parameter(
        &self,
        native_context: &mut dyn NativeContext,
        bound_param: &mut BoundParam,
    ) -> Result<(), PdoFailure> {
        let base_type = bound_param.param_type & !PARAM_FLAG_MASK;
        let mut param_value = bound_param.read_param_value();
        let bound_value = if base_type == PARAM_NULL || matches!(param_value, PhpValue::Null) {
            ParamValue::Null
        } else {
            if base_type == PARAM_STMT {
                return Err(PdoFailure::Quiet);
            }
            if base_type == PARAM_LOB
                && let PhpValue::Resource(stream_resource) = &param_value
            {
                match nphp_ext_api::php_stream::PhpStream::find_resource_stream(stream_resource) {
                    Some(lob_stream) => {
                        let lob_bytes = lob_stream.read_remaining(native_context, None);
                        param_value = PhpValue::String(PhpString::from(lob_bytes));
                        bound_param.write_param_value(param_value.clone());
                    }
                    None => return Err(PdoFailure::SqlState("HY105".to_string())),
                }
            }
            match param_value {
                PhpValue::String(string_value) => {
                    ParamValue::Bytes(string_value.get_byte_slice().to_vec())
                }
                PhpValue::Int(int_value) => ParamValue::Int(int_value),
                PhpValue::Bool(bool_value) => ParamValue::Tiny(i64::from(bool_value)),
                PhpValue::Float(float_value) => ParamValue::Float(float_value),
                _ => return Err(PdoFailure::Quiet),
            }
        };
        if let Ok(slot_index) = usize::try_from(bound_param.param_number)
            && let Some(value_slot) = self.param_value_items.borrow_mut().get_mut(slot_index)
        {
            *value_slot = Some(bound_value);
        }
        Ok(())
    }

    /// Decodes a row packet of the cursor.
    fn decode_row(
        &self,
        result_cursor: &ResultCursor,
        row_packet: &[u8],
    ) -> Option<Vec<CellValue>> {
        if result_cursor.is_binary {
            mysql_protocol::decode_binary_row(row_packet, &result_cursor.field_items)
        } else {
            self.mysql_link
                .mysql_session
                .borrow()
                .decode_text_row(row_packet, &result_cursor.field_items)
        }
    }
}

impl PdoStatementDriver for MysqlStatement {
    fn get_placeholder_support(&self) -> u8 {
        self.placeholder_support
    }

    fn execute_statement(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        active_query: Option<&PhpString>,
    ) -> Result<(), PdoFailure> {
        self.free_result();
        self.is_done.set(false);
        if let Some(prepared_info) = &self.prepared_info {
            if statement_core.bound_param_items.len() < usize::from(prepared_info.param_count) {
                return Err(PdoFailure::SqlState("HY093".to_string()));
            }
            let Some(param_items) = self.collect_param_items() else {
                let mut mysql_session = self.mysql_link.mysql_session.borrow_mut();
                mysql_session.error_info = ErrorInfo::create_client_error(
                    CR_PARAMS_NOT_BOUND,
                    "No data supplied for parameters in prepared statement",
                );
                drop(mysql_session);
                return Err(self.record_error());
            };
            let execute_result = self
                .mysql_link
                .mysql_session
                .borrow_mut()
                .execute_statement(prepared_info.statement_id, &param_items);
            return match execute_result {
                Ok(result_header) => self.fill_from_result(statement_core, result_header),
                Err(_) => Err(self.record_error()),
            };
        }
        let query_bytes = active_query
            .map(|active_query| active_query.get_byte_slice().to_vec())
            .unwrap_or_default();
        let query_result = self
            .mysql_link
            .mysql_session
            .borrow_mut()
            .send_query(&query_bytes);
        match query_result {
            Ok(result_header) => self.fill_from_result(statement_core, result_header),
            Err(_) => Err(self.record_error()),
        }
    }

    fn fetch_row(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        _fetch_orientation: i64,
        _fetch_offset: i64,
    ) -> Result<bool, PdoFailure> {
        let mut cursor_slot = self.result_cursor.borrow_mut();
        let Some(result_cursor) = cursor_slot.as_mut() else {
            return Ok(false);
        };
        let row_packet = match result_cursor.buffered_rows.as_mut() {
            Some(buffered_rows) => buffered_rows.pop_front(),
            None => {
                if result_cursor.is_exhausted {
                    None
                } else {
                    let row_result = self.mysql_link.mysql_session.borrow_mut().read_row_packet();
                    match row_result {
                        Ok(Some(row_packet)) => Some(row_packet),
                        Ok(None) => {
                            result_cursor.is_exhausted = true;
                            None
                        }
                        Err(_) => {
                            result_cursor.is_exhausted = true;
                            drop(cursor_slot);
                            return Err(self.record_error());
                        }
                    }
                }
            }
        };
        let Some(row_packet) = row_packet else {
            if result_cursor.is_binary {
                // php-src's `pdo_mysql_error_stmt()` with the statement's
                // own error, which the end of the rows doesn't set.
                *self.error_info.borrow_mut() = ErrorInfo::default();
            }
            return Ok(false);
        };
        match self.decode_row(result_cursor, &row_packet) {
            Some(cell_items) => {
                *self.current_row.borrow_mut() = Some(cell_items);
                Ok(true)
            }
            None => {
                drop(cursor_slot);
                self.mysql_link.mysql_session.borrow_mut().error_info =
                    ErrorInfo::create_client_error(
                        mysql_protocol::CR_MALFORMED_PACKET,
                        "Malformed packet",
                    );
                Err(self.record_error())
            }
        }
    }

    fn describe_column(
        &self,
        statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Result<ColumnInfo, PdoFailure> {
        let cursor_slot = self.result_cursor.borrow();
        let Some(result_cursor) = cursor_slot.as_ref() else {
            return Err(PdoFailure::Quiet);
        };
        if column_number >= statement_core.column_count {
            return Err(PdoFailure::Quiet);
        }
        let Some(field_info) = result_cursor.field_items.get(column_number as usize) else {
            return Err(PdoFailure::Quiet);
        };
        let column_name = if self.mysql_link.is_fetch_table_names.get() {
            let mut qualified_name = field_info.table_name.clone();
            qualified_name.push(b'.');
            qualified_name.extend_from_slice(&field_info.column_name);
            qualified_name
        } else {
            field_info.column_name.clone()
        };
        Ok(ColumnInfo {
            column_name: PhpString::from(column_name),
            max_length: Some(u64::from(field_info.column_length)),
            precision_value: i64::from(field_info.decimal_count),
        })
    }

    fn read_column(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        column_number: i64,
        _requested_type: Option<i64>,
    ) -> Result<PhpValue, PdoFailure> {
        if self.result_cursor.borrow().is_none() || column_number >= statement_core.column_count {
            return Err(PdoFailure::Quiet);
        }
        let current_row = self.current_row.borrow();
        let Some(cell_value) = current_row
            .as_ref()
            .and_then(|cell_items| cell_items.get(column_number as usize))
        else {
            return Ok(PhpValue::Null);
        };
        Ok(match cell_value {
            CellValue::Null => PhpValue::Null,
            CellValue::Int(int_value) => PhpValue::Int(*int_value),
            CellValue::Float(float_value) => PhpValue::Float(*float_value),
            CellValue::Bytes(byte_value) => PhpValue::String(PhpString::from(byte_value.clone())),
        })
    }

    fn run_param_hook(
        &self,
        native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
        bound_param: &mut BoundParam,
        param_event: ParamEvent,
    ) -> Result<(), PdoFailure> {
        let Some(prepared_info) = &self.prepared_info else {
            return Ok(());
        };
        if !bound_param.is_param {
            return Ok(());
        }
        match param_event {
            ParamEvent::Alloc => {
                if bound_param.param_number < 0
                    || bound_param.param_number >= i64::from(prepared_info.param_count)
                {
                    return Err(PdoFailure::SqlState("HY093".to_string()));
                }
                Ok(())
            }
            ParamEvent::ExecPre => self.bind_parameter(native_context, bound_param),
            _ => Ok(()),
        }
    }

    fn has_param_hook(&self) -> bool {
        true
    }

    fn read_column_meta(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
        column_number: i64,
    ) -> Option<Result<PhpArray, PdoFailure>> {
        let cursor_slot = self.result_cursor.borrow();
        let Some(result_cursor) = cursor_slot.as_ref() else {
            return Some(Err(PdoFailure::Quiet));
        };
        if column_number >= statement_core.column_count {
            return Some(Err(PdoFailure::Quiet));
        }
        let field_info = result_cursor.field_items.get(column_number as usize)?;
        let mut column_meta = PhpArray::create_empty();
        let mut flag_items = PhpArray::create_empty();
        let field_flags = field_info.field_flags;
        for (flag_bit, flag_name) in [
            (mysql_protocol::NOT_NULL_FLAG, "not_null"),
            (mysql_protocol::PRI_KEY_FLAG, "primary_key"),
            (mysql_protocol::MULTIPLE_KEY_FLAG, "multiple_key"),
            (mysql_protocol::UNIQUE_KEY_FLAG, "unique_key"),
            (mysql_protocol::BLOB_FLAG, "blob"),
        ] {
            if field_flags & flag_bit != 0 {
                let _ = flag_items.push_value(PhpValue::from(flag_name));
            }
        }
        let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
            column_meta.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
        };
        if let Some(type_name) = describe_native_type(field_info.field_type) {
            set_entry("native_type", PhpValue::from(type_name));
        }
        let pdo_type = match field_info.field_type {
            mysql_protocol::TYPE_BIT
            | mysql_protocol::TYPE_YEAR
            | mysql_protocol::TYPE_TINY
            | mysql_protocol::TYPE_SHORT
            | mysql_protocol::TYPE_INT24
            | mysql_protocol::TYPE_LONG
            | mysql_protocol::TYPE_LONGLONG => PARAM_INT,
            _ => PARAM_STR,
        };
        set_entry("pdo_type", PhpValue::Int(pdo_type));
        set_entry("flags", PhpValue::Array(flag_items));
        set_entry(
            "table",
            PhpValue::String(PhpString::from(field_info.table_name.clone())),
        );
        Some(Ok(column_meta))
    }

    fn has_rowsets(&self) -> bool {
        true
    }

    fn move_next_rowset(
        &self,
        _native_context: &mut dyn NativeContext,
        statement_core: &mut StatementCore,
    ) -> Option<Result<bool, PdoFailure>> {
        self.free_result();
        let next_result = self
            .mysql_link
            .mysql_session
            .borrow_mut()
            .move_next_result();
        Some(match next_result {
            Ok(Some(result_header)) => self
                .fill_from_result(statement_core, result_header)
                .map(|_| true),
            Ok(None) => {
                self.is_done.set(true);
                if self.prepared_info.is_some() {
                    *self.error_info.borrow_mut() = ErrorInfo::default();
                    return Some(Ok(false));
                }
                match self.record_error() {
                    PdoFailure::SqlState(sqlstate_code)
                        if sqlstate_code != pdo_handle::ERR_NONE =>
                    {
                        Err(PdoFailure::SqlState(sqlstate_code))
                    }
                    _ => Ok(false),
                }
            }
            Err(_) => {
                self.is_done.set(true);
                Err(self.record_error())
            }
        })
    }

    fn close_cursor(
        &self,
        _native_context: &mut dyn NativeContext,
        _statement_core: &mut StatementCore,
    ) -> Option<Result<(), PdoFailure>> {
        self.is_done.set(true);
        self.free_result();
        let skip_result = self.mysql_link.mysql_session.borrow_mut().skip_results();
        Some(skip_result.map_err(|_| self.record_error()))
    }

    fn take_param_map_items(&self) -> Option<ParamMapItems> {
        self.param_map_items.borrow_mut().take()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// php-src's `type_to_name_native()`.
fn describe_native_type(field_type: u8) -> Option<&'static str> {
    use mysql_protocol as protocol;
    Some(match field_type {
        protocol::TYPE_STRING => "STRING",
        protocol::TYPE_VAR_STRING => "VAR_STRING",
        protocol::TYPE_TINY => "TINY",
        protocol::TYPE_BIT => "BIT",
        protocol::TYPE_SHORT => "SHORT",
        protocol::TYPE_LONG => "LONG",
        protocol::TYPE_LONGLONG => "LONGLONG",
        protocol::TYPE_INT24 => "INT24",
        protocol::TYPE_FLOAT => "FLOAT",
        protocol::TYPE_DOUBLE => "DOUBLE",
        protocol::TYPE_DECIMAL => "DECIMAL",
        protocol::TYPE_NEWDECIMAL => "NEWDECIMAL",
        protocol::TYPE_GEOMETRY => "GEOMETRY",
        protocol::TYPE_TIMESTAMP => "TIMESTAMP",
        protocol::TYPE_YEAR => "YEAR",
        protocol::TYPE_SET => "SET",
        protocol::TYPE_ENUM => "ENUM",
        protocol::TYPE_DATE => "DATE",
        protocol::TYPE_NEWDATE => "NEWDATE",
        protocol::TYPE_VECTOR => "VECTOR",
        protocol::TYPE_JSON => "JSON",
        protocol::TYPE_TIME => "TIME",
        protocol::TYPE_DATETIME => "DATETIME",
        protocol::TYPE_TINY_BLOB => "TINY_BLOB",
        protocol::TYPE_MEDIUM_BLOB => "MEDIUM_BLOB",
        protocol::TYPE_LONG_BLOB => "LONG_BLOB",
        protocol::TYPE_BLOB => "BLOB",
        protocol::TYPE_NULL => "NULL",
        _ => return None,
    })
}

/// `Pdo\Mysql::getWarningCount()`.
fn run_get_warning_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, connection) = pdo_handle::read_this_connection(native_context)?;
    let Some(mysql_connection) = connection.as_any().downcast_ref::<MysqlConnection>() else {
        return Err(NativeError::create_throw(
            "Error",
            "Pdo\\Mysql object is uninitialized",
        ));
    };
    let warning_count = mysql_connection
        .mysql_link
        .mysql_session
        .borrow()
        .warning_count;
    Ok(PhpValue::Int(i64::from(warning_count)))
}
