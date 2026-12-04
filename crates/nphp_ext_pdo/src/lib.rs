//! PHP's `PDO` extension, ported from php-src's `ext/pdo`: `PDO`,
//! `PDOStatement`, `PDORow`, `PDOException` and `pdo_drivers()`, with
//! emulated prepares, every fetch mode and the error modes.
//!
//! The drivers are cargo features of this crate, each its own extension
//! module as in php-src: `sqlite` gives `pdo_sqlite` (on the bundled
//! SQLite, `nphp_sqlite3_sys`), `mysql` gives `pdo_mysql` (and `mysqlnd`,
//! its client, in Rust), `pgsql` gives `pdo_pgsql` (on the bundled libpq,
//! `nphp_libpq_sys`).

use nphp_ext_api::{
    ExtensionModule, MemberAccess, NativeClass, NativeContext, NativeHandler, PhpValue,
};

#[cfg(feature = "mysql")]
mod mysql_charset;
#[cfg(feature = "mysql")]
mod mysql_driver;
#[cfg(feature = "mysql")]
mod mysql_protocol;
#[cfg(feature = "mysql")]
mod mysql_tls;
mod pdo_driver;
mod pdo_handle;
mod pdo_statement;
#[cfg(feature = "pgsql")]
mod pgsql_driver;
mod sql_parser;
#[cfg(feature = "sqlite")]
mod sqlite_driver;
mod sqlstate_text;

use pdo_driver::PdoDriverEntry;

/// The `PDO` extension.
pub static PDO_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "PDO",
    extension_version: "8.5.13",
    stub_source: include_str!("pdo.stub.php"),
    function_items: PDO_FUNCTION_ITEMS,
    method_items: PDO_METHOD_ITEMS,
    class_items: PDO_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
};

#[cfg(feature = "mysql")]
pub use mysql_driver::{MYSQLND_EXTENSION, PDO_MYSQL_EXTENSION};
#[cfg(feature = "pgsql")]
pub use pgsql_driver::PDO_PGSQL_EXTENSION;
#[cfg(feature = "sqlite")]
pub use sqlite_driver::PDO_SQLITE_EXTENSION;

const PDO_FUNCTION_ITEMS: &[(&str, NativeHandler)] =
    &[("pdo_drivers", pdo_handle::run_available_drivers)];

const PDO_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("PDO", "__construct", pdo_handle::run_construct),
    ("PDO", "connect", pdo_handle::run_connect),
    ("PDO", "beginTransaction", pdo_handle::run_begin_transaction),
    ("PDO", "commit", pdo_handle::run_commit),
    ("PDO", "errorCode", pdo_handle::run_error_code),
    ("PDO", "errorInfo", pdo_handle::run_error_info),
    ("PDO", "exec", pdo_handle::run_exec),
    ("PDO", "getAttribute", pdo_handle::run_get_attribute),
    (
        "PDO",
        "getAvailableDrivers",
        pdo_handle::run_available_drivers,
    ),
    ("PDO", "inTransaction", pdo_handle::run_in_transaction),
    ("PDO", "lastInsertId", pdo_handle::run_last_insert_id),
    ("PDO", "prepare", pdo_handle::run_prepare),
    ("PDO", "query", pdo_handle::run_query),
    ("PDO", "quote", pdo_handle::run_quote),
    ("PDO", "rollBack", pdo_handle::run_roll_back),
    ("PDO", "setAttribute", pdo_handle::run_set_attribute),
    ("PDOStatement", "bindColumn", pdo_statement::run_bind_column),
    ("PDOStatement", "bindParam", pdo_statement::run_bind_param),
    ("PDOStatement", "bindValue", pdo_statement::run_bind_value),
    (
        "PDOStatement",
        "closeCursor",
        pdo_statement::run_close_cursor,
    ),
    (
        "PDOStatement",
        "columnCount",
        pdo_statement::run_column_count,
    ),
    (
        "PDOStatement",
        "debugDumpParams",
        pdo_statement::run_debug_dump_params,
    ),
    ("PDOStatement", "errorCode", pdo_statement::run_error_code),
    ("PDOStatement", "errorInfo", pdo_statement::run_error_info),
    ("PDOStatement", "execute", pdo_statement::run_execute),
    ("PDOStatement", "fetch", pdo_statement::run_fetch),
    ("PDOStatement", "fetchAll", pdo_statement::run_fetch_all),
    (
        "PDOStatement",
        "fetchColumn",
        pdo_statement::run_fetch_column,
    ),
    (
        "PDOStatement",
        "fetchObject",
        pdo_statement::run_fetch_object,
    ),
    (
        "PDOStatement",
        "getAttribute",
        pdo_statement::run_get_attribute,
    ),
    (
        "PDOStatement",
        "getColumnMeta",
        pdo_statement::run_get_column_meta,
    ),
    ("PDOStatement", "nextRowset", pdo_statement::run_next_rowset),
    ("PDOStatement", "rowCount", pdo_statement::run_row_count),
    (
        "PDOStatement",
        "setAttribute",
        pdo_statement::run_set_attribute,
    ),
    (
        "PDOStatement",
        "setFetchMode",
        pdo_statement::run_set_fetch_mode,
    ),
    (
        "PDOStatement",
        "getIterator",
        pdo_statement::run_get_iterator,
    ),
];

const PDO_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "PDO",
        create_payload: Some(pdo_handle::create_handle_payload),
    },
    NativeClass {
        class_name: "PDOStatement",
        create_payload: Some(pdo_statement::create_statement_payload),
    },
    NativeClass {
        class_name: "PDORow",
        create_payload: Some(pdo_statement::create_row_payload),
    },
];

/// The drivers built in, in php-src's registration order.
const DRIVER_ENTRY_ITEMS: &[&PdoDriverEntry] = &[
    #[cfg(feature = "mysql")]
    &mysql_driver::MYSQL_DRIVER_ENTRY,
    #[cfg(feature = "pgsql")]
    &pgsql_driver::PGSQL_DRIVER_ENTRY,
    #[cfg(feature = "sqlite")]
    &sqlite_driver::SQLITE_DRIVER_ENTRY,
];

/// The drivers built in (`pdo_drivers()`).
fn collect_driver_items() -> &'static [&'static PdoDriverEntry] {
    DRIVER_ENTRY_ITEMS
}

/// The driver of a data source's prefix (`sqlite` of `sqlite::memory:`).
fn find_driver_entry(driver_name: &[u8]) -> Option<&'static PdoDriverEntry> {
    DRIVER_ENTRY_ITEMS
        .iter()
        .copied()
        .find(|driver_entry| driver_entry.driver_name.as_bytes() == driver_name)
}

/// The driver-specific class (`Pdo\Sqlite`) that `class_name` is or
/// extends, if any.
fn find_specific_base_class(
    native_context: &mut dyn NativeContext,
    class_name: &str,
) -> Option<String> {
    DRIVER_ENTRY_ITEMS.iter().find_map(|driver_entry| {
        is_class_derived(native_context, class_name, driver_entry.specific_class_name)
            .then(|| driver_entry.specific_class_name.to_string())
    })
}

/// Whether `class_name` is `base_name` or extends or implements it.
fn is_class_derived(
    native_context: &mut dyn NativeContext,
    class_name: &str,
    base_name: &str,
) -> bool {
    if class_name.eq_ignore_ascii_case(base_name) {
        return true;
    }
    let Some(class_relation) = native_context
        .get_engine_inspector()
        .find_class_relation(class_name)
    else {
        return false;
    };
    class_relation
        .parent_name_items
        .iter()
        .chain(class_relation.interface_name_items.iter())
        .any(|related_name| {
            related_name
                .get_byte_slice()
                .eq_ignore_ascii_case(base_name.as_bytes())
        })
}

/// The access of a class's constructor; `None` when it has none.
fn find_constructor_access(
    native_context: &mut dyn NativeContext,
    class_name: &str,
) -> Option<MemberAccess> {
    let class_description = native_context
        .get_engine_inspector()
        .describe_class(class_name.as_bytes(), false)
        .ok()
        .flatten()?;
    let constructor_name = class_description.constructor_name?;
    let function_description = native_context.get_engine_inspector().describe_function(
        &nphp_ext_api::FunctionTarget::ClassMethod {
            class_name: nphp_ext_api::PhpString::from(class_name),
            method_name: constructor_name,
        },
    )?;
    Some(function_description.method_access)
}

/// The values of a variadic parameter (`mixed ...$args`), which handlers
/// get as one array.
fn read_variadic_items(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Vec<PhpValue> {
    match native_context.read_argument(parameter_index) {
        PhpValue::Array(argument_array) => argument_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.clone())
            .collect(),
        _ => Vec::new(),
    }
}
