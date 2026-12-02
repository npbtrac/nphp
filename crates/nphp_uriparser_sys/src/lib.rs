//! uriparser as PHP 8.5 bundles it: the 1.0.3 sources of php-src's
//! `ext/uri/uriparser` (from the `php-8.5.13` tag), built by `build.rs`
//! with PHP's settings and linked statically. Using PHP's own copy means
//! RFC 3986 URIs parse, normalize and recompose exactly as in the
//! reference PHP.
//!
//! nphp reaches it through a small C API, `shim/nphp_uri_shim.c`, which
//! follows php-src's `ext/uri/uri_parser_rfc3986.c`, so Rust never depends
//! on uriparser's struct layouts. To update uriparser, replace
//! `uriparser/` with the copy of the PHP version the test environment
//! image runs (`docker/Dockerfile`).

use std::ffi::{c_char, c_int, c_void};

/// A parsed URI with its normalized form (the shim's `nphp_rfc3986_uri`).
#[repr(C)]
pub struct nphp_rfc3986_uri {
    _opaque_data: [u8; 0],
}

/// Receives output bytes: the context pointer, the bytes and their length.
pub type AppendByteFn =
    unsafe extern "C" fn(append_context: *mut c_void, byte_data: *const u8, byte_length: usize);

/// uriparser's result codes (`UriBase.h`).
pub const URI_SUCCESS: c_int = 0;
pub const URI_ERROR_SYNTAX: c_int = 1;
pub const URI_ERROR_MALLOC: c_int = 3;
pub const URI_ERROR_ADDBASE_REL_BASE: c_int = 5;
pub const URI_ERROR_SETUSERINFO_HOST_NOT_SET: c_int = 12;
pub const URI_ERROR_SETPORT_HOST_NOT_SET: c_int = 13;
pub const URI_ERROR_SETHOST_USERINFO_SET: c_int = 14;
pub const URI_ERROR_SETHOST_PORT_SET: c_int = 15;

unsafe extern "C" {
    /// Parses a URI, resolved against `base_uri` when it isn't null; null
    /// with uriparser's code in `error_code` when it fails.
    pub fn nphp_parse_rfc3986_uri(
        input_data: *const c_char,
        input_length: usize,
        base_uri: *const nphp_rfc3986_uri,
        error_code: *mut c_int,
    ) -> *mut nphp_rfc3986_uri;

    pub fn nphp_clone_rfc3986_uri(source_uri: *const nphp_rfc3986_uri) -> *mut nphp_rfc3986_uri;

    pub fn nphp_destroy_rfc3986_uri(target_uri: *mut nphp_rfc3986_uri);

    /// Reads a component (see [`UriPartKind`]) of the parsed or normalized
    /// form: 1 and the text appended, 0 for null, -1 on failure.
    pub fn nphp_read_uri_part(
        source_uri: *mut nphp_rfc3986_uri,
        part_kind: c_int,
        is_normalized: c_int,
        append_byte: AppendByteFn,
        append_context: *mut c_void,
    ) -> c_int;

    /// Changes a component (null removes it); uriparser's result code.
    pub fn nphp_write_uri_part(
        target_uri: *mut nphp_rfc3986_uri,
        part_kind: c_int,
        input_data: *const c_char,
        input_length: usize,
    ) -> c_int;

    /// Recomposes the URI: 1, or 0 when it can't be.
    pub fn nphp_recompose_rfc3986_uri(
        source_uri: *mut nphp_rfc3986_uri,
        is_normalized: c_int,
        append_byte: AppendByteFn,
        append_context: *mut c_void,
    ) -> c_int;
}

/// The components, as the shim numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum UriPartKind {
    Scheme = 0,
    Username = 1,
    Password = 2,
    Host = 3,
    Port = 4,
    Path = 5,
    Query = 6,
    Fragment = 7,
    UserInfo = 8,
}
