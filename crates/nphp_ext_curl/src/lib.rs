//! PHP's `curl` extension, ported from php-src's `ext/curl` (PHP 8.5.13:
//! `interface.c`, `multi.c`, `share.c` and `curl_file.c`) on the bundled
//! libcurl (`nphp_curl_sys`: HTTP and HTTPS, TLS through rustls):
//!
//! - the easy interface (`curl_init()`, `curl_setopt()`, `curl_exec()`,
//!   `curl_getinfo()`, ...) on `CurlHandle` objects (`easy_handle`), with
//!   every option php-src handles, PHP callables as callbacks and PHP
//!   streams as `CURLOPT_FILE`, `CURLOPT_WRITEHEADER`, `CURLOPT_INFILE` and
//!   `CURLOPT_STDERR`;
//! - `CURLOPT_POSTFIELDS` with an array, `CURLFile` and `CURLStringFile`
//!   as multipart/form-data (`post_field`, `curl_file`);
//! - the multi interface on `CurlMultiHandle` (`multi_handle`) and share
//!   handles, persistent ones included (`share_handle`).
//!
//! The protocols other than HTTP and HTTPS, HTTP/2 (no nghttp2), IDN and
//! the other optional libraries of a system libcurl aren't built in, so
//! `curl_version()` lists what this libcurl has and options that need
//! them fail as with a libcurl built without them.

mod callback_context;
mod curl_constant;
mod curl_file;
mod easy_handle;
mod multi_handle;
mod post_field;
mod share_handle;
mod stdio_cookie;

use std::ffi::{CStr, c_char};

use nphp_curl_sys as curl_sys;
use nphp_ext_api::{
    ExtensionModule, IniEntry, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, PhpArray, PhpValue, make_string_value,
};

/// The `curl` extension.
pub static CURL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "curl",
    extension_version: "8.5.13",
    stub_source: include_str!("curl.stub.php"),
    function_items: CURL_FUNCTION_ITEMS,
    method_items: CURL_METHOD_ITEMS,
    class_items: CURL_CLASS_ITEMS,
    constant_items: None,
    ini_items: CURL_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const CURL_INI_ITEMS: &[IniEntry] = &[IniEntry {
    setting_name: "curl.cainfo",
    default_value: "",
    check_value: None,
    setting_deprecation: None,
}];

const CURL_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("curl_close", easy_handle::run_curl_close),
    ("curl_copy_handle", easy_handle::run_curl_copy_handle),
    ("curl_errno", easy_handle::run_curl_errno),
    ("curl_error", easy_handle::run_curl_error),
    ("curl_escape", easy_handle::run_curl_escape),
    ("curl_unescape", easy_handle::run_curl_unescape),
    ("curl_multi_setopt", multi_handle::run_curl_multi_setopt),
    ("curl_exec", easy_handle::run_curl_exec),
    ("curl_file_create", curl_file::run_curl_file_create),
    ("curl_getinfo", easy_handle::run_curl_getinfo),
    ("curl_init", easy_handle::run_curl_init),
    ("curl_upkeep", easy_handle::run_curl_upkeep),
    (
        "curl_multi_add_handle",
        multi_handle::run_curl_multi_add_handle,
    ),
    (
        "curl_multi_get_handles",
        multi_handle::run_curl_multi_get_handles,
    ),
    ("curl_multi_close", multi_handle::run_curl_multi_close),
    ("curl_multi_errno", multi_handle::run_curl_multi_errno),
    ("curl_multi_exec", multi_handle::run_curl_multi_exec),
    (
        "curl_multi_getcontent",
        multi_handle::run_curl_multi_getcontent,
    ),
    (
        "curl_multi_info_read",
        multi_handle::run_curl_multi_info_read,
    ),
    ("curl_multi_init", multi_handle::run_curl_multi_init),
    (
        "curl_multi_remove_handle",
        multi_handle::run_curl_multi_remove_handle,
    ),
    ("curl_multi_select", multi_handle::run_curl_multi_select),
    ("curl_multi_strerror", multi_handle::run_curl_multi_strerror),
    ("curl_pause", easy_handle::run_curl_pause),
    ("curl_reset", easy_handle::run_curl_reset),
    ("curl_setopt_array", easy_handle::run_curl_setopt_array),
    ("curl_setopt", easy_handle::run_curl_setopt),
    ("curl_share_close", share_handle::run_curl_share_close),
    ("curl_share_errno", share_handle::run_curl_share_errno),
    ("curl_share_init", share_handle::run_curl_share_init),
    ("curl_share_setopt", share_handle::run_curl_share_setopt),
    ("curl_share_strerror", share_handle::run_curl_share_strerror),
    (
        "curl_share_init_persistent",
        share_handle::run_curl_share_init_persistent,
    ),
    ("curl_strerror", easy_handle::run_curl_strerror),
    ("curl_version", run_curl_version),
];

const CURL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "CURLFile",
        "__construct",
        curl_file::run_curl_file_construct,
    ),
    ("CURLFile", "getFilename", curl_file::run_get_filename),
    ("CURLFile", "getMimeType", curl_file::run_get_mime_type),
    (
        "CURLFile",
        "getPostFilename",
        curl_file::run_get_post_filename,
    ),
    ("CURLFile", "setMimeType", curl_file::run_set_mime_type),
    (
        "CURLFile",
        "setPostFilename",
        curl_file::run_set_post_filename,
    ),
    (
        "CURLStringFile",
        "__construct",
        curl_file::run_curl_string_file_construct,
    ),
];

const CURL_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "CurlHandle",
        create_payload: Some(easy_handle::create_unset_payload),
    },
    NativeClass {
        class_name: "CurlMultiHandle",
        create_payload: Some(multi_handle::create_unset_payload),
    },
    NativeClass {
        class_name: "CurlShareHandle",
        create_payload: Some(share_handle::create_unset_payload),
    },
    NativeClass {
        class_name: "CurlSharePersistentHandle",
        create_payload: Some(share_handle::create_unset_persistent_payload),
    },
];

/// php-src's feature table of `curl_version()`, in its order.
const FEATURE_NAME_ITEMS: &[(&str, i64)] = &[
    ("AsynchDNS", 1 << 7),
    ("CharConv", 1 << 12),
    ("Debug", 1 << 6),
    ("GSS-Negotiate", 1 << 5),
    ("IDN", 1 << 10),
    ("IPv6", 1),
    ("krb4", 1 << 1),
    ("Largefile", 1 << 9),
    ("libz", 1 << 3),
    ("NTLM", 1 << 4),
    ("NTLMWB", 1 << 15),
    ("SPNEGO", 1 << 8),
    ("SSL", 1 << 2),
    ("SSPI", 1 << 11),
    ("TLS-SRP", 1 << 14),
    ("HTTP2", 1 << 16),
    ("GSSAPI", 1 << 17),
    ("KERBEROS5", 1 << 18),
    ("UNIX_SOCKETS", 1 << 19),
    ("PSL", 1 << 20),
    ("HTTPS_PROXY", 1 << 21),
    ("MULTI_SSL", 1 << 22),
    ("BROTLI", 1 << 23),
    ("ALTSVC", 1 << 24),
    ("HTTP3", 1 << 25),
    ("UNICODE", 1 << 27),
    ("ZSTD", 1 << 26),
    ("HSTS", 1 << 28),
    ("GSASL", 1 << 29),
];

/// A C string libcurl returned, as bytes (empty for a null pointer).
pub(crate) fn read_c_bytes(text_pointer: *const c_char) -> Vec<u8> {
    if text_pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: libcurl returns NUL-terminated strings.
    unsafe { CStr::from_ptr(text_pointer) }.to_bytes().to_vec()
}

/// The `Error` php-src's `zend_throw_error()` throws.
pub(crate) fn create_error(error_message: String) -> NativeError {
    NativeError::create_throw("Error", error_message)
}

/// `curl_version()`.
fn run_curl_version(_native_context: &mut dyn NativeContext) -> NativeResult {
    if !curl_sys::ensure_global_init() {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: curl_version_info() returns static data.
    let version_info = unsafe { curl_sys::curl_version_info(curl_sys::CURLVERSION_NOW) };
    if version_info.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: checked for null above.
    let version_info = unsafe { &*version_info };
    let mut result_array = PhpArray::create_empty();
    let feature_bits = i64::from(version_info.features);
    result_array.set_value(
        "version_number".into(),
        PhpValue::Int(i64::from(version_info.version_num)),
    );
    result_array.set_value("age".into(), PhpValue::Int(i64::from(version_info.age)));
    result_array.set_value("features".into(), PhpValue::Int(feature_bits));
    let mut feature_array = PhpArray::create_empty();
    for (feature_name, feature_bit) in FEATURE_NAME_ITEMS {
        feature_array.set_value(
            (*feature_name).into(),
            PhpValue::Bool(feature_bits & feature_bit != 0),
        );
    }
    result_array.set_value("feature_list".into(), PhpValue::Array(feature_array));
    result_array.set_value(
        "ssl_version_number".into(),
        PhpValue::Int(version_info.ssl_version_num as i64),
    );
    let text_field_items = [
        ("version", version_info.version),
        ("host", version_info.host),
        ("ssl_version", version_info.ssl_version),
        ("libz_version", version_info.libz_version),
    ];
    for (field_name, text_pointer) in text_field_items {
        result_array.set_value(
            field_name.into(),
            make_string_value(&read_c_bytes(text_pointer)),
        );
    }
    let mut protocol_array = PhpArray::create_empty();
    let mut protocol_pointer = version_info.protocols;
    // SAFETY: the list ends with a null pointer.
    unsafe {
        while !protocol_pointer.is_null() && !(*protocol_pointer).is_null() {
            let _ = protocol_array.push_value(make_string_value(&read_c_bytes(*protocol_pointer)));
            protocol_pointer = protocol_pointer.add(1);
        }
    }
    result_array.set_value("protocols".into(), PhpValue::Array(protocol_array));
    if version_info.age >= 1 {
        result_array.set_value(
            "ares".into(),
            make_string_value(&read_c_bytes(version_info.ares)),
        );
        result_array.set_value(
            "ares_num".into(),
            PhpValue::Int(i64::from(version_info.ares_num)),
        );
    }
    if version_info.age >= 2 {
        result_array.set_value(
            "libidn".into(),
            make_string_value(&read_c_bytes(version_info.libidn)),
        );
    }
    if version_info.age >= 3 {
        result_array.set_value(
            "iconv_ver_num".into(),
            PhpValue::Int(i64::from(version_info.iconv_ver_num)),
        );
        result_array.set_value(
            "libssh_version".into(),
            make_string_value(&read_c_bytes(version_info.libssh_version)),
        );
    }
    if version_info.age >= 4 {
        result_array.set_value(
            "brotli_ver_num".into(),
            PhpValue::Int(i64::from(version_info.brotli_ver_num)),
        );
        result_array.set_value(
            "brotli_version".into(),
            make_string_value(&read_c_bytes(version_info.brotli_version)),
        );
    }
    Ok(PhpValue::Array(result_array))
}

/// A value's name as php-src's `zend_zval_value_name()` gives it.
pub(crate) fn describe_value_name(php_value: &PhpValue) -> String {
    nphp_ext_api::php_stream::describe_value_name(php_value)
}

/// The text after "must be a valid callback, " (php-src's
/// `zend_is_callable_ex()` error) for a value that can't be called.
pub(crate) fn describe_callable_problem(
    native_context: &mut dyn NativeContext,
    callback_value: &PhpValue,
) -> String {
    match callback_value {
        PhpValue::String(function_name) => {
            let name_bytes = function_name.get_byte_slice();
            if let Some(separator_index) = name_bytes
                .windows(2)
                .position(|pair_bytes| pair_bytes == b"::")
            {
                let class_name =
                    String::from_utf8_lossy(&name_bytes[..separator_index]).into_owned();
                if native_context.find_class_name(&class_name, true).is_none() {
                    return format!("class \"{class_name}\" not found");
                }
                return format!(
                    "class {class_name} does not have a method \"{}\"",
                    String::from_utf8_lossy(&name_bytes[separator_index + 2..])
                );
            }
            format!(
                "function \"{}\" not found or invalid function name",
                function_name.convert_to_lossy_text()
            )
        }
        PhpValue::Array(callable_array) if callable_array.get_length() == 2 => {
            let class_part = callable_array
                .get_value(&0.into())
                .map(PhpValue::resolve_reference);
            let method_part = callable_array
                .get_value(&1.into())
                .map(PhpValue::resolve_reference);
            match (class_part, method_part) {
                (Some(PhpValue::Object(object_handle)), Some(PhpValue::String(method_name))) => {
                    format!(
                        "class {} does not have a method \"{}\"",
                        object_handle.get_display_class_name(),
                        method_name.convert_to_lossy_text()
                    )
                }
                (Some(PhpValue::String(class_name)), Some(PhpValue::String(method_name))) => {
                    let class_text = class_name.convert_to_lossy_text();
                    match native_context.find_class_name(&class_text, true) {
                        None => format!("class \"{class_text}\" not found"),
                        Some(declared_name) => format!(
                            "class {} does not have a method \"{}\"",
                            declared_name.convert_to_lossy_text(),
                            method_name.convert_to_lossy_text()
                        ),
                    }
                }
                (Some(PhpValue::Object(_) | PhpValue::String(_)), Some(_)) => {
                    "second array member is not a valid method".to_string()
                }
                _ => "first array member is not a valid class name or object".to_string(),
            }
        }
        PhpValue::Array(_) => "array callback must have exactly two members".to_string(),
        _ => "no array or string given".to_string(),
    }
}

/// php-src's `zend_argument_value_error()`.
pub(crate) fn create_argument_value_error(
    native_context: &dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
    error_text: &str,
) -> NativeError {
    native_context.create_argument_error("ValueError", argument_number, parameter_name, error_text)
}
