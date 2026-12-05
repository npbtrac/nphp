//! php-src's `ext/mysqlnd`, the MySQL client library that `pdo_mysql` and
//! `mysqli` both run on: the client/server protocol
//! ([`mysql_protocol`]), TLS ([`mysql_tls`]), the character sets and their
//! escaping ([`mysql_charset`]), and the `mysqlnd` extension module itself,
//! which has no functions of its own.

use nphp_ext_api::{ExtensionModule, IniEntry};

pub mod mysql_charset;
pub mod mysql_protocol;
pub mod mysql_tls;

/// What `mysqli_get_client_info()` and `PDO::ATTR_CLIENT_VERSION` report.
pub const CLIENT_VERSION: &str = "mysqlnd 8.5.13";

/// `mysql_get_client_version()`: mysqlnd's `MYSQLND_VERSION_ID`.
pub const CLIENT_VERSION_ID: i64 = 80513;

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
    socket_transport_items: &[],
};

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
