//! lexbor as PHP 8.5 bundles it: the sources of php-src's `ext/lexbor`
//! (lexbor 2.7.0 with php-src's patches applied, from the `php-8.5.13`
//! tag), built by `build.rs` and linked statically. Using PHP's own copy
//! means URLs parse, serialize and fail exactly as in the reference PHP.
//!
//! Only the URL parser is built for now (with the core, encoding,
//! punycode and unicode parts it uses). nphp reaches it through a small C
//! API, `shim/nphp_url_shim.c`, which follows php-src's
//! `ext/uri/uri_parser_whatwg.c`, so Rust never depends on lexbor's struct
//! layouts. Its parser state is per thread, and a URL belongs to the
//! thread that made it.
//!
//! To update lexbor, replace `lexbor/` with the copy of the PHP version the
//! test environment image runs (`docker/Dockerfile`).

use std::ffi::{c_int, c_uint, c_void};

/// A parsed URL (`lxb_url_t`).
#[repr(C)]
pub struct lxb_url_t {
    _opaque_data: [u8; 0],
}

/// Receives output bytes: the context pointer, the bytes and their length.
pub type AppendByteFn =
    unsafe extern "C" fn(append_context: *mut c_void, byte_data: *const u8, byte_length: usize);

unsafe extern "C" {
    /// Parses a URL against an optional base; null when it is invalid.
    /// `input_data` must have a NUL byte after `input_length`.
    pub fn nphp_parse_whatwg_url(
        input_data: *const u8,
        input_length: usize,
        base_url: *const lxb_url_t,
    ) -> *mut lxb_url_t;

    /// Takes the last validation error of the last parse or change;
    /// returns 0 when none is left.
    pub fn nphp_pop_url_error(
        error_type: *mut c_uint,
        context_data: *mut *const u8,
        context_length: *mut usize,
    ) -> c_int;

    pub fn nphp_clone_whatwg_url(source_url: *const lxb_url_t) -> *mut lxb_url_t;

    pub fn nphp_destroy_whatwg_url(target_url: *mut lxb_url_t);

    /// Reads a component (see [`UrlPartKind`]): 1 and the text appended,
    /// or 0 for null.
    pub fn nphp_read_url_part(
        source_url: *const lxb_url_t,
        part_kind: c_int,
        is_unicode: c_int,
        append_byte: AppendByteFn,
        append_context: *mut c_void,
    ) -> c_int;

    /// The port: 1 and the number, or 0 when there is none.
    pub fn nphp_read_url_port(source_url: *const lxb_url_t, port_number: *mut i64) -> c_int;

    /// Changes a component; 1 on success. `input_data` must have a NUL
    /// byte after `input_length`.
    pub fn nphp_write_url_part(
        target_url: *mut lxb_url_t,
        part_kind: c_int,
        input_data: *const u8,
        input_length: usize,
    ) -> c_int;

    pub fn nphp_serialize_whatwg_url(
        source_url: *const lxb_url_t,
        is_unicode: c_int,
        exclude_fragment: c_int,
        append_byte: AppendByteFn,
        append_context: *mut c_void,
    );
}

/// The components, as the shim numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum UrlPartKind {
    Scheme = 0,
    Username = 1,
    Password = 2,
    Host = 3,
    Port = 4,
    Path = 5,
    Query = 6,
    Fragment = 7,
}
