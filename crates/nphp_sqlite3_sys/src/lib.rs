//! SQLite 3.54.1, the amalgamation of <https://sqlite.org/> (checked
//! against its published SHA3-256, see `sqlite3/README.md`), built by
//! `build.rs` and linked statically, so nphp needs no system SQLite and
//! works the same on musl.
//!
//! Only the functions and constants nphp uses are declared, with the C
//! names and types of `sqlite3.h`.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_double, c_int, c_uchar, c_void};

/// `SQLITE_VERSION`.
pub const SQLITE_VERSION: &str = "3.54.1";

/// A database connection (`sqlite3`).
#[repr(C)]
pub struct sqlite3 {
    _private_field: [u8; 0],
}

/// A prepared statement (`sqlite3_stmt`).
#[repr(C)]
pub struct sqlite3_stmt {
    _private_field: [u8; 0],
}

/// The context of a user function call (`sqlite3_context`).
#[repr(C)]
pub struct sqlite3_context {
    _private_field: [u8; 0],
}

/// An open BLOB (`sqlite3_blob`).
#[repr(C)]
pub struct sqlite3_blob {
    _private_field: [u8; 0],
}

/// A value passed to a user function (`sqlite3_value`).
#[repr(C)]
pub struct sqlite3_value {
    _private_field: [u8; 0],
}

/// A destructor for a bound or returned value; `SQLITE_TRANSIENT` (-1)
/// makes SQLite copy it.
pub type sqlite3_destructor_type = isize;

/// `SQLITE_STATIC`: the value outlives its use.
pub const SQLITE_STATIC: sqlite3_destructor_type = 0;
/// `SQLITE_TRANSIENT`: SQLite copies the value at once.
pub const SQLITE_TRANSIENT: sqlite3_destructor_type = -1;

pub const SQLITE_OK: c_int = 0;
pub const SQLITE_ERROR: c_int = 1;
pub const SQLITE_INTERNAL: c_int = 2;
pub const SQLITE_PERM: c_int = 3;
pub const SQLITE_ABORT: c_int = 4;
pub const SQLITE_BUSY: c_int = 5;
pub const SQLITE_LOCKED: c_int = 6;
pub const SQLITE_NOMEM: c_int = 7;
pub const SQLITE_READONLY: c_int = 8;
pub const SQLITE_INTERRUPT: c_int = 9;
pub const SQLITE_IOERR: c_int = 10;
pub const SQLITE_CORRUPT: c_int = 11;
pub const SQLITE_NOTFOUND: c_int = 12;
pub const SQLITE_FULL: c_int = 13;
pub const SQLITE_CANTOPEN: c_int = 14;
pub const SQLITE_PROTOCOL: c_int = 15;
pub const SQLITE_EMPTY: c_int = 16;
pub const SQLITE_SCHEMA: c_int = 17;
pub const SQLITE_TOOBIG: c_int = 18;
pub const SQLITE_CONSTRAINT: c_int = 19;
pub const SQLITE_MISMATCH: c_int = 20;
pub const SQLITE_MISUSE: c_int = 21;
pub const SQLITE_NOLFS: c_int = 22;
pub const SQLITE_AUTH: c_int = 23;
pub const SQLITE_FORMAT: c_int = 24;
pub const SQLITE_RANGE: c_int = 25;
pub const SQLITE_NOTADB: c_int = 26;
pub const SQLITE_NOTICE: c_int = 27;
pub const SQLITE_WARNING: c_int = 28;
pub const SQLITE_ROW: c_int = 100;
pub const SQLITE_DONE: c_int = 101;

pub const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
pub const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
pub const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;
pub const SQLITE_OPEN_URI: c_int = 0x0000_0040;
pub const SQLITE_OPEN_MEMORY: c_int = 0x0000_0080;
pub const SQLITE_OPEN_NOMUTEX: c_int = 0x0000_8000;
pub const SQLITE_OPEN_FULLMUTEX: c_int = 0x0001_0000;
pub const SQLITE_OPEN_SHAREDCACHE: c_int = 0x0002_0000;
pub const SQLITE_OPEN_PRIVATECACHE: c_int = 0x0004_0000;

pub const SQLITE_INTEGER: c_int = 1;
pub const SQLITE_FLOAT: c_int = 2;
pub const SQLITE_TEXT: c_int = 3;
pub const SQLITE_BLOB: c_int = 4;
pub const SQLITE_NULL: c_int = 5;

pub const SQLITE_UTF8: c_int = 1;
pub const SQLITE_DETERMINISTIC: c_int = 0x0000_0800;
pub const SQLITE_DIRECTONLY: c_int = 0x0008_0000;

/// `SQLITE_DENY` and `SQLITE_IGNORE`, for an authorizer.
pub const SQLITE_DENY: c_int = 1;
pub const SQLITE_IGNORE: c_int = 2;
/// The authorizer's action code for `ATTACH`.
pub const SQLITE_ATTACH: c_int = 24;

/// `sqlite3_limit()`'s categories.
pub const SQLITE_LIMIT_LENGTH: c_int = 0;
pub const SQLITE_LIMIT_SQL_LENGTH: c_int = 1;
pub const SQLITE_LIMIT_COLUMN: c_int = 2;
pub const SQLITE_LIMIT_EXPR_DEPTH: c_int = 3;
pub const SQLITE_LIMIT_COMPOUND_SELECT: c_int = 4;
pub const SQLITE_LIMIT_VDBE_OP: c_int = 5;
pub const SQLITE_LIMIT_FUNCTION_ARG: c_int = 6;
pub const SQLITE_LIMIT_ATTACHED: c_int = 7;
pub const SQLITE_LIMIT_LIKE_PATTERN_LENGTH: c_int = 8;
pub const SQLITE_LIMIT_VARIABLE_NUMBER: c_int = 9;
pub const SQLITE_LIMIT_TRIGGER_DEPTH: c_int = 10;
pub const SQLITE_LIMIT_WORKER_THREADS: c_int = 11;

/// `sqlite3_db_config()`'s options.
pub const SQLITE_DBCONFIG_DEFENSIVE: c_int = 1010;
pub const SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION: c_int = 1005;

/// `sqlite3_prepare_v3()`'s flags.
pub const SQLITE_PREPARE_PERSISTENT: u32 = 0x01;

/// A user function's body (`xFunc`, `xStep`).
pub type sqlite3_function_callback =
    Option<unsafe extern "C" fn(*mut sqlite3_context, c_int, *mut *mut sqlite3_value)>;
/// An aggregate's `xFinal`.
pub type sqlite3_final_callback = Option<unsafe extern "C" fn(*mut sqlite3_context)>;
/// A destructor of user data.
pub type sqlite3_data_destructor = Option<unsafe extern "C" fn(*mut c_void)>;
/// A collation's comparison.
pub type sqlite3_collation_callback =
    Option<unsafe extern "C" fn(*mut c_void, c_int, *const c_void, c_int, *const c_void) -> c_int>;
/// An authorizer.
pub type sqlite3_authorizer_callback = Option<
    unsafe extern "C" fn(
        *mut c_void,
        c_int,
        *const c_char,
        *const c_char,
        *const c_char,
        *const c_char,
    ) -> c_int,
>;
/// A busy handler or progress handler.
pub type sqlite3_progress_callback = Option<unsafe extern "C" fn(*mut c_void) -> c_int>;

unsafe extern "C" {
    pub fn sqlite3_libversion() -> *const c_char;
    pub fn sqlite3_libversion_number() -> c_int;
    pub fn sqlite3_open_v2(
        file_name: *const c_char,
        database_pointer: *mut *mut sqlite3,
        open_flags: c_int,
        vfs_name: *const c_char,
    ) -> c_int;
    pub fn sqlite3_close_v2(database_pointer: *mut sqlite3) -> c_int;
    pub fn sqlite3_errmsg(database_pointer: *mut sqlite3) -> *const c_char;
    pub fn sqlite3_errcode(database_pointer: *mut sqlite3) -> c_int;
    pub fn sqlite3_extended_errcode(database_pointer: *mut sqlite3) -> c_int;
    pub fn sqlite3_errstr(error_code: c_int) -> *const c_char;
    pub fn sqlite3_extended_result_codes(database_pointer: *mut sqlite3, is_on: c_int) -> c_int;
    pub fn sqlite3_busy_timeout(database_pointer: *mut sqlite3, timeout_ms: c_int) -> c_int;
    pub fn sqlite3_exec(
        database_pointer: *mut sqlite3,
        sql_text: *const c_char,
        row_callback: Option<
            unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int,
        >,
        callback_argument: *mut c_void,
        error_message: *mut *mut c_char,
    ) -> c_int;
    pub fn sqlite3_free(memory_pointer: *mut c_void);
    pub fn sqlite3_changes64(database_pointer: *mut sqlite3) -> i64;
    pub fn sqlite3_total_changes64(database_pointer: *mut sqlite3) -> i64;
    pub fn sqlite3_last_insert_rowid(database_pointer: *mut sqlite3) -> i64;
    pub fn sqlite3_get_autocommit(database_pointer: *mut sqlite3) -> c_int;
    pub fn sqlite3_interrupt(database_pointer: *mut sqlite3);
    pub fn sqlite3_limit(
        database_pointer: *mut sqlite3,
        limit_id: c_int,
        new_value: c_int,
    ) -> c_int;
    pub fn sqlite3_db_filename(
        database_pointer: *mut sqlite3,
        database_name: *const c_char,
    ) -> *const c_char;
    pub fn sqlite3_db_config(database_pointer: *mut sqlite3, config_option: c_int, ...) -> c_int;
    pub fn sqlite3_set_authorizer(
        database_pointer: *mut sqlite3,
        authorizer_callback: sqlite3_authorizer_callback,
        user_data: *mut c_void,
    ) -> c_int;
    pub fn sqlite3_busy_handler(
        database_pointer: *mut sqlite3,
        busy_callback: Option<unsafe extern "C" fn(*mut c_void, c_int) -> c_int>,
        user_data: *mut c_void,
    ) -> c_int;

    pub fn sqlite3_prepare_v2(
        database_pointer: *mut sqlite3,
        sql_text: *const c_char,
        sql_length: c_int,
        statement_pointer: *mut *mut sqlite3_stmt,
        tail_pointer: *mut *const c_char,
    ) -> c_int;
    pub fn sqlite3_prepare_v3(
        database_pointer: *mut sqlite3,
        sql_text: *const c_char,
        sql_length: c_int,
        prepare_flags: u32,
        statement_pointer: *mut *mut sqlite3_stmt,
        tail_pointer: *mut *const c_char,
    ) -> c_int;
    pub fn sqlite3_finalize(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_reset(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_step(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_clear_bindings(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_stmt_readonly(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_stmt_busy(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_sql(statement_pointer: *mut sqlite3_stmt) -> *const c_char;
    pub fn sqlite3_expanded_sql(statement_pointer: *mut sqlite3_stmt) -> *mut c_char;
    pub fn sqlite3_db_handle(statement_pointer: *mut sqlite3_stmt) -> *mut sqlite3;

    pub fn sqlite3_bind_parameter_count(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_bind_parameter_index(
        statement_pointer: *mut sqlite3_stmt,
        parameter_name: *const c_char,
    ) -> c_int;
    pub fn sqlite3_bind_parameter_name(
        statement_pointer: *mut sqlite3_stmt,
        parameter_index: c_int,
    ) -> *const c_char;
    pub fn sqlite3_bind_null(statement_pointer: *mut sqlite3_stmt, parameter_index: c_int)
    -> c_int;
    pub fn sqlite3_bind_int64(
        statement_pointer: *mut sqlite3_stmt,
        parameter_index: c_int,
        bound_value: i64,
    ) -> c_int;
    pub fn sqlite3_bind_double(
        statement_pointer: *mut sqlite3_stmt,
        parameter_index: c_int,
        bound_value: c_double,
    ) -> c_int;
    pub fn sqlite3_bind_text64(
        statement_pointer: *mut sqlite3_stmt,
        parameter_index: c_int,
        text_pointer: *const c_char,
        text_length: u64,
        value_destructor: sqlite3_destructor_type,
        text_encoding: c_uchar,
    ) -> c_int;
    pub fn sqlite3_bind_blob64(
        statement_pointer: *mut sqlite3_stmt,
        parameter_index: c_int,
        blob_pointer: *const c_void,
        blob_length: u64,
        value_destructor: sqlite3_destructor_type,
    ) -> c_int;

    pub fn sqlite3_column_count(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_data_count(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_column_name(
        statement_pointer: *mut sqlite3_stmt,
        column_index: c_int,
    ) -> *const c_char;
    pub fn sqlite3_column_decltype(
        statement_pointer: *mut sqlite3_stmt,
        column_index: c_int,
    ) -> *const c_char;
    pub fn sqlite3_column_table_name(
        statement_pointer: *mut sqlite3_stmt,
        column_index: c_int,
    ) -> *const c_char;
    pub fn sqlite3_column_type(statement_pointer: *mut sqlite3_stmt, column_index: c_int) -> c_int;
    pub fn sqlite3_column_int64(statement_pointer: *mut sqlite3_stmt, column_index: c_int) -> i64;
    pub fn sqlite3_column_double(
        statement_pointer: *mut sqlite3_stmt,
        column_index: c_int,
    ) -> c_double;
    pub fn sqlite3_column_text(
        statement_pointer: *mut sqlite3_stmt,
        column_index: c_int,
    ) -> *const c_uchar;
    pub fn sqlite3_column_blob(
        statement_pointer: *mut sqlite3_stmt,
        column_index: c_int,
    ) -> *const c_void;
    pub fn sqlite3_column_bytes(statement_pointer: *mut sqlite3_stmt, column_index: c_int)
    -> c_int;

    pub fn sqlite3_create_function_v2(
        database_pointer: *mut sqlite3,
        function_name: *const c_char,
        argument_count: c_int,
        text_encoding: c_int,
        user_data: *mut c_void,
        function_callback: sqlite3_function_callback,
        step_callback: sqlite3_function_callback,
        final_callback: sqlite3_final_callback,
        data_destructor: sqlite3_data_destructor,
    ) -> c_int;
    pub fn sqlite3_create_collation_v2(
        database_pointer: *mut sqlite3,
        collation_name: *const c_char,
        text_encoding: c_int,
        user_data: *mut c_void,
        compare_callback: sqlite3_collation_callback,
        data_destructor: sqlite3_data_destructor,
    ) -> c_int;
    pub fn sqlite3_user_data(function_context: *mut sqlite3_context) -> *mut c_void;
    pub fn sqlite3_aggregate_context(
        function_context: *mut sqlite3_context,
        byte_count: c_int,
    ) -> *mut c_void;
    pub fn sqlite3_value_type(function_value: *mut sqlite3_value) -> c_int;
    pub fn sqlite3_value_int64(function_value: *mut sqlite3_value) -> i64;
    pub fn sqlite3_value_double(function_value: *mut sqlite3_value) -> c_double;
    pub fn sqlite3_value_text(function_value: *mut sqlite3_value) -> *const c_uchar;
    pub fn sqlite3_value_blob(function_value: *mut sqlite3_value) -> *const c_void;
    pub fn sqlite3_value_bytes(function_value: *mut sqlite3_value) -> c_int;
    pub fn sqlite3_result_null(function_context: *mut sqlite3_context);
    pub fn sqlite3_result_int64(function_context: *mut sqlite3_context, result_value: i64);
    pub fn sqlite3_result_double(function_context: *mut sqlite3_context, result_value: c_double);
    pub fn sqlite3_result_text64(
        function_context: *mut sqlite3_context,
        text_pointer: *const c_char,
        text_length: u64,
        value_destructor: sqlite3_destructor_type,
        text_encoding: c_uchar,
    );
    pub fn sqlite3_result_blob64(
        function_context: *mut sqlite3_context,
        blob_pointer: *const c_void,
        blob_length: u64,
        value_destructor: sqlite3_destructor_type,
    );
    pub fn sqlite3_result_error(
        function_context: *mut sqlite3_context,
        error_text: *const c_char,
        error_length: c_int,
    );
    pub fn sqlite3_stmt_isexplain(statement_pointer: *mut sqlite3_stmt) -> c_int;
    pub fn sqlite3_stmt_explain(statement_pointer: *mut sqlite3_stmt, explain_mode: c_int)
    -> c_int;
    pub fn sqlite3_snprintf(
        buffer_length: c_int,
        output_buffer: *mut c_char,
        format_text: *const c_char,
        ...
    ) -> *mut c_char;
    pub fn sqlite3_mprintf(format_text: *const c_char, ...) -> *mut c_char;

    pub fn sqlite3_blob_open(
        database_pointer: *mut sqlite3,
        database_name: *const c_char,
        table_name: *const c_char,
        column_name: *const c_char,
        row_id: i64,
        is_writable: c_int,
        blob_pointer: *mut *mut sqlite3_blob,
    ) -> c_int;
    pub fn sqlite3_blob_bytes(blob_pointer: *mut sqlite3_blob) -> c_int;
    pub fn sqlite3_blob_read(
        blob_pointer: *mut sqlite3_blob,
        output_buffer: *mut c_void,
        byte_count: c_int,
        blob_offset: c_int,
    ) -> c_int;
    pub fn sqlite3_blob_write(
        blob_pointer: *mut sqlite3_blob,
        input_buffer: *const c_void,
        byte_count: c_int,
        blob_offset: c_int,
    ) -> c_int;
    pub fn sqlite3_blob_close(blob_pointer: *mut sqlite3_blob) -> c_int;

    pub fn sqlite3_progress_handler(
        database_pointer: *mut sqlite3,
        instruction_count: c_int,
        progress_callback: sqlite3_progress_callback,
        user_data: *mut c_void,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn test_library_version_matches() {
        let version_text = unsafe { CStr::from_ptr(sqlite3_libversion()) };
        assert_eq!(version_text.to_str().ok(), Some(SQLITE_VERSION));
    }

    #[test]
    fn test_memory_database_runs_query() {
        let mut database_pointer = std::ptr::null_mut();
        let open_code = unsafe {
            sqlite3_open_v2(
                c":memory:".as_ptr(),
                &mut database_pointer,
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE,
                std::ptr::null(),
            )
        };
        assert_eq!(open_code, SQLITE_OK);
        let mut statement_pointer = std::ptr::null_mut();
        let prepare_code = unsafe {
            sqlite3_prepare_v2(
                database_pointer,
                c"select 40 + 2".as_ptr(),
                -1,
                &mut statement_pointer,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(prepare_code, SQLITE_OK);
        assert_eq!(unsafe { sqlite3_step(statement_pointer) }, SQLITE_ROW);
        assert_eq!(unsafe { sqlite3_column_int64(statement_pointer, 0) }, 42);
        unsafe {
            sqlite3_finalize(statement_pointer);
            sqlite3_close_v2(database_pointer);
        }
    }
}
