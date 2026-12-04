//! libpq, PostgreSQL's client library, from the PostgreSQL 18.6 release
//! (checked against its published SHA-256, see `postgresql/README.md`),
//! built by `build.rs` with TLS on the bundled OpenSSL (`nphp_openssl_sys`)
//! and linked statically, so nphp needs no system libpq: the library PHP's
//! `pdo_pgsql` uses.
//!
//! Only the functions and constants nphp uses are declared, with the C
//! names and types of `libpq-fe.h` (the library's own symbols carry an
//! `nphp_` prefix, see `include/nphp_libpq_rename.h`).

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_uchar, c_uint, c_void};

// libpq's TLS calls libssl and libcrypto: linking this crate links them.
use nphp_openssl_sys as _;

/// `PG_VERSION`, the release the library comes from.
pub const PG_VERSION: &str = "18.6";

/// A connection (`PGconn`).
#[repr(C)]
pub struct PGconn {
    _private_field: [u8; 0],
}

/// A query's result (`PGresult`).
#[repr(C)]
pub struct PGresult {
    _private_field: [u8; 0],
}

/// What `PQgetCancel()` gives (`PGcancel`).
#[repr(C)]
pub struct PGcancel {
    _private_field: [u8; 0],
}

/// An asynchronous notification (`PGnotify`).
#[repr(C)]
pub struct PGnotify {
    pub relname: *mut c_char,
    pub be_pid: c_int,
    pub extra: *mut c_char,
    next_notify: *mut PGnotify,
}

/// An object identifier (`Oid`).
pub type Oid = c_uint;
pub const INVALID_OID: Oid = 0;

/// `ConnStatusType`.
pub type ConnStatusType = c_int;
pub const CONNECTION_OK: ConnStatusType = 0;
pub const CONNECTION_BAD: ConnStatusType = 1;
pub const CONNECTION_STARTED: ConnStatusType = 2;
pub const CONNECTION_MADE: ConnStatusType = 3;
pub const CONNECTION_AWAITING_RESPONSE: ConnStatusType = 4;
pub const CONNECTION_AUTH_OK: ConnStatusType = 5;
pub const CONNECTION_SETENV: ConnStatusType = 6;
pub const CONNECTION_SSL_STARTUP: ConnStatusType = 7;
pub const CONNECTION_NEEDED: ConnStatusType = 8;
pub const CONNECTION_CHECK_WRITABLE: ConnStatusType = 9;
pub const CONNECTION_CONSUME: ConnStatusType = 10;
pub const CONNECTION_GSS_STARTUP: ConnStatusType = 11;
pub const CONNECTION_CHECK_TARGET: ConnStatusType = 12;
pub const CONNECTION_CHECK_STANDBY: ConnStatusType = 13;

/// `ExecStatusType`.
pub type ExecStatusType = c_int;
pub const PGRES_EMPTY_QUERY: ExecStatusType = 0;
pub const PGRES_COMMAND_OK: ExecStatusType = 1;
pub const PGRES_TUPLES_OK: ExecStatusType = 2;
pub const PGRES_COPY_OUT: ExecStatusType = 3;
pub const PGRES_COPY_IN: ExecStatusType = 4;
pub const PGRES_BAD_RESPONSE: ExecStatusType = 5;
pub const PGRES_NONFATAL_ERROR: ExecStatusType = 6;
pub const PGRES_FATAL_ERROR: ExecStatusType = 7;
pub const PGRES_COPY_BOTH: ExecStatusType = 8;
pub const PGRES_SINGLE_TUPLE: ExecStatusType = 9;

/// `PGTransactionStatusType`.
pub type PGTransactionStatusType = c_int;
pub const PQTRANS_IDLE: PGTransactionStatusType = 0;
pub const PQTRANS_ACTIVE: PGTransactionStatusType = 1;
pub const PQTRANS_INTRANS: PGTransactionStatusType = 2;
pub const PQTRANS_INERROR: PGTransactionStatusType = 3;
pub const PQTRANS_UNKNOWN: PGTransactionStatusType = 4;

/// `PG_DIAG_SQLSTATE`, the field of `PQresultErrorField()`.
pub const PG_DIAG_SQLSTATE: c_int = b'C' as c_int;

/// `INV_WRITE` and `INV_READ`, the modes of `lo_creat()` and `lo_open()`.
pub const INV_WRITE: c_int = 0x0002_0000;
pub const INV_READ: c_int = 0x0004_0000;

/// A notice processor (`PQnoticeProcessor`).
pub type PQnoticeProcessor = Option<unsafe extern "C" fn(*mut c_void, *const c_char)>;

unsafe extern "C" {
    #[link_name = "nphp_PQlibVersion"]
    pub fn PQlibVersion() -> c_int;
    #[link_name = "nphp_PQconnectdb"]
    pub fn PQconnectdb(conninfo: *const c_char) -> *mut PGconn;
    #[link_name = "nphp_PQfinish"]
    pub fn PQfinish(conn: *mut PGconn);
    #[link_name = "nphp_PQreset"]
    pub fn PQreset(conn: *mut PGconn);
    #[link_name = "nphp_PQstatus"]
    pub fn PQstatus(conn: *const PGconn) -> ConnStatusType;
    #[link_name = "nphp_PQerrorMessage"]
    pub fn PQerrorMessage(conn: *const PGconn) -> *mut c_char;
    #[link_name = "nphp_PQparameterStatus"]
    pub fn PQparameterStatus(conn: *const PGconn, param_name: *const c_char) -> *const c_char;
    #[link_name = "nphp_PQserverVersion"]
    pub fn PQserverVersion(conn: *const PGconn) -> c_int;
    #[link_name = "nphp_PQbackendPID"]
    pub fn PQbackendPID(conn: *const PGconn) -> c_int;
    #[link_name = "nphp_PQtransactionStatus"]
    pub fn PQtransactionStatus(conn: *const PGconn) -> PGTransactionStatusType;
    #[link_name = "nphp_PQsetNoticeProcessor"]
    pub fn PQsetNoticeProcessor(
        conn: *mut PGconn,
        proc_callback: PQnoticeProcessor,
        callback_arg: *mut c_void,
    ) -> PQnoticeProcessor;
    #[link_name = "nphp_PQsocket"]
    pub fn PQsocket(conn: *const PGconn) -> c_int;
    #[link_name = "nphp_PQconsumeInput"]
    pub fn PQconsumeInput(conn: *mut PGconn) -> c_int;
    #[link_name = "nphp_PQnotifies"]
    pub fn PQnotifies(conn: *mut PGconn) -> *mut PGnotify;
    #[link_name = "nphp_PQfreemem"]
    pub fn PQfreemem(ptr: *mut c_void);

    #[link_name = "nphp_PQexec"]
    pub fn PQexec(conn: *mut PGconn, query: *const c_char) -> *mut PGresult;
    #[link_name = "nphp_PQexecParams"]
    pub fn PQexecParams(
        conn: *mut PGconn,
        command: *const c_char,
        n_params: c_int,
        param_types: *const Oid,
        param_values: *const *const c_char,
        param_lengths: *const c_int,
        param_formats: *const c_int,
        result_format: c_int,
    ) -> *mut PGresult;
    #[link_name = "nphp_PQprepare"]
    pub fn PQprepare(
        conn: *mut PGconn,
        stmt_name: *const c_char,
        query: *const c_char,
        n_params: c_int,
        param_types: *const Oid,
    ) -> *mut PGresult;
    #[link_name = "nphp_PQexecPrepared"]
    pub fn PQexecPrepared(
        conn: *mut PGconn,
        stmt_name: *const c_char,
        n_params: c_int,
        param_values: *const *const c_char,
        param_lengths: *const c_int,
        param_formats: *const c_int,
        result_format: c_int,
    ) -> *mut PGresult;
    #[link_name = "nphp_PQsendQuery"]
    pub fn PQsendQuery(conn: *mut PGconn, query: *const c_char) -> c_int;
    #[link_name = "nphp_PQsendQueryParams"]
    pub fn PQsendQueryParams(
        conn: *mut PGconn,
        command: *const c_char,
        n_params: c_int,
        param_types: *const Oid,
        param_values: *const *const c_char,
        param_lengths: *const c_int,
        param_formats: *const c_int,
        result_format: c_int,
    ) -> c_int;
    #[link_name = "nphp_PQsendQueryPrepared"]
    pub fn PQsendQueryPrepared(
        conn: *mut PGconn,
        stmt_name: *const c_char,
        n_params: c_int,
        param_values: *const *const c_char,
        param_lengths: *const c_int,
        param_formats: *const c_int,
        result_format: c_int,
    ) -> c_int;
    #[link_name = "nphp_PQsetSingleRowMode"]
    pub fn PQsetSingleRowMode(conn: *mut PGconn) -> c_int;
    #[link_name = "nphp_PQgetResult"]
    pub fn PQgetResult(conn: *mut PGconn) -> *mut PGresult;
    #[link_name = "nphp_PQclosePrepared"]
    pub fn PQclosePrepared(conn: *mut PGconn, stmt_name: *const c_char) -> *mut PGresult;
    #[link_name = "nphp_PQclosePortal"]
    pub fn PQclosePortal(conn: *mut PGconn, portal_name: *const c_char) -> *mut PGresult;

    #[link_name = "nphp_PQresultStatus"]
    pub fn PQresultStatus(res: *const PGresult) -> ExecStatusType;
    #[link_name = "nphp_PQresultErrorField"]
    pub fn PQresultErrorField(res: *const PGresult, field_code: c_int) -> *mut c_char;
    #[link_name = "nphp_PQclear"]
    pub fn PQclear(res: *mut PGresult);
    #[link_name = "nphp_PQntuples"]
    pub fn PQntuples(res: *const PGresult) -> c_int;
    #[link_name = "nphp_PQnfields"]
    pub fn PQnfields(res: *const PGresult) -> c_int;
    #[link_name = "nphp_PQfname"]
    pub fn PQfname(res: *const PGresult, field_num: c_int) -> *mut c_char;
    #[link_name = "nphp_PQftable"]
    pub fn PQftable(res: *const PGresult, field_num: c_int) -> Oid;
    #[link_name = "nphp_PQftype"]
    pub fn PQftype(res: *const PGresult, field_num: c_int) -> Oid;
    #[link_name = "nphp_PQfmod"]
    pub fn PQfmod(res: *const PGresult, field_num: c_int) -> c_int;
    #[link_name = "nphp_PQfsize"]
    pub fn PQfsize(res: *const PGresult, field_num: c_int) -> c_int;
    #[link_name = "nphp_PQgetvalue"]
    pub fn PQgetvalue(res: *const PGresult, tup_num: c_int, field_num: c_int) -> *mut c_char;
    #[link_name = "nphp_PQgetlength"]
    pub fn PQgetlength(res: *const PGresult, tup_num: c_int, field_num: c_int) -> c_int;
    #[link_name = "nphp_PQgetisnull"]
    pub fn PQgetisnull(res: *const PGresult, tup_num: c_int, field_num: c_int) -> c_int;
    #[link_name = "nphp_PQcmdTuples"]
    pub fn PQcmdTuples(res: *mut PGresult) -> *mut c_char;
    #[link_name = "nphp_PQoidValue"]
    pub fn PQoidValue(res: *const PGresult) -> Oid;
    #[link_name = "nphp_PQresultMemorySize"]
    pub fn PQresultMemorySize(res: *const PGresult) -> usize;

    #[link_name = "nphp_PQescapeStringConn"]
    pub fn PQescapeStringConn(
        conn: *mut PGconn,
        to_buffer: *mut c_char,
        from_text: *const c_char,
        from_length: usize,
        error_flag: *mut c_int,
    ) -> usize;
    #[link_name = "nphp_PQescapeByteaConn"]
    pub fn PQescapeByteaConn(
        conn: *mut PGconn,
        from_bytes: *const c_uchar,
        from_length: usize,
        to_length: *mut usize,
    ) -> *mut c_uchar;
    #[link_name = "nphp_PQunescapeBytea"]
    pub fn PQunescapeBytea(escaped_text: *const c_uchar, result_length: *mut usize)
    -> *mut c_uchar;
    #[link_name = "nphp_PQescapeIdentifier"]
    pub fn PQescapeIdentifier(
        conn: *mut PGconn,
        from_text: *const c_char,
        length: usize,
    ) -> *mut c_char;

    #[link_name = "nphp_PQputCopyData"]
    pub fn PQputCopyData(conn: *mut PGconn, buffer: *const c_char, byte_count: c_int) -> c_int;
    #[link_name = "nphp_PQputCopyEnd"]
    pub fn PQputCopyEnd(conn: *mut PGconn, error_message: *const c_char) -> c_int;
    #[link_name = "nphp_PQgetCopyData"]
    pub fn PQgetCopyData(conn: *mut PGconn, buffer: *mut *mut c_char, is_async: c_int) -> c_int;

    #[link_name = "nphp_PQgetCancel"]
    pub fn PQgetCancel(conn: *mut PGconn) -> *mut PGcancel;
    #[link_name = "nphp_PQcancel"]
    pub fn PQcancel(cancel: *mut PGcancel, error_buffer: *mut c_char, buffer_size: c_int) -> c_int;
    #[link_name = "nphp_PQfreeCancel"]
    pub fn PQfreeCancel(cancel: *mut PGcancel);

    #[link_name = "nphp_lo_creat"]
    pub fn lo_creat(conn: *mut PGconn, open_mode: c_int) -> Oid;
    #[link_name = "nphp_lo_open"]
    pub fn lo_open(conn: *mut PGconn, object_id: Oid, open_mode: c_int) -> c_int;
    #[link_name = "nphp_lo_close"]
    pub fn lo_close(conn: *mut PGconn, object_fd: c_int) -> c_int;
    #[link_name = "nphp_lo_read"]
    pub fn lo_read(
        conn: *mut PGconn,
        object_fd: c_int,
        buffer: *mut c_char,
        length: usize,
    ) -> c_int;
    #[link_name = "nphp_lo_write"]
    pub fn lo_write(
        conn: *mut PGconn,
        object_fd: c_int,
        buffer: *const c_char,
        length: usize,
    ) -> c_int;
    #[link_name = "nphp_lo_lseek64"]
    pub fn lo_lseek64(conn: *mut PGconn, object_fd: c_int, offset: i64, whence: c_int) -> i64;
    #[link_name = "nphp_lo_unlink"]
    pub fn lo_unlink(conn: *mut PGconn, object_id: Oid) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_library_version_is_vendored_release() {
        // SAFETY: PQlibVersion() only returns a constant.
        assert_eq!(unsafe { PQlibVersion() }, 180006);
    }

    #[test]
    fn test_unescape_bytea_reads_hex_form() {
        let mut result_length = 0usize;
        // SAFETY: the input is NUL-terminated and the result is freed
        // with PQfreemem().
        unsafe {
            let unescaped_bytes = PQunescapeBytea(c"\\x6869".as_ptr().cast(), &mut result_length);
            assert!(!unescaped_bytes.is_null());
            assert_eq!(
                std::slice::from_raw_parts(unescaped_bytes, result_length),
                b"hi"
            );
            PQfreemem(unescaped_bytes.cast());
        }
    }
}
