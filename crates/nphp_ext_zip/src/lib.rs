//! PHP's `zip` extension, ported from php-src's `ext/zip` (PHP 8.5.13,
//! `php_zip.c` and `zip_stream.c`) on the bundled libzip
//! (`nphp_libzip_sys`):
//!
//! - `ZipArchive` (`zip_archive`): opening, reading, changing and writing
//!   archives, with php-src's property handlers (`numFiles`, `status`,
//!   ...), progress and cancel callbacks, and `getStream()`;
//! - the `zip://archive.zip#entry` wrapper (`zip_stream`), read only, as
//!   in php-src;
//! - the deprecated `zip_open()`, `zip_read()` and `zip_entry_*()`
//!   functions (`zip_entry_function`).
//!
//! As in php-src, libzip opens and writes the archive itself, by path
//! (made absolute against the current directory as `expand_filepath()`
//! does, `virtual_path`); the files `extractTo()` writes and `addGlob()`
//! and `addPattern()` look for go through nphp's file access and streams.
//! Without a crypto library, only the traditional PKWARE encryption is
//! available, not WinZip AES (`isEncryptionMethodSupported()` says so).

mod zip_archive;
mod zip_entry_function;
mod zip_stream;

use std::ffi::{CStr, CString, c_char};

use nphp_ext_api::{
    ExtensionModule, NativeClass, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    PhpString,
};

/// The `zip` extension.
pub static ZIP_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "zip",
    extension_version: PHP_ZIP_VERSION,
    stub_source: include_str!("zip.stub.php"),
    function_items: ZIP_FUNCTION_ITEMS,
    method_items: zip_archive::ZIP_METHOD_ITEMS,
    class_items: ZIP_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: zip_stream::ZIP_WRAPPER_ITEMS,
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// `PHP_ZIP_VERSION`: what `phpversion('zip')` reports.
const PHP_ZIP_VERSION: &str = "1.22.8";

const ZIP_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("zip_open", zip_entry_function::run_zip_open),
    ("zip_close", zip_entry_function::run_zip_close),
    ("zip_read", zip_entry_function::run_zip_read),
    ("zip_entry_open", zip_entry_function::run_zip_entry_open),
    ("zip_entry_close", zip_entry_function::run_zip_entry_close),
    ("zip_entry_read", zip_entry_function::run_zip_entry_read),
    ("zip_entry_name", zip_entry_function::run_zip_entry_name),
    (
        "zip_entry_compressedsize",
        zip_entry_function::run_zip_entry_compressedsize,
    ),
    (
        "zip_entry_filesize",
        zip_entry_function::run_zip_entry_filesize,
    ),
    (
        "zip_entry_compressionmethod",
        zip_entry_function::run_zip_entry_compressionmethod,
    ),
];

const ZIP_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "ZipArchive",
    create_payload: Some(zip_archive::create_zip_payload),
}];

/// A C string of the bytes up to the first NUL, as C code sees a PHP
/// string that has one.
pub(crate) fn make_c_text(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

/// The bytes of a C string libzip returned; empty for null.
pub(crate) fn read_c_text(text_pointer: *const c_char) -> Vec<u8> {
    if text_pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: libzip returns NUL-terminated strings that stay valid until
    // the next call on the archive; they are copied at once.
    unsafe { CStr::from_ptr(text_pointer) }.to_bytes().to_vec()
}

/// php-src's `Z_PARAM_PATH` check: a `ValueError` for a path argument with
/// a NUL byte.
pub(crate) fn check_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<PhpString, NativeError> {
    let path_text = native_context.read_string_argument(parameter_index);
    if path_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(path_text)
}

/// php-src's `zend_argument_must_not_be_empty_error()`.
pub(crate) fn create_empty_argument_error(
    native_context: &mut dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
) -> NativeError {
    native_context.create_argument_error(
        "ValueError",
        argument_number,
        parameter_name,
        "must not be empty",
    )
}
