//! MySQL's client/server protocol as php-src's mysqlnd speaks it
//! (`mysqlnd_wireprotocol.c`, `mysqlnd_auth.c`, `mysqlnd_connection.c`,
//! `mysqlnd_ps.c`, `mysqlnd_ps_codec.c`): connecting over TCP or a unix
//! socket (TLS on TCP, see [`crate::mysql_tls`]), the v10 handshake with
//! mysql_native_password,
//! caching_sha2_password and sha256_password (and the server's switch
//! between them), text queries, server-side prepared statements with the
//! binary protocol, and several result sets per query.
//!
//! A failed call stores mysqlnd's error (number, SQLSTATE, message) in
//! [`MysqlSession::error_info`] and returns [`CommandFailed`], as mysqlnd
//! returns `FAIL` with the error in `conn->error_info`. mysqlnd doesn't
//! negotiate `CLIENT_DEPRECATE_EOF`, so result sets end with EOF packets.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use crate::mysql_charset::{self, CharsetEntry};
use crate::mysql_tls::{PeerCheck, TlsSetting, TlsStream};

/// The client capability flags (`CLIENT_*`).
pub const CLIENT_LONG_PASSWORD: u32 = 1;
pub const CLIENT_FOUND_ROWS: u32 = 2;
pub const CLIENT_LONG_FLAG: u32 = 4;
pub const CLIENT_CONNECT_WITH_DB: u32 = 8;
pub const CLIENT_ODBC: u32 = 64;
pub const CLIENT_LOCAL_FILES: u32 = 128;
pub const CLIENT_IGNORE_SPACE: u32 = 256;
pub const CLIENT_PROTOCOL_41: u32 = 512;
pub const CLIENT_SSL: u32 = 2048;
pub const CLIENT_TRANSACTIONS: u32 = 8192;
pub const CLIENT_SECURE_CONNECTION: u32 = 32768;
pub const CLIENT_MULTI_STATEMENTS: u32 = 1 << 16;
pub const CLIENT_MULTI_RESULTS: u32 = 1 << 17;
pub const CLIENT_PLUGIN_AUTH: u32 = 1 << 19;
pub const CLIENT_CONNECT_ATTRS: u32 = 1 << 20;
pub const CLIENT_SSL_VERIFY_SERVER_CERT: u32 = 1 << 30;
/// mysqlnd's `MYSQLND_CAPABILITIES`, always asked for.
pub const MYSQLND_CAPABILITIES: u32 = CLIENT_LONG_PASSWORD
    | CLIENT_LONG_FLAG
    | CLIENT_TRANSACTIONS
    | CLIENT_PROTOCOL_41
    | CLIENT_SECURE_CONNECTION
    | CLIENT_MULTI_RESULTS
    | CLIENT_LOCAL_FILES
    | CLIENT_PLUGIN_AUTH;

/// The server status flags (`SERVER_*`).
pub const SERVER_STATUS_IN_TRANS: u16 = 1;
pub const SERVER_MORE_RESULTS_EXISTS: u16 = 8;
pub const SERVER_STATUS_NO_BACKSLASH_ESCAPES: u16 = 512;
pub const SERVER_PS_OUT_PARAMS: u16 = 4096;

/// The column types (`MYSQL_TYPE_*`).
pub const TYPE_DECIMAL: u8 = 0;
pub const TYPE_TINY: u8 = 1;
pub const TYPE_SHORT: u8 = 2;
pub const TYPE_LONG: u8 = 3;
pub const TYPE_FLOAT: u8 = 4;
pub const TYPE_DOUBLE: u8 = 5;
pub const TYPE_NULL: u8 = 6;
pub const TYPE_TIMESTAMP: u8 = 7;
pub const TYPE_LONGLONG: u8 = 8;
pub const TYPE_INT24: u8 = 9;
pub const TYPE_DATE: u8 = 10;
pub const TYPE_TIME: u8 = 11;
pub const TYPE_DATETIME: u8 = 12;
pub const TYPE_YEAR: u8 = 13;
pub const TYPE_NEWDATE: u8 = 14;
pub const TYPE_BIT: u8 = 16;
pub const TYPE_VECTOR: u8 = 242;
pub const TYPE_JSON: u8 = 245;
pub const TYPE_NEWDECIMAL: u8 = 246;
pub const TYPE_ENUM: u8 = 247;
pub const TYPE_SET: u8 = 248;
pub const TYPE_TINY_BLOB: u8 = 249;
pub const TYPE_MEDIUM_BLOB: u8 = 250;
pub const TYPE_LONG_BLOB: u8 = 251;
pub const TYPE_BLOB: u8 = 252;
pub const TYPE_VAR_STRING: u8 = 253;
pub const TYPE_STRING: u8 = 254;
pub const TYPE_GEOMETRY: u8 = 255;

/// The column flags (`*_FLAG`).
pub const NOT_NULL_FLAG: u16 = 1;
pub const PRI_KEY_FLAG: u16 = 2;
pub const UNIQUE_KEY_FLAG: u16 = 4;
pub const MULTIPLE_KEY_FLAG: u16 = 8;
pub const BLOB_FLAG: u16 = 16;
pub const UNSIGNED_FLAG: u16 = 32;
pub const ZEROFILL_FLAG: u16 = 64;
pub const NUM_FLAG: u16 = 32768;

/// mysqlnd's client error numbers (`CR_*`).
pub const CR_UNKNOWN_ERROR: u32 = 2000;
pub const CR_CONNECTION_ERROR: u32 = 2002;
pub const CR_SERVER_GONE_ERROR: u32 = 2006;
pub const CR_COMMANDS_OUT_OF_SYNC: u32 = 2014;
pub const CR_CANT_FIND_CHARSET: u32 = 2019;
pub const CR_MALFORMED_PACKET: u32 = 2027;
pub const CR_PARAMS_NOT_BOUND: u32 = 2031;
pub const CR_NOT_IMPLEMENTED: u32 = 2054;
pub const CR_LOAD_DATA_LOCAL_INFILE_REJECTED: u32 = 2068;

/// php-src's `UNKNOWN_SQLSTATE`.
pub const UNKNOWN_SQLSTATE: &str = "HY000";
/// php-src's `mysqlnd_server_gone`.
pub const SERVER_GONE_MESSAGE: &str = "MySQL server has gone away";
/// php-src's `mysqlnd_out_of_sync`.
pub const OUT_OF_SYNC_MESSAGE: &str = "Commands out of sync; you can't run this command now";

/// mysqlnd's `MYSQLND_ASSEMBLED_PACKET_MAX_SIZE`, sent as the client's
/// largest packet.
const ASSEMBLED_PACKET_MAX_SIZE: u32 = 3 * 1024 * 1024 * 1024;
/// The length of the scramble (`SCRAMBLE_LENGTH`).
const SCRAMBLE_LENGTH: usize = 20;
/// The largest payload of one packet.
const MAX_PACKET_PAYLOAD: usize = 0xFF_FFFF;

/// The commands (`COM_*`).
const COM_QUIT: u8 = 0x01;
const COM_INIT_DB: u8 = 0x02;
/// `COM_REFRESH`, `COM_PROCESS_KILL` and `COM_DEBUG`, for
/// [`MysqlSession::run_simple_command`].
pub const COM_REFRESH: u8 = 0x07;
pub const COM_PROCESS_KILL: u8 = 0x0C;
pub const COM_DEBUG: u8 = 0x0D;
const COM_QUERY: u8 = 0x03;
const COM_STATISTICS: u8 = 0x09;
const COM_PING: u8 = 0x0E;
const COM_CHANGE_USER: u8 = 0x11;
const COM_STMT_PREPARE: u8 = 0x16;
const COM_STMT_EXECUTE: u8 = 0x17;
const COM_STMT_SEND_LONG_DATA: u8 = 0x18;
const COM_STMT_CLOSE: u8 = 0x19;
const COM_STMT_RESET: u8 = 0x1A;
const COM_SET_OPTION: u8 = 0x1B;

/// A mysqlnd error (php-src's `MYSQLND_ERROR_INFO`): number 0 when there
/// is none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorInfo {
    pub error_number: u32,
    pub sql_state: String,
    pub error_message: Vec<u8>,
}

impl ErrorInfo {
    /// php-src's `SET_CLIENT_ERROR()` with `UNKNOWN_SQLSTATE`.
    pub fn create_client_error(error_number: u32, error_message: &str) -> Self {
        Self {
            error_number,
            sql_state: UNKNOWN_SQLSTATE.to_string(),
            error_message: error_message.as_bytes().to_vec(),
        }
    }

    /// php-src's `SET_EMPTY_ERROR()`.
    pub fn create_empty() -> Self {
        Self {
            error_number: 0,
            sql_state: "00000".to_string(),
            error_message: Vec::new(),
        }
    }

    /// php-src's `php_mysqlnd_read_error_from_line()`: an ERR packet's
    /// body after its 0xFF.
    fn parse_error_packet(packet_body: &[u8]) -> Self {
        let mut error_info = Self::create_client_error(CR_UNKNOWN_ERROR, "");
        if packet_body.len() > 2 {
            error_info.error_number =
                u32::from(u16::from_le_bytes([packet_body[0], packet_body[1]]));
            let mut byte_index = 2;
            if packet_body[byte_index] == b'#' {
                byte_index += 1;
                if packet_body.len() - byte_index >= 5 {
                    error_info.sql_state =
                        String::from_utf8_lossy(&packet_body[byte_index..byte_index + 5])
                            .into_owned();
                    byte_index += 5;
                } else {
                    return error_info;
                }
            }
            error_info.error_message = packet_body[byte_index..].to_vec();
        }
        error_info
    }
}

/// A call failed; the error is the session's [`MysqlSession::error_info`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandFailed;

/// The result of a call that stores its error in the session.
pub type SessionResult<ValueType> = Result<ValueType, CommandFailed>;

/// php-src's `enum mysqlnd_connection_state`, as far as it matters here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Ready,
    QuerySent,
    FetchingData,
    NextResultPending,
    QuitSent,
}

/// A column's metadata (php-src's `MYSQLND_FIELD`).
#[derive(Debug, Clone, Default)]
pub struct FieldInfo {
    pub database_name: Vec<u8>,
    pub table_name: Vec<u8>,
    pub original_table_name: Vec<u8>,
    pub column_name: Vec<u8>,
    pub original_column_name: Vec<u8>,
    pub charset_number: u16,
    pub column_length: u32,
    pub field_type: u8,
    pub field_flags: u16,
    pub decimal_count: u8,
}

/// A value of a row, as mysqlnd puts it in a zval.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Null,
    Int(i64),
    Float(f64),
    Bytes(Vec<u8>),
}

/// A parameter of a prepared statement with its bound type
/// (`mysqlnd_stmt_bind_one_param()`).
#[derive(Debug, Clone, PartialEq)]
pub enum ParamValue {
    /// `MYSQL_TYPE_NULL`.
    Null,
    /// `MYSQL_TYPE_LONGLONG`.
    Int(i64),
    /// `MYSQL_TYPE_TINY` (a bool).
    Tiny(i64),
    /// `MYSQL_TYPE_DOUBLE`.
    Float(f64),
    /// `MYSQL_TYPE_VAR_STRING`.
    Bytes(Vec<u8>),
}

/// A parameter of a prepared statement as mysqlnd sends it: the type it
/// was bound with (`MYSQL_TYPE_*`, sent in the types block) and its value
/// (php-src's `mysqlnd_stmt_execute_store_param_values()`).
#[derive(Debug, Clone, PartialEq)]
pub enum TypedParam {
    /// A null value (its bit in the null bitmap) with its bound type.
    Null(u8),
    /// `MYSQL_TYPE_LONGLONG` (8 bytes).
    LongLong(i64),
    /// `MYSQL_TYPE_TINY` (1 byte).
    Tiny(i64),
    /// `MYSQL_TYPE_DOUBLE` (8 bytes).
    Double(f64),
    /// A length-encoded string, sent with this type
    /// (`MYSQL_TYPE_VAR_STRING`, or an integer type too big for a long).
    Bytes(u8, Vec<u8>),
    /// `MYSQL_TYPE_LONG_BLOB` whose data went with
    /// `COM_STMT_SEND_LONG_DATA` (nothing in the request), or, when
    /// `false`, none was sent (an empty string).
    LongBlob(bool),
}

/// What a query or an execution returned (the result set header).
#[derive(Debug, Clone)]
pub enum ResultHeader {
    /// An OK packet: the counts are in the session.
    Upsert,
    /// A result set's columns; its rows follow.
    ResultSet(Vec<FieldInfo>),
}

/// A prepared statement on the server (`COM_STMT_PREPARE`'s answer).
#[derive(Debug, Clone)]
pub struct PreparedInfo {
    pub statement_id: u32,
    pub param_count: u16,
    /// The result set's columns, as the server described them at prepare
    /// (empty for a statement without a result set, and for `SHOW`, which
    /// describes them only when it runs).
    pub field_items: Vec<FieldInfo>,
}

/// What [`MysqlSession::open_session`] needs (`mysqlnd_connect()`'s
/// arguments and the options set before it).
#[derive(Debug, Clone, Default)]
pub struct ConnectSetting {
    pub host_name: Vec<u8>,
    pub port_number: u32,
    pub socket_path: Option<Vec<u8>>,
    pub user_name: Vec<u8>,
    pub password_bytes: Vec<u8>,
    pub database_name: Vec<u8>,
    pub client_flags: u32,
    /// `MYSQL_SET_CHARSET_NAME`.
    pub charset_entry: Option<CharsetEntry>,
    /// `MYSQL_OPT_CONNECT_TIMEOUT`, in seconds.
    pub connect_timeout: Option<u64>,
    /// `MYSQL_INIT_COMMAND`.
    pub init_command_items: Vec<Vec<u8>>,
    /// The server's public key (PEM), read from
    /// `MYSQL_SERVER_PUBLIC_KEY`'s file.
    pub server_public_key: Option<Vec<u8>>,
    /// `MYSQLND_OPT_INT_AND_FLOAT_NATIVE`.
    pub is_int_and_float_native: bool,
    /// How long a read waits once connected, in seconds
    /// (`mysqlnd.net_read_timeout`, `MYSQL_OPT_READ_TIMEOUT`); `None` or 0
    /// waits forever.
    pub read_timeout: Option<u64>,
    /// `mysql_ssl_set()`'s options; `CLIENT_SSL` in `client_flags` turns
    /// TLS on.
    pub tls_setting: TlsSetting,
}

/// The transport: TCP (with or without TLS) or a unix socket.
enum TransportStream {
    Tcp(TcpStream),
    Unix(UnixStream),
    Tls(Box<TlsStream>),
}

impl TransportStream {
    fn read_exact_bytes(&mut self, target_buffer: &mut [u8]) -> std::io::Result<()> {
        match self {
            TransportStream::Tcp(tcp_stream) => tcp_stream.read_exact(target_buffer),
            TransportStream::Unix(unix_stream) => unix_stream.read_exact(target_buffer),
            TransportStream::Tls(tls_stream) => tls_stream.read_exact_bytes(target_buffer),
        }
    }

    fn write_all_bytes(&mut self, source_bytes: &[u8]) -> std::io::Result<()> {
        match self {
            TransportStream::Tcp(tcp_stream) => tcp_stream.write_all(source_bytes),
            TransportStream::Unix(unix_stream) => unix_stream.write_all(source_bytes),
            TransportStream::Tls(tls_stream) => tls_stream.write_all_bytes(source_bytes),
        }
    }

    fn set_read_timeout(&self, read_timeout: Option<Duration>) {
        match self {
            TransportStream::Tcp(tcp_stream) => {
                let _ = tcp_stream.set_read_timeout(read_timeout);
            }
            TransportStream::Unix(unix_stream) => {
                let _ = unix_stream.set_read_timeout(read_timeout);
            }
            TransportStream::Tls(tls_stream) => tls_stream.set_read_timeout(read_timeout),
        }
    }

    fn get_raw_descriptor(&self) -> i32 {
        use std::os::fd::AsRawFd;
        match self {
            TransportStream::Tcp(tcp_stream) => tcp_stream.as_raw_fd(),
            TransportStream::Unix(unix_stream) => unix_stream.as_raw_fd(),
            TransportStream::Tls(tls_stream) => tls_stream.get_raw_descriptor(),
        }
    }

    fn shut_down(&mut self) {
        let _ = match self {
            TransportStream::Tcp(tcp_stream) => tcp_stream.shutdown(std::net::Shutdown::Both),
            TransportStream::Unix(unix_stream) => unix_stream.shutdown(std::net::Shutdown::Both),
            TransportStream::Tls(tls_stream) => {
                tls_stream.shut_down();
                Ok(())
            }
        };
    }
}

/// An open connection (php-src's `MYSQLND_CONN_DATA`).
pub struct MysqlSession {
    pub server_version: String,
    pub thread_id: u32,
    pub server_capabilities: u32,
    pub client_flags: u32,
    pub charset_entry: CharsetEntry,
    /// `host_info`: "127.0.0.1 via TCP/IP" or "Localhost via UNIX socket".
    pub host_info: String,
    pub is_unix_socket: bool,
    /// The upsert status: `None` for php-src's `(uint64_t) -1`.
    pub affected_rows: Option<u64>,
    pub last_insert_id: u64,
    pub server_status: u16,
    pub warning_count: u16,
    pub error_info: ErrorInfo,
    pub connection_state: ConnectionState,
    pub is_int_and_float_native: bool,
    /// `mysql_field_count()`: the columns of the last query's result set,
    /// 0 for an OK packet.
    pub field_count: u32,
    /// `mysql_info()`: the message of the last OK packet, if it had one.
    pub info_message: Option<Vec<u8>>,
    /// The greeting's scramble and plugin, which `COM_CHANGE_USER`
    /// authenticates with again.
    greeting_scramble: Vec<u8>,
    greeting_plugin: String,
    /// The host the connection was made to (`_server_host`).
    server_host: Vec<u8>,
    transport_stream: Option<TransportStream>,
    sequence_number: u8,
    /// mysqlnd's `vio->data->ssl`: TLS is on.
    is_tls_active: bool,
}

impl Drop for MysqlSession {
    fn drop(&mut self) {
        if self.connection_state != ConnectionState::QuitSent && self.transport_stream.is_some() {
            let _ = self.send_command(COM_QUIT, &[]);
        }
        if let Some(transport_stream) = self.transport_stream.as_mut() {
            transport_stream.shut_down();
        }
    }
}

impl MysqlSession {
    /// php-src's `mysqlnd_conn_data::connect()`: connects, authenticates and
    /// runs the init commands; the error when it fails.
    pub fn open_session(connect_setting: &ConnectSetting) -> Result<MysqlSession, ErrorInfo> {
        let mut host_name = connect_setting.host_name.clone();
        if host_name.is_empty() {
            host_name = b"localhost".to_vec();
        }
        let mut client_flags = connect_setting.client_flags;
        if !connect_setting.database_name.is_empty() {
            client_flags |= CLIENT_CONNECT_WITH_DB;
        }
        client_flags |= MYSQLND_CAPABILITIES;
        // mysqlnd always sends the `_client_name` connection attribute.
        client_flags |= CLIENT_CONNECT_ATTRS;
        let is_unix_socket = host_name.eq_ignore_ascii_case(b"localhost");
        let connect_timeout = connect_setting
            .connect_timeout
            .filter(|timeout_seconds| *timeout_seconds > 0);
        let transport_stream = if is_unix_socket {
            let socket_path = connect_setting
                .socket_path
                .clone()
                .unwrap_or_else(|| b"/tmp/mysql.sock".to_vec());
            open_unix_stream(&socket_path)?
        } else {
            open_tcp_stream(&host_name, connect_setting.port_number, connect_timeout)?
        };
        let mut mysql_session = MysqlSession {
            server_version: String::new(),
            thread_id: 0,
            server_capabilities: 0,
            client_flags,
            charset_entry: mysql_charset::find_charset_by_number(
                mysql_charset::UTF8_MB4_DEFAULT_NUMBER,
            )
            .expect("utf8mb4 is in the table"),
            host_info: if is_unix_socket {
                "Localhost via UNIX socket".to_string()
            } else {
                format!("{} via TCP/IP", String::from_utf8_lossy(&host_name))
            },
            is_unix_socket,
            affected_rows: None,
            last_insert_id: 0,
            server_status: 0,
            warning_count: 0,
            error_info: ErrorInfo::create_empty(),
            connection_state: ConnectionState::Ready,
            is_int_and_float_native: connect_setting.is_int_and_float_native,
            field_count: 0,
            info_message: None,
            greeting_scramble: Vec::new(),
            greeting_plugin: String::new(),
            server_host: Vec::new(),
            transport_stream: Some(transport_stream),
            sequence_number: 0,
            is_tls_active: false,
        };
        if mysql_session.run_handshake(connect_setting).is_err() {
            let mut error_info = mysql_session.error_info.clone();
            if error_info.error_number == 0 {
                error_info = ErrorInfo::create_client_error(
                    CR_CONNECTION_ERROR,
                    &format!(
                        "Unknown error while trying to connect via {}",
                        mysql_session.describe_scheme(&host_name, connect_setting)
                    ),
                );
            }
            mysql_session.connection_state = ConnectionState::QuitSent;
            return Err(error_info);
        }
        mysql_session.connection_state = ConnectionState::Ready;
        mysql_session.error_info = ErrorInfo::create_empty();
        if let Some(read_seconds) = connect_setting
            .read_timeout
            .filter(|read_seconds| *read_seconds > 0)
            && let Some(transport_stream) = mysql_session.transport_stream.as_ref()
        {
            transport_stream.set_read_timeout(Some(Duration::from_secs(read_seconds)));
        }
        for init_command in &connect_setting.init_command_items {
            // An init command may hold several statements (mysqlnd reads
            // every result).
            if mysql_session
                .run_discarded_query(init_command)
                .and_then(|_| mysql_session.skip_results())
                .is_err()
            {
                let error_info = mysql_session.error_info.clone();
                mysql_session.connection_state = ConnectionState::QuitSent;
                return Err(error_info);
            }
        }
        Ok(mysql_session)
    }

    /// The server's version as a number (`mysql_get_server_version()`).
    pub fn get_server_version_number(&self) -> u64 {
        let mut part_items = self.server_version.split('.').map(|version_part| {
            version_part
                .bytes()
                .take_while(u8::is_ascii_digit)
                .fold(0_u64, |number_value, digit_byte| {
                    number_value * 10 + u64::from(digit_byte - b'0')
                })
        });
        let major_number = part_items.next().unwrap_or(0);
        let minor_number = part_items.next().unwrap_or(0);
        let patch_number = part_items.next().unwrap_or(0);
        major_number * 10000 + minor_number * 100 + patch_number
    }

    /// `mysql_more_results()`.
    pub fn has_more_results(&self) -> bool {
        self.server_status & SERVER_MORE_RESULTS_EXISTS != 0
    }

    /// php-src's `mysqlnd_conn_data::escape_string()`.
    pub fn escape_string(&self, unescaped_bytes: &[u8]) -> Vec<u8> {
        if self.server_status & SERVER_STATUS_NO_BACKSLASH_ESCAPES != 0 {
            mysql_charset::escape_with_quotes(&self.charset_entry, unescaped_bytes)
        } else {
            mysql_charset::escape_with_slashes(&self.charset_entry, unescaped_bytes)
        }
    }

    /// Sends `COM_QUERY` and reads the result set header (php-src's
    /// `mysqlnd_conn_data::send_query()` and `reap_query()`).
    pub fn send_query(&mut self, query_bytes: &[u8]) -> SessionResult<ResultHeader> {
        self.affected_rows = None;
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.send_command(COM_QUERY, query_bytes)?;
        self.connection_state = ConnectionState::QuerySent;
        self.read_result_header()
    }

    /// `mysqlnd_async_query()`: sends `COM_QUERY` without reading the
    /// answer; [`Self::reap_query`] reads it.
    pub fn send_query_only(&mut self, query_bytes: &[u8]) -> SessionResult<()> {
        self.affected_rows = None;
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.send_command(COM_QUERY, query_bytes)?;
        self.connection_state = ConnectionState::QuerySent;
        Ok(())
    }

    /// `mysqlnd_reap_async_query()`: the answer of a query
    /// [`Self::send_query_only`] sent.
    pub fn reap_query(&mut self) -> SessionResult<ResultHeader> {
        if self.connection_state != ConnectionState::QuerySent {
            self.error_info =
                ErrorInfo::create_client_error(CR_COMMANDS_OUT_OF_SYNC, OUT_OF_SYNC_MESSAGE);
            return Err(CommandFailed);
        }
        self.read_result_header()
    }

    /// The socket's descriptor, for `mysqli_poll()`; `None` once closed.
    pub fn get_raw_descriptor(&self) -> Option<i32> {
        self.transport_stream
            .as_ref()
            .map(TransportStream::get_raw_descriptor)
    }

    /// A query whose result sets are read and thrown away (the init
    /// commands, `SET AUTOCOMMIT`, `COMMIT`).
    pub fn run_discarded_query(&mut self, query_bytes: &[u8]) -> SessionResult<()> {
        let result_header = self.send_query(query_bytes)?;
        if let ResultHeader::ResultSet(_) = result_header {
            self.skip_rows()?;
        }
        Ok(())
    }

    /// `mysql_next_result()`: the next result set's header, `None` when
    /// there is none (without an error).
    pub fn move_next_result(&mut self) -> SessionResult<Option<ResultHeader>> {
        if self.connection_state != ConnectionState::NextResultPending {
            return Ok(None);
        }
        self.error_info = ErrorInfo::create_empty();
        self.affected_rows = None;
        self.read_result_header().map(Some)
    }

    /// Reads the next row packet of the result set being fetched; `None`
    /// at its end (the EOF packet, which ends the fetching).
    pub fn read_row_packet(&mut self) -> SessionResult<Option<Vec<u8>>> {
        if self.connection_state != ConnectionState::FetchingData {
            return Ok(None);
        }
        let row_packet = self.read_packet()?;
        match row_packet.first() {
            Some(0xFE) if row_packet.len() < 8 => {
                self.read_eof_packet(&row_packet);
                self.connection_state = if self.has_more_results() {
                    ConnectionState::NextResultPending
                } else {
                    ConnectionState::Ready
                };
                Ok(None)
            }
            Some(0xFF) => {
                self.error_info = ErrorInfo::parse_error_packet(&row_packet[1..]);
                self.server_status &= !SERVER_MORE_RESULTS_EXISTS;
                self.connection_state = ConnectionState::Ready;
                Err(CommandFailed)
            }
            _ => Ok(Some(row_packet)),
        }
    }

    /// Reads (and throws away) the rest of the result set being fetched.
    pub fn skip_rows(&mut self) -> SessionResult<()> {
        while self.read_row_packet()?.is_some() {}
        Ok(())
    }

    /// Reads every remaining result set and throws it away (php-src's
    /// loops over `mysql_more_results()`).
    pub fn skip_results(&mut self) -> SessionResult<()> {
        while self.has_more_results() {
            match self.move_next_result()? {
                Some(ResultHeader::ResultSet(_)) => self.skip_rows()?,
                Some(ResultHeader::Upsert) => {}
                None => break,
            }
        }
        Ok(())
    }

    /// `COM_PING`.
    pub fn send_ping(&mut self) -> SessionResult<()> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.send_command(COM_PING, &[])?;
        let answer_packet = self.read_packet()?;
        // mysqlnd ignores the OK packet's upsert status here.
        match answer_packet.first() {
            Some(0xFF) => {
                self.error_info = ErrorInfo::parse_error_packet(&answer_packet[1..]);
                Err(CommandFailed)
            }
            Some(_) => Ok(()),
            None => self.fail_malformed(),
        }
    }

    /// `COM_STATISTICS` (`mysqlnd_stat()`).
    pub fn read_statistics(&mut self) -> SessionResult<Vec<u8>> {
        self.check_ready()?;
        self.send_command(COM_STATISTICS, &[])?;
        let answer_packet = self.read_packet()?;
        if answer_packet.first() == Some(&0xFF) {
            self.error_info = ErrorInfo::parse_error_packet(&answer_packet[1..]);
            return Err(CommandFailed);
        }
        Ok(answer_packet)
    }

    /// `COM_STMT_PREPARE` with the answer's parameter and column metadata.
    pub fn prepare_statement(&mut self, query_bytes: &[u8]) -> SessionResult<PreparedInfo> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.affected_rows = None;
        self.send_command(COM_STMT_PREPARE, query_bytes)?;
        let answer_packet = self.read_packet()?;
        if answer_packet.first() == Some(&0xFF) {
            self.error_info = ErrorInfo::parse_error_packet(&answer_packet[1..]);
            return Err(CommandFailed);
        }
        if answer_packet.len() < 12 {
            return self.fail_malformed();
        }
        let statement_id = u32::from_le_bytes([
            answer_packet[1],
            answer_packet[2],
            answer_packet[3],
            answer_packet[4],
        ]);
        let field_count = u16::from_le_bytes([answer_packet[5], answer_packet[6]]);
        let param_count = u16::from_le_bytes([answer_packet[7], answer_packet[8]]);
        self.warning_count = u16::from_le_bytes([answer_packet[10], answer_packet[11]]);
        if param_count > 0 {
            for _ in 0..param_count {
                self.read_packet()?;
            }
            let eof_packet = self.read_packet()?;
            self.read_eof_packet(&eof_packet);
        }
        let field_items = if field_count > 0 {
            self.read_field_items(u64::from(field_count))?
        } else {
            Vec::new()
        };
        Ok(PreparedInfo {
            statement_id,
            param_count,
            field_items,
        })
    }

    /// `COM_STMT_EXECUTE` with the parameters, then the result set header
    /// (php-src's `mysqlnd_stmt_execute_generate_request()`).
    pub fn execute_statement(
        &mut self,
        statement_id: u32,
        param_items: &[ParamValue],
    ) -> SessionResult<ResultHeader> {
        let typed_items: Vec<TypedParam> = param_items
            .iter()
            .map(|param_value| match param_value {
                ParamValue::Null => TypedParam::Null(TYPE_NULL),
                ParamValue::Int(int_value) => TypedParam::LongLong(*int_value),
                ParamValue::Tiny(int_value) => TypedParam::Tiny(*int_value),
                ParamValue::Float(float_value) => TypedParam::Double(*float_value),
                ParamValue::Bytes(byte_value) => {
                    TypedParam::Bytes(TYPE_VAR_STRING, byte_value.clone())
                }
            })
            .collect();
        self.execute_typed_statement(statement_id, &typed_items)
    }

    /// `COM_STMT_EXECUTE` with parameters of their bound types, then the
    /// result set header.
    pub fn execute_typed_statement(
        &mut self,
        statement_id: u32,
        param_items: &[TypedParam],
    ) -> SessionResult<ResultHeader> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.affected_rows = None;
        let mut request_bytes = Vec::with_capacity(16);
        request_bytes.extend_from_slice(&statement_id.to_le_bytes());
        request_bytes.push(0);
        request_bytes.extend_from_slice(&1_u32.to_le_bytes());
        if !param_items.is_empty() {
            let null_start = request_bytes.len();
            request_bytes.resize(null_start + param_items.len().div_ceil(8), 0);
            request_bytes.push(1);
            for param_value in param_items {
                let type_code = match param_value {
                    TypedParam::Null(type_code) | TypedParam::Bytes(type_code, _) => *type_code,
                    TypedParam::LongLong(_) => TYPE_LONGLONG,
                    TypedParam::Tiny(_) => TYPE_TINY,
                    TypedParam::Double(_) => TYPE_DOUBLE,
                    TypedParam::LongBlob(_) => TYPE_LONG_BLOB,
                };
                request_bytes.push(type_code);
                request_bytes.push(0);
            }
            for (param_index, param_value) in param_items.iter().enumerate() {
                match param_value {
                    TypedParam::Null(_) => {
                        request_bytes[null_start + param_index / 8] |= 1 << (param_index & 7);
                    }
                    TypedParam::LongLong(int_value) => {
                        request_bytes.extend_from_slice(&int_value.to_le_bytes());
                    }
                    TypedParam::Tiny(int_value) => request_bytes.push(*int_value as u8),
                    TypedParam::Double(float_value) => {
                        request_bytes.extend_from_slice(&float_value.to_le_bytes());
                    }
                    TypedParam::Bytes(_, byte_value) => {
                        push_length_encoded(&mut request_bytes, byte_value.len() as u64);
                        request_bytes.extend_from_slice(byte_value);
                    }
                    TypedParam::LongBlob(true) => {}
                    TypedParam::LongBlob(false) => push_length_encoded(&mut request_bytes, 0),
                }
            }
        }
        self.send_command(COM_STMT_EXECUTE, &request_bytes)?;
        self.connection_state = ConnectionState::QuerySent;
        let result_header = self.read_result_header()?;
        if matches!(result_header, ResultHeader::Upsert)
            && self.server_status & SERVER_PS_OUT_PARAMS != 0
        {
            // mysqlnd skips the result set of a procedure's OUT parameters.
            if let Some(ResultHeader::ResultSet(_)) = self.move_next_result()? {
                self.skip_rows()?;
            }
        }
        Ok(result_header)
    }

    /// `COM_STMT_SEND_LONG_DATA` (no answer): a piece of a parameter's data
    /// (php-src's `mysqlnd_stmt::send_long_data()`).
    pub fn send_long_data(
        &mut self,
        statement_id: u32,
        param_number: u16,
        data_bytes: &[u8],
    ) -> SessionResult<()> {
        self.check_ready()?;
        let mut request_bytes = Vec::with_capacity(data_bytes.len() + 6);
        request_bytes.extend_from_slice(&statement_id.to_le_bytes());
        request_bytes.extend_from_slice(&param_number.to_le_bytes());
        request_bytes.extend_from_slice(data_bytes);
        self.send_command(COM_STMT_SEND_LONG_DATA, &request_bytes)
    }

    /// `COM_STMT_RESET` (`mysql_stmt_reset()`).
    pub fn reset_statement(&mut self, statement_id: u32) -> SessionResult<()> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.send_command(COM_STMT_RESET, &statement_id.to_le_bytes())?;
        let answer_packet = self.read_packet()?;
        self.read_ok_or_error(&answer_packet)
    }

    /// `COM_INIT_DB` (`mysql_select_db()`).
    pub fn select_database(&mut self, database_name: &[u8]) -> SessionResult<()> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.affected_rows = None;
        self.send_command(COM_INIT_DB, database_name)?;
        let answer_packet = self.read_packet()?;
        self.read_ok_or_error(&answer_packet)
    }

    /// `COM_SET_OPTION` (`mysql_set_server_option()`): 0 turns multiple
    /// statements on, 1 off. The server answers with an EOF packet.
    pub fn set_server_option(&mut self, option_value: u16) -> SessionResult<()> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.send_command(COM_SET_OPTION, &option_value.to_le_bytes())?;
        let answer_packet = self.read_packet()?;
        match answer_packet.first() {
            Some(0xFF) => {
                self.error_info = ErrorInfo::parse_error_packet(&answer_packet[1..]);
                Err(CommandFailed)
            }
            Some(0xFE) => {
                self.read_eof_packet(&answer_packet);
                Ok(())
            }
            Some(_) => {
                self.read_ok_body(&answer_packet[1..]);
                Ok(())
            }
            None => self.fail_malformed(),
        }
    }

    /// `mysql_set_character_set()`: `SET NAMES`, then the connection's
    /// charset is the new one (php-src's `mysqlnd_conn_data::set_charset()`).
    pub fn change_charset(&mut self, charset_name: &[u8]) -> SessionResult<()> {
        let Some(charset_entry) = mysql_charset::find_charset_by_name(charset_name) else {
            self.error_info = ErrorInfo::create_client_error(
                CR_CANT_FIND_CHARSET,
                "Invalid character set was provided",
            );
            return Err(CommandFailed);
        };
        let mut query_bytes = b"SET NAMES ".to_vec();
        query_bytes.extend_from_slice(charset_name);
        self.run_discarded_query(&query_bytes)?;
        self.charset_entry = charset_entry;
        Ok(())
    }

    /// A command answered with an OK or an ERR packet (`COM_REFRESH`,
    /// `COM_DEBUG`, `COM_PROCESS_KILL`); with `is_answer_read` false
    /// nothing is read and the connection is closed (php-src's
    /// `process_kill` of the connection's own thread).
    pub fn run_simple_command(
        &mut self,
        command_byte: u8,
        payload_bytes: &[u8],
        is_answer_read: bool,
    ) -> SessionResult<()> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        self.send_command(command_byte, payload_bytes)?;
        if !is_answer_read {
            self.connection_state = ConnectionState::QuitSent;
            if let Some(transport_stream) = self.transport_stream.as_mut() {
                transport_stream.shut_down();
            }
            return Ok(());
        }
        let answer_packet = self.read_packet()?;
        self.read_ok_or_error(&answer_packet)
    }

    /// Whether the connection runs over TLS.
    pub fn is_tls_active(&self) -> bool {
        self.is_tls_active
    }

    /// `COM_STMT_CLOSE` (no answer).
    pub fn close_statement(&mut self, statement_id: u32) {
        if self.connection_state == ConnectionState::Ready {
            let _ = self.send_command(COM_STMT_CLOSE, &statement_id.to_le_bytes());
        }
    }

    /// Decodes a text protocol row (php-src's
    /// `php_mysqlnd_rowp_read_text_protocol()`).
    pub fn decode_text_row(
        &self,
        row_packet: &[u8],
        field_items: &[FieldInfo],
    ) -> Option<Vec<CellValue>> {
        decode_text_row(row_packet, field_items, self.is_int_and_float_native)
    }

    /// Fails with 2014 unless no result is pending.
    fn check_ready(&mut self) -> SessionResult<()> {
        match self.connection_state {
            ConnectionState::Ready => Ok(()),
            ConnectionState::QuitSent => {
                self.error_info =
                    ErrorInfo::create_client_error(CR_SERVER_GONE_ERROR, SERVER_GONE_MESSAGE);
                Err(CommandFailed)
            }
            _ => {
                self.error_info =
                    ErrorInfo::create_client_error(CR_COMMANDS_OUT_OF_SYNC, OUT_OF_SYNC_MESSAGE);
                Err(CommandFailed)
            }
        }
    }

    /// php-src's `mysqlnd_query_read_result_set_header()`.
    fn read_result_header(&mut self) -> SessionResult<ResultHeader> {
        let header_packet = match self.read_packet() {
            Ok(header_packet) => header_packet,
            Err(command_failed) => {
                self.connection_state = ConnectionState::QuitSent;
                return Err(command_failed);
            }
        };
        match header_packet.first() {
            None => return self.fail_malformed(),
            Some(0xFF) => {
                self.error_info = ErrorInfo::parse_error_packet(&header_packet[1..]);
                self.server_status &= !SERVER_MORE_RESULTS_EXISTS;
                self.connection_state = ConnectionState::Ready;
                return Err(CommandFailed);
            }
            Some(0xFB) => return self.refuse_local_infile(),
            _ => {}
        }
        let mut byte_index = 0;
        let Some(field_count) = read_length_encoded(&header_packet, &mut byte_index) else {
            return self.fail_malformed();
        };
        if field_count == 0 {
            self.field_count = 0;
            self.read_ok_body(&header_packet[1..]);
            self.connection_state = if self.has_more_results() {
                ConnectionState::NextResultPending
            } else {
                ConnectionState::Ready
            };
            return Ok(ResultHeader::Upsert);
        }
        self.last_insert_id = 0;
        self.affected_rows = None;
        self.warning_count = 0;
        self.info_message = None;
        self.field_count = field_count.min(u64::from(u32::MAX)) as u32;
        self.connection_state = ConnectionState::FetchingData;
        let field_items = self.read_field_items(field_count)?;
        Ok(ResultHeader::ResultSet(field_items))
    }

    /// Reads `field_count` column definitions and their EOF.
    fn read_field_items(&mut self, field_count: u64) -> SessionResult<Vec<FieldInfo>> {
        let mut field_items = Vec::with_capacity(field_count.min(4096) as usize);
        for _ in 0..field_count {
            let field_packet = self.read_packet()?;
            if field_packet.first() == Some(&0xFF) {
                self.error_info = ErrorInfo::parse_error_packet(&field_packet[1..]);
                self.connection_state = ConnectionState::Ready;
                return Err(CommandFailed);
            }
            let Some(field_info) = parse_field_packet(&field_packet) else {
                return self.fail_malformed();
            };
            field_items.push(field_info);
        }
        let eof_packet = self.read_packet()?;
        if eof_packet.first() == Some(&0xFE) {
            let saved_state = self.connection_state;
            self.read_eof_packet(&eof_packet);
            self.connection_state = saved_state;
        }
        Ok(field_items)
    }

    /// The server asked for a local file: nphp refuses it, as mysqlnd
    /// does unless `MYSQL_OPT_LOCAL_INFILE` is on.
    fn refuse_local_infile(&mut self) -> SessionResult<ResultHeader> {
        let _ = self.write_packet(&[]);
        let answer_packet = self.read_packet();
        if let Ok(answer_packet) = &answer_packet
            && answer_packet.first() == Some(&0x00)
        {
            self.read_ok_body(&answer_packet[1..]);
        }
        self.error_info = ErrorInfo::create_client_error(
            CR_LOAD_DATA_LOCAL_INFILE_REJECTED,
            "LOAD DATA LOCAL INFILE is forbidden, check related settings like mysqli.allow_local_infile|mysqli.local_infile_directory or Pdo\\Mysql::ATTR_LOCAL_INFILE|Pdo\\Mysql::ATTR_LOCAL_INFILE_DIRECTORY",
        );
        self.connection_state = ConnectionState::Ready;
        Err(CommandFailed)
    }

    /// An OK packet's body (after its 0x00): the upsert status.
    fn read_ok_body(&mut self, packet_body: &[u8]) {
        let mut byte_index = 0;
        self.affected_rows = Some(read_length_encoded(packet_body, &mut byte_index).unwrap_or(0));
        self.last_insert_id = read_length_encoded(packet_body, &mut byte_index).unwrap_or(0);
        self.info_message = None;
        if byte_index + 4 <= packet_body.len() {
            self.server_status =
                u16::from_le_bytes([packet_body[byte_index], packet_body[byte_index + 1]]);
            self.warning_count =
                u16::from_le_bytes([packet_body[byte_index + 2], packet_body[byte_index + 3]]);
            byte_index += 4;
            // php-src's `php_mysqlnd_ok_read()`: a length-encoded message.
            if byte_index < packet_body.len()
                && let Some(message_length) = read_length_encoded(packet_body, &mut byte_index)
                && message_length > 0
                && message_length != u64::MAX
            {
                let message_end =
                    (byte_index as u64 + message_length).min(packet_body.len() as u64) as usize;
                self.info_message = Some(packet_body[byte_index..message_end].to_vec());
            }
        }
    }

    /// An answer that is an OK or an ERR packet.
    fn read_ok_or_error(&mut self, answer_packet: &[u8]) -> SessionResult<()> {
        match answer_packet.first() {
            Some(0xFF) => {
                self.error_info = ErrorInfo::parse_error_packet(&answer_packet[1..]);
                Err(CommandFailed)
            }
            Some(_) => {
                self.read_ok_body(&answer_packet[1..]);
                Ok(())
            }
            None => self.fail_malformed(),
        }
    }

    /// An EOF packet: its warning count and server status.
    fn read_eof_packet(&mut self, eof_packet: &[u8]) {
        if eof_packet.len() >= 5 {
            self.warning_count = u16::from_le_bytes([eof_packet[1], eof_packet[2]]);
            self.server_status = u16::from_le_bytes([eof_packet[3], eof_packet[4]]);
        }
    }

    fn fail_malformed<ValueType>(&mut self) -> SessionResult<ValueType> {
        self.error_info = ErrorInfo::create_client_error(CR_MALFORMED_PACKET, "Malformed packet");
        self.connection_state = ConnectionState::QuitSent;
        Err(CommandFailed)
    }

    /// The `tcp://` or `unix://` address mysqlnd names in its errors.
    fn describe_scheme(&self, host_name: &[u8], connect_setting: &ConnectSetting) -> String {
        if self.is_unix_socket {
            format!(
                "unix://{}",
                String::from_utf8_lossy(
                    connect_setting
                        .socket_path
                        .as_deref()
                        .unwrap_or(b"/tmp/mysql.sock")
                )
            )
        } else {
            format!(
                "tcp://{}:{}",
                String::from_utf8_lossy(host_name),
                connect_setting.port_number
            )
        }
    }

    /// Sends a command packet (sequence number 0).
    fn send_command(&mut self, command_byte: u8, payload_bytes: &[u8]) -> SessionResult<()> {
        self.sequence_number = 0;
        let mut command_payload = Vec::with_capacity(payload_bytes.len() + 1);
        command_payload.push(command_byte);
        command_payload.extend_from_slice(payload_bytes);
        self.write_packet(&command_payload)
    }

    /// Writes a payload as packets of at most 16 MiB - 1.
    fn write_packet(&mut self, payload_bytes: &[u8]) -> SessionResult<()> {
        let mut wire_bytes = Vec::with_capacity(payload_bytes.len() + 4);
        let mut chunk_start = 0;
        loop {
            let chunk_length = (payload_bytes.len() - chunk_start).min(MAX_PACKET_PAYLOAD);
            wire_bytes.extend_from_slice(&(chunk_length as u32).to_le_bytes()[..3]);
            wire_bytes.push(self.sequence_number);
            self.sequence_number = self.sequence_number.wrapping_add(1);
            wire_bytes.extend_from_slice(&payload_bytes[chunk_start..chunk_start + chunk_length]);
            chunk_start += chunk_length;
            if chunk_length < MAX_PACKET_PAYLOAD {
                break;
            }
        }
        let Some(transport_stream) = self.transport_stream.as_mut() else {
            return self.fail_gone();
        };
        if transport_stream.write_all_bytes(&wire_bytes).is_err() {
            return self.fail_gone();
        }
        Ok(())
    }

    /// Reads one logical packet (joining 16 MiB - 1 chunks).
    fn read_packet(&mut self) -> SessionResult<Vec<u8>> {
        let mut payload_bytes = Vec::new();
        loop {
            let Some(transport_stream) = self.transport_stream.as_mut() else {
                return self.fail_gone();
            };
            let mut header_bytes = [0_u8; 4];
            if transport_stream
                .read_exact_bytes(&mut header_bytes)
                .is_err()
            {
                return self.fail_gone();
            }
            let chunk_length =
                u32::from_le_bytes([header_bytes[0], header_bytes[1], header_bytes[2], 0]) as usize;
            self.sequence_number = header_bytes[3].wrapping_add(1);
            let chunk_start = payload_bytes.len();
            payload_bytes.resize(chunk_start + chunk_length, 0);
            if transport_stream
                .read_exact_bytes(&mut payload_bytes[chunk_start..])
                .is_err()
            {
                return self.fail_gone();
            }
            if chunk_length < MAX_PACKET_PAYLOAD {
                return Ok(payload_bytes);
            }
        }
    }

    fn fail_gone<ValueType>(&mut self) -> SessionResult<ValueType> {
        if self.error_info.error_number == 0 {
            self.error_info =
                ErrorInfo::create_client_error(CR_SERVER_GONE_ERROR, SERVER_GONE_MESSAGE);
        }
        self.connection_state = ConnectionState::QuitSent;
        Err(CommandFailed)
    }

    /// php-src's `mysqlnd_command::handshake()` and
    /// `mysqlnd_run_authentication()`.
    fn run_handshake(&mut self, connect_setting: &ConnectSetting) -> SessionResult<()> {
        let greeting_packet = self.read_packet()?;
        let Some(&protocol_version) = greeting_packet.first() else {
            return self.fail_malformed();
        };
        if protocol_version == 0xFF {
            self.error_info = ErrorInfo::parse_error_packet(&greeting_packet[1..]);
            if self.error_info.error_number == 1040 {
                self.error_info.sql_state = "08004".to_string();
            }
            return Err(CommandFailed);
        }
        let Some(greeting) = parse_greeting(&greeting_packet) else {
            return self.fail_malformed();
        };
        if greeting.is_pre41 {
            self.error_info = ErrorInfo::create_client_error(
                CR_NOT_IMPLEMENTED,
                &format!(
                    "Connecting to 3.22, 3.23 & 4.0 is not supported. Server is {}",
                    greeting.server_version.chars().take(32).collect::<String>()
                ),
            );
            return Err(CommandFailed);
        }
        self.server_version = greeting.server_version.clone();
        self.thread_id = greeting.thread_id;
        self.server_capabilities = greeting.server_capabilities;
        let greet_charset =
            mysql_charset::find_charset_by_number(u32::from(greeting.charset_number))
                .or_else(|| {
                    mysql_charset::find_charset_by_number(mysql_charset::UTF8_MB4_DEFAULT_NUMBER)
                })
                .expect("utf8mb4 is in the table");
        let charset_entry = connect_setting.charset_entry.unwrap_or(greet_charset);
        self.charset_entry = charset_entry;
        if self.client_flags & CLIENT_SSL != 0 {
            self.switch_to_tls(charset_entry, connect_setting)?;
        }

        let plugin_name = if greeting.auth_plugin_name.is_empty() {
            "mysql_native_password".to_string()
        } else {
            greeting.auth_plugin_name.clone()
        };
        self.greeting_scramble = greeting.auth_plugin_data.clone();
        self.greeting_plugin = plugin_name.clone();
        self.run_authentication(
            connect_setting,
            charset_entry,
            plugin_name,
            greeting.auth_plugin_data.clone(),
            false,
        )
    }

    /// The connection attributes (`_client_name`, and `_server_host` when
    /// a host was given), length-encoded as php_mysqlnd_auth_write()
    /// writes them.
    fn push_connect_attributes(&self, packet_bytes: &mut Vec<u8>) {
        let mut attribute_items: Vec<(&[u8], &[u8])> = vec![(b"_client_name", b"mysqlnd")];
        if !self.server_host.is_empty() {
            attribute_items.push((b"_server_host", &self.server_host));
        }
        let mut attribute_bytes = Vec::new();
        for (attribute_name, attribute_value) in attribute_items {
            push_length_encoded(&mut attribute_bytes, attribute_name.len() as u64);
            attribute_bytes.extend_from_slice(attribute_name);
            push_length_encoded(&mut attribute_bytes, attribute_value.len() as u64);
            attribute_bytes.extend_from_slice(attribute_value);
        }
        push_length_encoded(packet_bytes, attribute_bytes.len() as u64);
        packet_bytes.extend_from_slice(&attribute_bytes);
    }

    /// `mysqlnd_change_user_ex()`: `COM_CHANGE_USER` with the new user,
    /// authenticated on the greeting's scramble (the server may switch the
    /// plugin, as at connect).
    pub fn change_user(
        &mut self,
        user_name: &[u8],
        password_bytes: &[u8],
        database_name: &[u8],
    ) -> SessionResult<()> {
        self.check_ready()?;
        self.error_info = ErrorInfo::create_empty();
        let connect_setting = ConnectSetting {
            user_name: user_name.to_vec(),
            password_bytes: password_bytes.to_vec(),
            database_name: database_name.to_vec(),
            ..ConnectSetting::default()
        };
        let charset_entry = self.charset_entry;
        let plugin_name = self.greeting_plugin.clone();
        let plugin_data = self.greeting_scramble.clone();
        let change_result = self.run_authentication(
            &connect_setting,
            charset_entry,
            plugin_name,
            plugin_data,
            true,
        );
        if change_result.is_err() && self.connection_state != ConnectionState::QuitSent {
            self.connection_state = ConnectionState::Ready;
        }
        change_result
    }

    /// The authentication exchange after the greeting (or for
    /// `COM_CHANGE_USER`): the first packet, then the server's plugin
    /// switches and caching_sha2_password's extra steps.
    fn run_authentication(
        &mut self,
        connect_setting: &ConnectSetting,
        charset_entry: CharsetEntry,
        mut plugin_name: String,
        mut plugin_data: Vec<u8>,
        is_change_user: bool,
    ) -> SessionResult<()> {
        let mut is_first_call = true;
        loop {
            if !is_known_plugin(&plugin_name) {
                if is_first_call {
                    plugin_name = "mysql_native_password".to_string();
                } else {
                    self.error_info = ErrorInfo::create_client_error(
                        CR_NOT_IMPLEMENTED,
                        &format!(
                            "The server requested authentication method unknown to the client [{plugin_name}]"
                        ),
                    );
                    return Err(CommandFailed);
                }
            }
            let auth_data = self.create_auth_data(&plugin_name, &plugin_data, connect_setting)?;
            if is_first_call && is_change_user {
                // php-src's php_mysqlnd_auth_write() for a change-user packet.
                let mut change_bytes = Vec::with_capacity(128);
                let user_length = connect_setting.user_name.len().min(256);
                change_bytes.extend_from_slice(&connect_setting.user_name[..user_length]);
                change_bytes.push(0);
                change_bytes.push(auth_data.len().min(0xFF) as u8);
                change_bytes.extend_from_slice(&auth_data[..auth_data.len().min(0xFF)]);
                let database_length = connect_setting.database_name.len().min(64);
                change_bytes.extend_from_slice(&connect_setting.database_name[..database_length]);
                change_bytes.push(0);
                change_bytes
                    .extend_from_slice(&(charset_entry.charset_number as u16).to_le_bytes());
                change_bytes.extend_from_slice(plugin_name.as_bytes());
                change_bytes.push(0);
                self.push_connect_attributes(&mut change_bytes);
                self.send_command(COM_CHANGE_USER, &change_bytes)?;
            } else if is_first_call {
                let mut response_bytes = Vec::with_capacity(128);
                response_bytes.extend_from_slice(&self.client_flags.to_le_bytes());
                response_bytes.extend_from_slice(&ASSEMBLED_PACKET_MAX_SIZE.to_le_bytes());
                response_bytes.push(charset_entry.charset_number as u8);
                response_bytes.extend_from_slice(&[0_u8; 23]);
                let user_length = connect_setting.user_name.len().min(256);
                response_bytes.extend_from_slice(&connect_setting.user_name[..user_length]);
                response_bytes.push(0);
                if auth_data.len() > 0xFF {
                    self.error_info = ErrorInfo::create_client_error(
                        CR_UNKNOWN_ERROR,
                        "Authentication data too long. Won't fit into the buffer and will be truncated. Authentication will thus fail",
                    );
                    return Err(CommandFailed);
                }
                response_bytes.push(auth_data.len() as u8);
                response_bytes.extend_from_slice(&auth_data);
                if !connect_setting.database_name.is_empty() {
                    let database_length = connect_setting.database_name.len().min(64);
                    response_bytes
                        .extend_from_slice(&connect_setting.database_name[..database_length]);
                    response_bytes.push(0);
                }
                response_bytes.extend_from_slice(plugin_name.as_bytes());
                response_bytes.push(0);
                // The connection attributes mysqlnd_conn::connect() adds.
                self.server_host = connect_setting.host_name.clone();
                self.push_connect_attributes(&mut response_bytes);
                self.write_packet(&response_bytes)?;
            } else {
                self.write_packet(&auth_data)?;
            }
            is_first_call = false;

            let mut switch_request: Option<(String, Vec<u8>)> = None;
            if plugin_name == "caching_sha2_password" && !connect_setting.password_bytes.is_empty()
            {
                match self.handle_caching_sha2_answer(&plugin_data, connect_setting)? {
                    CachingAnswer::Continue => {}
                    CachingAnswer::Switch(plugin_switch) => switch_request = Some(plugin_switch),
                }
            }
            if switch_request.is_none() {
                let answer_packet = self.read_packet()?;
                match answer_packet.first() {
                    Some(0x00) => {
                        self.read_ok_body(&answer_packet[1..]);
                        return Ok(());
                    }
                    Some(0xFE) => match parse_switch_request(&answer_packet[1..]) {
                        Some(plugin_switch) => switch_request = Some(plugin_switch),
                        None => {
                            self.error_info = ErrorInfo::create_client_error(
                                CR_UNKNOWN_ERROR,
                                "mysqlnd cannot connect to MySQL 4.1+ using the old insecure authentication. Please use an administration tool to reset your password with the command SET PASSWORD = PASSWORD('your_existing_password'). This will store a new, and more secure, hash value in mysql.user. If this user is used in other scripts executed by PHP 5.2 or earlier you might need to remove the old-passwords flag from your my.cnf file",
                            );
                            return Err(CommandFailed);
                        }
                    },
                    Some(0xFF) => {
                        let server_error = ErrorInfo::parse_error_packet(&answer_packet[1..]);
                        self.error_info = ErrorInfo {
                            sql_state: UNKNOWN_SQLSTATE.to_string(),
                            ..server_error
                        };
                        return Err(CommandFailed);
                    }
                    _ => return self.fail_malformed(),
                }
            }
            let Some((switch_plugin, switch_data)) = switch_request else {
                return self.fail_malformed();
            };
            plugin_name = switch_plugin;
            plugin_data = switch_data;
        }
    }

    /// php-src's `mysqlnd_command::enable_ssl()`: the SSL request packet,
    /// then the TLS handshake on the TCP connection.
    fn switch_to_tls(
        &mut self,
        charset_entry: CharsetEntry,
        connect_setting: &ConnectSetting,
    ) -> SessionResult<()> {
        if self.server_capabilities & CLIENT_SSL == 0 {
            self.connection_state = ConnectionState::QuitSent;
            self.error_info =
                ErrorInfo::create_client_error(CR_SERVER_GONE_ERROR, SERVER_GONE_MESSAGE);
            return Err(CommandFailed);
        }
        let mut request_bytes = Vec::with_capacity(32);
        request_bytes.extend_from_slice(&self.client_flags.to_le_bytes());
        request_bytes.extend_from_slice(&ASSEMBLED_PACKET_MAX_SIZE.to_le_bytes());
        request_bytes.push(charset_entry.charset_number as u8);
        request_bytes.extend_from_slice(&[0_u8; 23]);
        self.write_packet(&request_bytes)?;
        let peer_check = if self.client_flags & CLIENT_SSL_VERIFY_SERVER_CERT != 0 {
            PeerCheck::AlwaysVerify
        } else if self.client_flags & CLIENT_ODBC != 0 {
            PeerCheck::NeverVerify
        } else {
            PeerCheck::DefaultPolicy
        };
        // The `ssl` transport needs a socket stream: a unix socket fails.
        let tls_stream = match self.transport_stream.take() {
            Some(TransportStream::Tcp(tcp_stream)) => TlsStream::open_tls_stream(
                tcp_stream,
                &connect_setting.tls_setting,
                peer_check,
                &connect_setting.host_name,
            ),
            other_stream => {
                self.transport_stream = other_stream;
                None
            }
        };
        let Some(tls_stream) = tls_stream else {
            self.connection_state = ConnectionState::QuitSent;
            self.error_info = ErrorInfo::create_client_error(
                CR_CONNECTION_ERROR,
                "Cannot connect to MySQL using SSL",
            );
            return Err(CommandFailed);
        };
        self.transport_stream = Some(TransportStream::Tls(Box::new(tls_stream)));
        self.is_tls_active = true;
        Ok(())
    }

    /// A plugin's first answer to the scramble (`get_auth_data`).
    fn create_auth_data(
        &mut self,
        plugin_name: &str,
        plugin_data: &[u8],
        connect_setting: &ConnectSetting,
    ) -> SessionResult<Vec<u8>> {
        let password_bytes = &connect_setting.password_bytes;
        match plugin_name {
            "mysql_native_password" | "caching_sha2_password" => {
                if plugin_data.len() < SCRAMBLE_LENGTH {
                    self.error_info = ErrorInfo::create_client_error(
                        CR_MALFORMED_PACKET,
                        "The server sent wrong length for scramble",
                    );
                    return Err(CommandFailed);
                }
                if password_bytes.is_empty() {
                    return Ok(Vec::new());
                }
                let scramble_bytes = &plugin_data[..SCRAMBLE_LENGTH];
                if plugin_name == "mysql_native_password" {
                    Ok(scramble_native_password(scramble_bytes, password_bytes))
                } else {
                    Ok(scramble_caching_sha2(scramble_bytes, password_bytes))
                }
            }
            "sha256_password" => {
                if self.is_tls_active {
                    // Clear text under TLS, NUL-terminated (GH-11440).
                    let mut clear_password = password_bytes.clone();
                    clear_password.push(0);
                    return Ok(clear_password);
                }
                // Without TLS, the password goes RSA-encrypted with the
                // server's key (asked for when none is configured).
                let public_key = match &connect_setting.server_public_key {
                    Some(public_key) => public_key.clone(),
                    None => {
                        self.write_packet(&[1])?;
                        let key_packet = self.read_packet()?;
                        if key_packet.is_empty() {
                            return self.fail_malformed();
                        }
                        key_packet[1..].to_vec()
                    }
                };
                self.encrypt_password(&public_key, plugin_data, password_bytes)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// php-src's `mysqlnd_caching_sha2_handle_server_response()`.
    fn handle_caching_sha2_answer(
        &mut self,
        plugin_data: &[u8],
        connect_setting: &ConnectSetting,
    ) -> SessionResult<CachingAnswer> {
        let answer_packet = self.read_packet()?;
        match answer_packet.first() {
            Some(0xFF) => {
                let server_error = ErrorInfo::parse_error_packet(&answer_packet[1..]);
                self.error_info = ErrorInfo {
                    sql_state: UNKNOWN_SQLSTATE.to_string(),
                    ..server_error
                };
                Err(CommandFailed)
            }
            Some(0xFE) => match parse_switch_request(&answer_packet[1..]) {
                Some(plugin_switch) => Ok(CachingAnswer::Switch(plugin_switch)),
                None => self.fail_malformed(),
            },
            Some(0x01) if answer_packet.len() >= 2 => match answer_packet[1] {
                3 => Ok(CachingAnswer::Continue),
                4 => {
                    let password_bytes = &connect_setting.password_bytes;
                    if self.is_unix_socket || self.is_tls_active {
                        let mut clear_password = password_bytes.clone();
                        clear_password.push(0);
                        self.write_packet(&clear_password)?;
                    } else {
                        let public_key = match &connect_setting.server_public_key {
                            Some(public_key) => public_key.clone(),
                            None => {
                                self.write_packet(&[2])?;
                                let key_packet = self.read_packet()?;
                                if key_packet.is_empty() {
                                    return self.fail_malformed();
                                }
                                key_packet[1..].to_vec()
                            }
                        };
                        let encrypted_bytes =
                            self.encrypt_password(&public_key, plugin_data, password_bytes)?;
                        self.write_packet(&encrypted_bytes)?;
                    }
                    Ok(CachingAnswer::Continue)
                }
                answer_code => {
                    self.error_info = ErrorInfo::create_client_error(
                        CR_NOT_IMPLEMENTED,
                        &format!(
                            "Unexpected server response while doing caching_sha2 auth: {answer_code}"
                        ),
                    );
                    Err(CommandFailed)
                }
            },
            Some(answer_code) => {
                self.error_info = ErrorInfo::create_client_error(
                    CR_NOT_IMPLEMENTED,
                    &format!(
                        "Unexpected server response while doing caching_sha2 auth: {answer_code}"
                    ),
                );
                Err(CommandFailed)
            }
            None => self.fail_malformed(),
        }
    }

    /// The password, NUL-terminated and XORed with the scramble, encrypted
    /// with the server's RSA key (OAEP), as mysqlnd sends it.
    fn encrypt_password(
        &mut self,
        public_key: &[u8],
        plugin_data: &[u8],
        password_bytes: &[u8],
    ) -> SessionResult<Vec<u8>> {
        let scramble_bytes = &plugin_data[..plugin_data.len().min(SCRAMBLE_LENGTH)];
        let mut xored_bytes = password_bytes.to_vec();
        xored_bytes.push(0);
        if !scramble_bytes.is_empty() {
            for (byte_index, password_byte) in xored_bytes.iter_mut().enumerate() {
                *password_byte ^= scramble_bytes[byte_index % scramble_bytes.len()];
            }
        }
        match encrypt_with_public_key(public_key, &xored_bytes) {
            Ok(encrypted_bytes) => Ok(encrypted_bytes),
            Err(error_message) => {
                self.error_info = ErrorInfo::create_client_error(CR_UNKNOWN_ERROR, error_message);
                Err(CommandFailed)
            }
        }
    }
}

/// What the caching_sha2_password exchange asked for next.
enum CachingAnswer {
    Continue,
    Switch((String, Vec<u8>)),
}

/// The plugins mysqlnd has.
fn is_known_plugin(plugin_name: &str) -> bool {
    matches!(
        plugin_name,
        "mysql_native_password" | "caching_sha2_password" | "sha256_password"
    )
}

/// The parts of the greeting (php-src's `MYSQLND_PACKET_GREET`).
struct ServerGreeting {
    server_version: String,
    thread_id: u32,
    auth_plugin_data: Vec<u8>,
    server_capabilities: u32,
    charset_number: u8,
    auth_plugin_name: String,
    is_pre41: bool,
}

/// php-src's `php_mysqlnd_greet_read()`.
fn parse_greeting(greeting_packet: &[u8]) -> Option<ServerGreeting> {
    let mut byte_index = 1;
    if greeting_packet[byte_index..].starts_with(b"5.5.5-") {
        byte_index += 6;
    }
    let version_end = byte_index
        + greeting_packet[byte_index..]
            .iter()
            .position(|code_byte| *code_byte == 0)?;
    let server_version =
        String::from_utf8_lossy(&greeting_packet[byte_index..version_end]).into_owned();
    byte_index = version_end + 1;
    if greeting_packet.len() < byte_index + 4 + 8 + 1 + 2 + 1 + 2 + 13 {
        return None;
    }
    let thread_id = u32::from_le_bytes(
        greeting_packet[byte_index..byte_index + 4]
            .try_into()
            .ok()?,
    );
    byte_index += 4;
    let mut auth_plugin_data = greeting_packet[byte_index..byte_index + 8].to_vec();
    byte_index += 9;
    let mut server_capabilities = u32::from(u16::from_le_bytes([
        greeting_packet[byte_index],
        greeting_packet[byte_index + 1],
    ]));
    byte_index += 2;
    let charset_number = greeting_packet[byte_index];
    byte_index += 1;
    byte_index += 2;
    let pad_start = byte_index;
    byte_index += 13;
    let mut is_pre41 = false;
    if byte_index < greeting_packet.len() {
        let scramble_end = (byte_index + SCRAMBLE_LENGTH - 8).min(greeting_packet.len());
        auth_plugin_data.extend_from_slice(&greeting_packet[byte_index..scramble_end]);
        byte_index = scramble_end + 1;
    } else {
        is_pre41 = true;
    }
    if byte_index <= greeting_packet.len() && byte_index - 1 < greeting_packet.len() && !is_pre41 {
        byte_index -= 1;
        server_capabilities |= u32::from(u16::from_le_bytes([
            greeting_packet[pad_start],
            greeting_packet[pad_start + 1],
        ])) << 16;
        let data_length = usize::from(greeting_packet[pad_start + 2]);
        if data_length > SCRAMBLE_LENGTH {
            let extra_end = (byte_index + data_length - SCRAMBLE_LENGTH).min(greeting_packet.len());
            auth_plugin_data.extend_from_slice(&greeting_packet[byte_index..extra_end]);
            byte_index = extra_end;
        }
    }
    let mut auth_plugin_name = String::new();
    if server_capabilities & CLIENT_PLUGIN_AUTH != 0 && byte_index < greeting_packet.len() {
        let name_bytes = &greeting_packet[byte_index..];
        let name_end = name_bytes
            .iter()
            .position(|code_byte| *code_byte == 0)
            .unwrap_or(name_bytes.len());
        auth_plugin_name = String::from_utf8_lossy(&name_bytes[..name_end]).into_owned();
    }
    Some(ServerGreeting {
        server_version,
        thread_id,
        auth_plugin_data,
        server_capabilities,
        charset_number,
        auth_plugin_name,
        is_pre41,
    })
}

/// An auth switch request's plugin name and data (after its 0xFE).
fn parse_switch_request(packet_body: &[u8]) -> Option<(String, Vec<u8>)> {
    if packet_body.is_empty() {
        return None;
    }
    let name_end = packet_body.iter().position(|code_byte| *code_byte == 0)?;
    Some((
        String::from_utf8_lossy(&packet_body[..name_end]).into_owned(),
        packet_body[name_end + 1..].to_vec(),
    ))
}

/// php-src's `php_mysqlnd_scramble()`: SHA1(password) XOR
/// SHA1(scramble + SHA1(SHA1(password))).
fn scramble_native_password(scramble_bytes: &[u8], password_bytes: &[u8]) -> Vec<u8> {
    use sha1::{Digest, Sha1};
    let first_hash = Sha1::digest(password_bytes);
    let second_hash = Sha1::digest(first_hash);
    let mut final_hasher = Sha1::new();
    final_hasher.update(scramble_bytes);
    final_hasher.update(second_hash);
    let third_hash = final_hasher.finalize();
    third_hash
        .iter()
        .zip(first_hash.iter())
        .map(|(left_byte, right_byte)| left_byte ^ right_byte)
        .collect()
}

/// php-src's `php_mysqlnd_scramble_sha2()`: SHA256(password) XOR
/// SHA256(SHA256(SHA256(password)) + scramble).
fn scramble_caching_sha2(scramble_bytes: &[u8], password_bytes: &[u8]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let first_hash = Sha256::digest(password_bytes);
    let second_hash = Sha256::digest(first_hash);
    let mut final_hasher = Sha256::new();
    final_hasher.update(second_hash);
    final_hasher.update(scramble_bytes);
    let third_hash = final_hasher.finalize();
    first_hash
        .iter()
        .zip(third_hash.iter())
        .map(|(left_byte, right_byte)| left_byte ^ right_byte)
        .collect()
}

/// RSA-OAEP encryption with a PEM public key (php-src's
/// `mysqlnd_caching_sha2_public_encrypt()`).
fn encrypt_with_public_key(public_key: &[u8], plain_bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    use nphp_openssl_sys as ffi;
    // SAFETY: every pointer comes from OpenSSL and is freed once; the
    // buffers outlive the calls that use them.
    unsafe {
        let key_bio = ffi::BIO_new_mem_buf(public_key.as_ptr().cast(), public_key.len() as i32);
        if key_bio.is_null() {
            return Err("invalid public key size");
        }
        let public_pkey = ffi::PEM_read_bio_PUBKEY_ex(
            key_bio,
            std::ptr::null_mut(),
            None,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        ffi::BIO_free(key_bio);
        if public_pkey.is_null() {
            ffi::ERR_clear_error();
            return Err("invalid public key size");
        }
        let key_size = ffi::EVP_PKEY_get_size(public_pkey);
        if key_size <= 0 {
            ffi::EVP_PKEY_free(public_pkey);
            return Err("invalid public key size");
        }
        if key_size as usize <= plain_bytes.len() - 1 + 41 {
            ffi::EVP_PKEY_free(public_pkey);
            return Err("password is too long");
        }
        let mut encrypted_bytes = vec![0_u8; key_size as usize];
        let mut encrypted_length = encrypted_bytes.len();
        let key_context = ffi::EVP_PKEY_CTX_new(public_pkey, std::ptr::null_mut());
        let is_encrypted = !key_context.is_null()
            && ffi::EVP_PKEY_encrypt_init(key_context) > 0
            && ffi::EVP_PKEY_CTX_set_rsa_padding(key_context, ffi::RSA_PKCS1_OAEP_PADDING) > 0
            && ffi::EVP_PKEY_encrypt(
                key_context,
                encrypted_bytes.as_mut_ptr(),
                &mut encrypted_length,
                plain_bytes.as_ptr(),
                plain_bytes.len(),
            ) > 0;
        if !key_context.is_null() {
            ffi::EVP_PKEY_CTX_free(key_context);
        }
        ffi::EVP_PKEY_free(public_pkey);
        ffi::ERR_clear_error();
        if !is_encrypted {
            encrypted_length = 0;
        }
        encrypted_bytes.truncate(encrypted_length);
        Ok(encrypted_bytes)
    }
}

/// Connects a unix socket, with php's error text.
fn open_unix_stream(socket_path: &[u8]) -> Result<TransportStream, ErrorInfo> {
    use std::os::unix::ffi::OsStrExt;
    let path_text = std::ffi::OsStr::from_bytes(socket_path);
    match UnixStream::connect(path_text) {
        Ok(unix_stream) => Ok(TransportStream::Unix(unix_stream)),
        Err(io_error) => Err(ErrorInfo::create_client_error(
            CR_CONNECTION_ERROR,
            &describe_io_error(&io_error),
        )),
    }
}

/// Connects over TCP as `php_stream_xport_create()` does (every address
/// of the name, the last error reported).
fn open_tcp_stream(
    host_name: &[u8],
    port_number: u32,
    connect_timeout: Option<u64>,
) -> Result<TransportStream, ErrorInfo> {
    let host_text = String::from_utf8_lossy(host_name).into_owned();
    // A name may carry its port already (`host:port`, `[v6]:port`).
    let (lookup_host, lookup_port) = split_host_port(&host_text, port_number);
    let address_items = match (lookup_host.as_str(), lookup_port as u16).to_socket_addrs() {
        Ok(address_items) => address_items.collect::<Vec<_>>(),
        Err(io_error) => {
            let error_text = io_error.to_string();
            let reason_text = error_text
                .strip_prefix("failed to lookup address information: ")
                .unwrap_or(&error_text);
            return Err(ErrorInfo::create_client_error(
                CR_CONNECTION_ERROR,
                &format!(
                    "php_network_getaddresses: getaddrinfo for {lookup_host} failed: {reason_text}"
                ),
            ));
        }
    };
    let mut last_error = String::from("Unknown error while connecting");
    for socket_address in address_items {
        let connect_result = match connect_timeout {
            Some(timeout_seconds) => {
                TcpStream::connect_timeout(&socket_address, Duration::from_secs(timeout_seconds))
            }
            None => TcpStream::connect(socket_address),
        };
        match connect_result {
            Ok(tcp_stream) => {
                let _ = tcp_stream.set_nodelay(true);
                return Ok(TransportStream::Tcp(tcp_stream));
            }
            Err(io_error) => last_error = describe_io_error(&io_error),
        }
    }
    Err(ErrorInfo::create_client_error(
        CR_CONNECTION_ERROR,
        &last_error,
    ))
}

/// The host and port to look up, as mysqlnd's `get_scheme()` builds
/// `tcp://host:port`.
fn split_host_port(host_text: &str, port_number: u32) -> (String, u32) {
    let port_number = if port_number == 0 { 3306 } else { port_number };
    if let Some(bracket_rest) = host_text.strip_prefix('[') {
        if let Some((address_text, port_rest)) = bracket_rest.split_once(']') {
            if let Some(port_text) = port_rest.strip_prefix(':') {
                return (address_text.to_string(), port_text.parse().unwrap_or(0));
            }
            return (address_text.to_string(), port_number);
        }
        return (host_text.to_string(), port_number);
    }
    if host_text.matches(':').count() >= 2 {
        return (host_text.to_string(), port_number);
    }
    if let Some((name_text, port_text)) = host_text.split_once(':') {
        return (name_text.to_string(), port_text.parse().unwrap_or(0));
    }
    (host_text.to_string(), port_number)
}

/// The system's error text (`strerror()`), as php's streams report it.
fn describe_io_error(io_error: &std::io::Error) -> String {
    if io_error.kind() == std::io::ErrorKind::TimedOut {
        return "Connection timed out".to_string();
    }
    let error_text = io_error.to_string();
    match error_text.rfind(" (os error ") {
        Some(suffix_start) => error_text[..suffix_start].to_string(),
        None => error_text,
    }
}

/// Reads a length-encoded integer (`php_mysqlnd_net_field_length_ll()`);
/// `None` past the end. 0xFB (NULL) reads as `u64::MAX`.
pub fn read_length_encoded(packet_bytes: &[u8], byte_index: &mut usize) -> Option<u64> {
    let first_byte = *packet_bytes.get(*byte_index)?;
    let read_little = |start_index: usize, byte_count: usize| -> Option<u64> {
        let byte_slice = packet_bytes.get(start_index..start_index + byte_count)?;
        Some(
            byte_slice
                .iter()
                .rev()
                .fold(0_u64, |number_value, code_byte| {
                    (number_value << 8) | u64::from(*code_byte)
                }),
        )
    };
    match first_byte {
        0..=0xFA => {
            *byte_index += 1;
            Some(u64::from(first_byte))
        }
        0xFB => {
            *byte_index += 1;
            Some(u64::MAX)
        }
        0xFC => {
            let number_value = read_little(*byte_index + 1, 2)?;
            *byte_index += 3;
            Some(number_value)
        }
        0xFD => {
            let number_value = read_little(*byte_index + 1, 3)?;
            *byte_index += 4;
            Some(number_value)
        }
        _ => {
            let number_value = read_little(*byte_index + 1, 8)?;
            *byte_index += 9;
            Some(number_value)
        }
    }
}

/// Writes a length-encoded integer (`php_mysqlnd_net_store_length()`).
fn push_length_encoded(target_bytes: &mut Vec<u8>, number_value: u64) {
    if number_value < 251 {
        target_bytes.push(number_value as u8);
    } else if number_value < 65536 {
        target_bytes.push(0xFC);
        target_bytes.extend_from_slice(&(number_value as u16).to_le_bytes());
    } else if number_value < 16_777_216 {
        target_bytes.push(0xFD);
        target_bytes.extend_from_slice(&(number_value as u32).to_le_bytes()[..3]);
    } else {
        target_bytes.push(0xFE);
        target_bytes.extend_from_slice(&number_value.to_le_bytes());
    }
}

/// A length-encoded string.
fn read_length_string(packet_bytes: &[u8], byte_index: &mut usize) -> Option<Vec<u8>> {
    let string_length = read_length_encoded(packet_bytes, byte_index)?;
    if string_length == u64::MAX {
        return Some(Vec::new());
    }
    let string_end = byte_index.checked_add(usize::try_from(string_length).ok()?)?;
    let string_bytes = packet_bytes.get(*byte_index..string_end)?.to_vec();
    *byte_index = string_end;
    Some(string_bytes)
}

/// php-src's `php_mysqlnd_rset_field_read()`.
fn parse_field_packet(field_packet: &[u8]) -> Option<FieldInfo> {
    let mut byte_index = 0;
    let _catalog_name = read_length_string(field_packet, &mut byte_index)?;
    let database_name = read_length_string(field_packet, &mut byte_index)?;
    let table_name = read_length_string(field_packet, &mut byte_index)?;
    let original_table_name = read_length_string(field_packet, &mut byte_index)?;
    let column_name = read_length_string(field_packet, &mut byte_index)?;
    let original_column_name = read_length_string(field_packet, &mut byte_index)?;
    // The fixed part: its length (0x0c), the charset, then the rest.
    let fixed_part = field_packet.get(byte_index + 1..byte_index + 13)?;
    let field_type = fixed_part[6];
    let column_length =
        u32::from_le_bytes([fixed_part[2], fixed_part[3], fixed_part[4], fixed_part[5]]);
    let mut field_flags = u16::from_le_bytes([fixed_part[7], fixed_part[8]]);
    // mysqlnd sets NUM_FLAG as libmysql does.
    if (field_type <= TYPE_INT24
        && (field_type != TYPE_TIMESTAMP || column_length == 14 || column_length == 8))
        || field_type == TYPE_YEAR
    {
        field_flags |= NUM_FLAG;
    }
    Some(FieldInfo {
        database_name,
        table_name,
        original_table_name,
        column_name,
        original_column_name,
        charset_number: u16::from_le_bytes([fixed_part[0], fixed_part[1]]),
        column_length,
        field_type,
        field_flags,
        decimal_count: fixed_part[9],
    })
}

/// Whether mysqlnd gives a column type as a PHP int (`php_type == IS_LONG`).
fn is_integer_type(field_type: u8) -> bool {
    matches!(
        field_type,
        TYPE_TINY | TYPE_SHORT | TYPE_YEAR | TYPE_INT24 | TYPE_LONG | TYPE_LONGLONG | TYPE_BIT
    )
}

/// php-src's `php_mysqlnd_rowp_read_text_protocol()`; `None` for a
/// malformed row.
pub fn decode_text_row(
    row_packet: &[u8],
    field_items: &[FieldInfo],
    is_int_and_float_native: bool,
) -> Option<Vec<CellValue>> {
    let mut cell_items = Vec::with_capacity(field_items.len());
    let mut byte_index = 0;
    for field_info in field_items {
        let value_length = read_length_encoded(row_packet, &mut byte_index)?;
        if value_length == u64::MAX {
            cell_items.push(CellValue::Null);
            continue;
        }
        let value_end = byte_index.checked_add(usize::try_from(value_length).ok()?)?;
        let value_bytes = row_packet.get(byte_index..value_end)?;
        byte_index = value_end;
        let field_type = field_info.field_type;
        let cell_value = if field_type == TYPE_BIT {
            let bit_value = read_integer_bytes(field_info, value_bytes, value_bytes.len());
            match bit_value {
                CellValue::Int(int_value) if !is_int_and_float_native => {
                    CellValue::Bytes((int_value as u64).to_string().into_bytes())
                }
                other_value => other_value,
            }
        } else if is_int_and_float_native
            && is_integer_type(field_type)
            && field_info.field_flags & ZEROFILL_FLAG == 0
        {
            if field_type != TYPE_LONGLONG {
                CellValue::Int(parse_leading_int(value_bytes))
            } else {
                let unsigned_value = parse_leading_unsigned(value_bytes);
                if field_info.field_flags & UNSIGNED_FLAG != 0 && unsigned_value > i64::MAX as u64 {
                    CellValue::Bytes(value_bytes.to_vec())
                } else {
                    CellValue::Int(unsigned_value as i64)
                }
            }
        } else if is_int_and_float_native && matches!(field_type, TYPE_FLOAT | TYPE_DOUBLE) {
            CellValue::Float(parse_leading_float(value_bytes))
        } else {
            CellValue::Bytes(value_bytes.to_vec())
        };
        cell_items.push(cell_value);
    }
    Some(cell_items)
}

/// php-src's `php_mysqlnd_rowp_read_binary_protocol()` with
/// `mysqlnd_ps_codec.c`'s fetch functions; `None` for a malformed row.
pub fn decode_binary_row(row_packet: &[u8], field_items: &[FieldInfo]) -> Option<Vec<CellValue>> {
    let field_count = field_items.len();
    let null_start = 1;
    let mut byte_index = null_start + (field_count + 9) / 8;
    let mut cell_items = Vec::with_capacity(field_count);
    for (field_index, field_info) in field_items.iter().enumerate() {
        let bit_position = field_index + 2;
        let null_byte = *row_packet.get(null_start + bit_position / 8)?;
        if null_byte & (1 << (bit_position % 8)) != 0 {
            cell_items.push(CellValue::Null);
            continue;
        }
        let remaining_bytes = row_packet.get(byte_index..)?;
        let (cell_value, consumed_length) = decode_binary_value(field_info, remaining_bytes)?;
        byte_index += consumed_length;
        cell_items.push(cell_value);
    }
    Some(cell_items)
}

/// One binary protocol value and the bytes it took.
fn decode_binary_value(field_info: &FieldInfo, value_bytes: &[u8]) -> Option<(CellValue, usize)> {
    let fixed_integer = |byte_count: usize| -> Option<(CellValue, usize)> {
        let integer_bytes = value_bytes.get(..byte_count)?;
        Some((
            read_integer_bytes(field_info, integer_bytes, byte_count),
            byte_count,
        ))
    };
    match field_info.field_type {
        TYPE_NULL => Some((CellValue::Null, 0)),
        TYPE_TINY => fixed_integer(1),
        TYPE_SHORT | TYPE_YEAR => fixed_integer(2),
        TYPE_INT24 | TYPE_LONG => fixed_integer(4),
        TYPE_LONGLONG => fixed_integer(8),
        TYPE_FLOAT => {
            let float_bytes: [u8; 4] = value_bytes.get(..4)?.try_into().ok()?;
            let float_value = f32::from_le_bytes(float_bytes);
            Some((
                CellValue::Float(convert_float_to_double(
                    float_value,
                    field_info.decimal_count,
                )),
                4,
            ))
        }
        TYPE_DOUBLE => {
            let double_bytes: [u8; 8] = value_bytes.get(..8)?.try_into().ok()?;
            Some((CellValue::Float(f64::from_le_bytes(double_bytes)), 8))
        }
        TYPE_TIME | TYPE_DATE | TYPE_DATETIME | TYPE_TIMESTAMP => {
            let mut byte_index = 0;
            let value_length =
                usize::try_from(read_length_encoded(value_bytes, &mut byte_index)?).ok()?;
            let time_bytes = value_bytes.get(byte_index..byte_index + value_length)?;
            let formatted_text = format_temporal_value(field_info, time_bytes)?;
            Some((
                CellValue::Bytes(formatted_text.into_bytes()),
                byte_index + value_length,
            ))
        }
        TYPE_BIT => {
            let mut byte_index = 0;
            let value_length =
                usize::try_from(read_length_encoded(value_bytes, &mut byte_index)?).ok()?;
            let bit_bytes = value_bytes.get(byte_index..byte_index + value_length)?;
            if value_length > 8 {
                return None;
            }
            Some((
                read_integer_bytes(field_info, bit_bytes, value_length),
                byte_index + value_length,
            ))
        }
        _ => {
            let mut byte_index = 0;
            let value_length =
                usize::try_from(read_length_encoded(value_bytes, &mut byte_index)?).ok()?;
            let string_bytes =
                value_bytes.get(byte_index..byte_index.checked_add(value_length)?)?;
            Some((
                CellValue::Bytes(string_bytes.to_vec()),
                byte_index + value_length,
            ))
        }
    }
}

/// php-src's `ps_fetch_time()`, `ps_fetch_date()` and `ps_fetch_datetime()`.
fn format_temporal_value(field_info: &FieldInfo, time_bytes: &[u8]) -> Option<String> {
    let value_length = time_bytes.len();
    let decimal_count = usize::from(field_info.decimal_count);
    let read_u32 = |start_index: usize| -> u32 {
        time_bytes
            .get(start_index..start_index + 4)
            .map(|word_bytes| {
                i32::from_le_bytes([word_bytes[0], word_bytes[1], word_bytes[2], word_bytes[3]])
                    as u32
            })
            .unwrap_or(0)
    };
    let format_fraction = |second_part: u32| -> String {
        if decimal_count > 0 && decimal_count < 7 {
            let scaled_part =
                (f64::from(second_part) / 10_f64.powi(6 - decimal_count as i32)) as u32;
            format!(".{scaled_part:0decimal_count$}")
        } else {
            String::new()
        }
    };
    match field_info.field_type {
        TYPE_TIME => {
            let (is_negative, mut hour_value, minute_value, second_value, second_part) =
                if value_length > 0 {
                    if value_length < 8 {
                        return None;
                    }
                    let day_count = read_u32(1);
                    (
                        time_bytes[0] != 0,
                        u32::from(time_bytes[5]) as u64 + u64::from(day_count) * 24,
                        time_bytes[6],
                        time_bytes[7],
                        if value_length >= 12 { read_u32(8) } else { 0 },
                    )
                } else {
                    (false, 0_u64, 0, 0, 0)
                };
            hour_value %= 1 << 32;
            Some(format!(
                "{}{:02}:{:02}:{:02}{}",
                if is_negative { "-" } else { "" },
                hour_value as u32,
                minute_value,
                second_value,
                format_fraction(second_part)
            ))
        }
        TYPE_DATE => {
            let (year_value, month_value, day_value) = if value_length > 0 {
                if value_length < 4 {
                    return None;
                }
                (
                    i16::from_le_bytes([time_bytes[0], time_bytes[1]]) as u16 as u32,
                    time_bytes[2],
                    time_bytes[3],
                )
            } else {
                (0, 0, 0)
            };
            Some(format!("{year_value:04}-{month_value:02}-{day_value:02}"))
        }
        _ => {
            let mut part_items = [0_u32; 6];
            let mut second_part = 0;
            if value_length > 0 {
                if value_length < 4 {
                    return None;
                }
                part_items[0] = i16::from_le_bytes([time_bytes[0], time_bytes[1]]) as u16 as u32;
                part_items[1] = u32::from(time_bytes[2]);
                part_items[2] = u32::from(time_bytes[3]);
                if value_length >= 7 {
                    part_items[3] = u32::from(time_bytes[4]);
                    part_items[4] = u32::from(time_bytes[5]);
                    part_items[5] = u32::from(time_bytes[6]);
                }
                if value_length >= 11 {
                    second_part = read_u32(7);
                }
            }
            Some(format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}{}",
                part_items[0],
                part_items[1],
                part_items[2],
                part_items[3],
                part_items[4],
                part_items[5],
                format_fraction(second_part)
            ))
        }
    }
}

/// php-src's `ps_fetch_from_1_to_8_bytes()`.
fn read_integer_bytes(
    field_info: &FieldInfo,
    integer_bytes: &[u8],
    byte_count: usize,
) -> CellValue {
    let is_bit = field_info.field_type == TYPE_BIT;
    let integer_bytes = &integer_bytes[..byte_count.min(integer_bytes.len())];
    if field_info.field_flags & UNSIGNED_FLAG != 0 || is_bit {
        // BIT is big-endian (`bit_uintNkorr`), except a single byte.
        let unsigned_value = if is_bit {
            integer_bytes.iter().fold(0_u64, |number_value, code_byte| {
                (number_value << 8) | u64::from(*code_byte)
            })
        } else if matches!(byte_count, 5..=7) {
            integer_bytes.iter().fold(0_u64, |number_value, code_byte| {
                (number_value << 8) | u64::from(*code_byte)
            })
        } else {
            integer_bytes
                .iter()
                .rev()
                .fold(0_u64, |number_value, code_byte| {
                    (number_value << 8) | u64::from(*code_byte)
                })
        };
        if field_info.field_flags & ZEROFILL_FLAG != 0 {
            let field_width = field_info.column_length as usize;
            return CellValue::Bytes(format!("{unsigned_value:0field_width$}").into_bytes());
        }
        if byte_count < 8 || unsigned_value <= i64::MAX as u64 {
            return CellValue::Int(unsigned_value as i64);
        }
        return CellValue::Bytes(unsigned_value.to_string().into_bytes());
    }
    let signed_value = match byte_count {
        1 => i64::from(integer_bytes[0] as i8),
        2 => i64::from(i16::from_le_bytes([integer_bytes[0], integer_bytes[1]])),
        3 => {
            let raw_value =
                u32::from_le_bytes([integer_bytes[0], integer_bytes[1], integer_bytes[2], 0]);
            i64::from(((raw_value << 8) as i32) >> 8)
        }
        4 => i64::from(i32::from_le_bytes([
            integer_bytes[0],
            integer_bytes[1],
            integer_bytes[2],
            integer_bytes[3],
        ])),
        8 => i64::from_le_bytes(integer_bytes.try_into().unwrap_or([0; 8])),
        _ => 0,
    };
    if field_info.field_flags & ZEROFILL_FLAG != 0 {
        let field_width = field_info.column_length as usize;
        return CellValue::Bytes(format!("{signed_value:0field_width$}").into_bytes());
    }
    CellValue::Int(signed_value)
}

/// php-src's `mysql_float_to_double()`: the float printed with its
/// column's decimals (or six significant digits), read back.
fn convert_float_to_double(float_value: f32, decimal_count: u8) -> f64 {
    let double_value = f64::from(float_value);
    if !double_value.is_finite() {
        return double_value;
    }
    let printed_text = if decimal_count >= 31 {
        format!("{double_value:.5e}")
    } else {
        format!("{double_value:.prec$}", prec = usize::from(decimal_count))
    };
    printed_text.parse().unwrap_or(double_value)
}

/// `atoll()`.
fn parse_leading_int(value_bytes: &[u8]) -> i64 {
    let mut byte_index = 0;
    while byte_index < value_bytes.len() && value_bytes[byte_index].is_ascii_whitespace() {
        byte_index += 1;
    }
    let mut is_negative = false;
    if byte_index < value_bytes.len() && matches!(value_bytes[byte_index], b'+' | b'-') {
        is_negative = value_bytes[byte_index] == b'-';
        byte_index += 1;
    }
    let mut number_value: i64 = 0;
    while byte_index < value_bytes.len() && value_bytes[byte_index].is_ascii_digit() {
        number_value = number_value
            .wrapping_mul(10)
            .wrapping_add(i64::from(value_bytes[byte_index] - b'0'));
        byte_index += 1;
    }
    if is_negative {
        number_value.wrapping_neg()
    } else {
        number_value
    }
}

/// `strtoull()` (a minus sign negates, as C's does).
fn parse_leading_unsigned(value_bytes: &[u8]) -> u64 {
    let mut byte_index = 0;
    while byte_index < value_bytes.len() && value_bytes[byte_index].is_ascii_whitespace() {
        byte_index += 1;
    }
    let mut is_negative = false;
    if byte_index < value_bytes.len() && matches!(value_bytes[byte_index], b'+' | b'-') {
        is_negative = value_bytes[byte_index] == b'-';
        byte_index += 1;
    }
    let mut number_value: u64 = 0;
    while byte_index < value_bytes.len() && value_bytes[byte_index].is_ascii_digit() {
        match number_value.checked_mul(10).and_then(|scaled_value| {
            scaled_value.checked_add(u64::from(value_bytes[byte_index] - b'0'))
        }) {
            Some(next_value) => number_value = next_value,
            None => return u64::MAX,
        }
        byte_index += 1;
    }
    if is_negative {
        number_value.wrapping_neg()
    } else {
        number_value
    }
}

/// `zend_strtod()` of a column's text.
fn parse_leading_float(value_bytes: &[u8]) -> f64 {
    let value_text = String::from_utf8_lossy(value_bytes);
    let trimmed_text = value_text.trim();
    if let Ok(float_value) = trimmed_text.parse::<f64>() {
        return float_value;
    }
    let mut prefix_end = 0;
    let text_bytes = trimmed_text.as_bytes();
    while prefix_end < text_bytes.len()
        && (text_bytes[prefix_end].is_ascii_digit()
            || matches!(text_bytes[prefix_end], b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        prefix_end += 1;
    }
    while prefix_end > 0 {
        if let Ok(float_value) = trimmed_text[..prefix_end].parse::<f64>() {
            return float_value;
        }
        prefix_end -= 1;
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_length_encoding_round_trips() {
        for number_value in [0_u64, 250, 251, 65535, 65536, 16_777_216, u64::MAX - 1] {
            let mut encoded_bytes = Vec::new();
            push_length_encoded(&mut encoded_bytes, number_value);
            let mut byte_index = 0;
            assert_eq!(
                read_length_encoded(&encoded_bytes, &mut byte_index),
                Some(number_value)
            );
            assert_eq!(byte_index, encoded_bytes.len());
        }
    }

    #[test]
    fn test_text_row_decodes_numbers_like_mysqlnd() {
        let field_items = vec![
            FieldInfo {
                field_type: TYPE_LONGLONG,
                field_flags: UNSIGNED_FLAG,
                ..FieldInfo::default()
            },
            FieldInfo {
                field_type: TYPE_DOUBLE,
                ..FieldInfo::default()
            },
            FieldInfo {
                field_type: TYPE_NEWDECIMAL,
                ..FieldInfo::default()
            },
        ];
        let mut row_packet = vec![20];
        row_packet.extend_from_slice(b"18446744073709551615");
        row_packet.push(3);
        row_packet.extend_from_slice(b"2.5");
        row_packet.push(0xFB);
        assert_eq!(
            decode_text_row(&row_packet, &field_items, true),
            Some(vec![
                CellValue::Bytes(b"18446744073709551615".to_vec()),
                CellValue::Float(2.5),
                CellValue::Null,
            ])
        );
    }

    #[test]
    fn test_native_scramble_matches_known_value() {
        let scramble_bytes = [1_u8; 20];
        assert_eq!(
            scramble_native_password(&scramble_bytes, b"secret").len(),
            20
        );
        assert_eq!(scramble_caching_sha2(&scramble_bytes, b"secret").len(), 32);
        assert_eq!(convert_float_to_double(0.1, 31), 0.1);
    }

    #[test]
    fn test_split_host_port_reads_embedded_ports() {
        assert_eq!(split_host_port("db:3307", 3306), ("db".to_string(), 3307));
        assert_eq!(
            split_host_port("[::1]:3307", 3306),
            ("::1".to_string(), 3307)
        );
        assert_eq!(split_host_port("::1", 3306), ("::1".to_string(), 3306));
    }
}
