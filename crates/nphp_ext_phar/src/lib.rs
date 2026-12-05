//! PHP's `phar` extension, ported from php-src's `ext/phar` (PHP 8.5.13):
//!
//! - the `phar://` wrapper (`phar_wrapper`): reading entries (and
//!   `include`, so a `.phar` application runs from its archive), writing
//!   them, `stat()`, `opendir()`, `unlink()`, `rename()`, `mkdir()` and
//!   `rmdir()`;
//! - archives in the `.phar` format (`phar_archive`), with their stub,
//!   `__HALT_COMPILER();`, manifest, metadata, per-file gzip compression
//!   and MD5/SHA-1/SHA-256/SHA-512 signatures, read and written again
//!   (`phar_write`);
//! - `Phar`, `PharData`, `PharFileInfo` and `PharException`
//!   (`phar_object`), with `Phar::mapPhar()`, `Phar::running()`,
//!   `Phar::interceptFileFuncs()` and the rest;
//! - the `phar.readonly` and `phar.require_hash` settings.
//!
//! Not yet: tar- and zip-based archives (`tar_format`, `zip_format`),
//! bzip2 compression (nphp has no bz2 extension, as a PHP built without
//! it), OpenSSL signatures (they don't go through the openssl extension
//! yet, so they fail with "openssl not loaded"), `Phar::webPhar()`,
//! `Phar::mount()` and the file function interception of
//! `interceptFileFuncs()` (relative paths inside an archive).

mod default_stub;
mod phar_archive;
mod phar_compress;
mod phar_object;
mod phar_path;
mod phar_wrapper;
mod phar_write;
mod tar_format;
mod zip_format;

use nphp_ext_api::{ExtensionModule, IniEntry, PhpString};

/// The `Phar` extension.
pub static PHAR_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "Phar",
    extension_version: "8.5.13",
    stub_source: include_str!("phar.stub.php"),
    function_items: &[],
    method_items: phar_object::PHAR_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: PHAR_INI_ITEMS,
    stream_wrapper_items: phar_wrapper::PHAR_WRAPPER_ITEMS,
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const PHAR_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "phar.readonly",
        default_value: "1",
        check_value: Some(check_readonly_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "phar.require_hash",
        default_value: "1",
        check_value: Some(check_require_hash_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "phar.cache_list",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
];

thread_local! {
    /// Whether `phar.readonly` and `phar.require_hash` were on at startup
    /// (php-src's `readonly_orig` and `require_hash_orig`).
    static STARTUP_READONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static STARTUP_REQUIRE_HASH: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// php-src's `phar_ini_modify_handler()` for `phar.readonly`.
fn check_readonly_setting(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    check_protected_setting(&STARTUP_READONLY, new_value)
}

/// php-src's `phar_ini_modify_handler()` for `phar.require_hash`.
fn check_require_hash_setting(
    new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    check_protected_setting(&STARTUP_REQUIRE_HASH, new_value)
}

/// The setting is remembered at startup; at run time it can be turned
/// off only when it was off at startup.
fn check_protected_setting(
    startup_flag: &'static std::thread::LocalKey<std::cell::Cell<bool>>,
    new_value: &PhpString,
) -> Result<(), String> {
    let new_flag = phar_archive::parse_ini_bool(new_value.get_byte_slice());
    if nphp_ext_api::is_ini_startup_stage() {
        startup_flag.with(|flag_cell| flag_cell.set(new_flag));
        return Ok(());
    }
    if startup_flag.with(std::cell::Cell::get) && !new_flag {
        return Err(String::new());
    }
    Ok(())
}
