//! libmagic 5.46 as PHP 8.5.13 bundles it (php-src's
//! `ext/fileinfo/libmagic`, with the magic database compiled into
//! `data_file.c`), built by `build.rs` and linked statically.
//!
//! php-src's copy of libmagic calls PHP's API (memory, PCRE, streams);
//! `shim/` gives it that API. Files are read through the
//! [`MagicHostCallbacks`] the extension sets, so they go through nphp's
//! streams and file access. Only what the fileinfo extension uses is
//! declared. The `nphp_magic_*` entry points run libmagic's calls with
//! its fatal errors (php-src's `abort()` macro) ending the call, not the
//! process.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

// The shim's PCRE calls are the bundled PCRE2's.
use nphp_pcre2_sys as _;

/// A libmagic handle (`struct magic_set`).
#[repr(C)]
pub struct magic_set {
    _private_field: [u8; 0],
}

/// A stream of the shim (`php_stream`).
#[repr(C)]
pub struct php_stream {
    _private_field: [u8; 0],
}

/// `MAGIC_VERSION`.
pub const MAGIC_VERSION: c_int = 546;

/// What nphp gives the shim (`struct nphp_magic_host_callbacks` of
/// `shim/php_shim.c`). `stat` structures are libc's.
#[repr(C)]
pub struct MagicHostCallbacks {
    /// `php_stream_open_wrapper()`: a host stream, null when it can't be
    /// opened.
    pub open_stream: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    /// Reads up to the count: bytes read, 0 at the end, -1 on error.
    pub read_stream: unsafe extern "C" fn(*mut c_void, *mut c_char, usize) -> isize,
    /// `php_stream_stat()`: 0 or -1.
    pub stat_stream: unsafe extern "C" fn(*mut c_void, *mut libc::stat) -> c_int,
    /// `lseek()`: the new position or -1.
    pub seek_stream: unsafe extern "C" fn(*mut c_void, i64, c_int) -> i64,
    /// Whether the stream has a file descriptor (a plain file), so
    /// libmagic may read its end.
    pub has_descriptor: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub close_stream: unsafe extern "C" fn(*mut c_void),
    /// `stat()` of a path: 0 or -1.
    pub stat_path: unsafe extern "C" fn(*const c_char, *mut libc::stat) -> c_int,
    /// `opendir()`: a host directory, null when it can't be opened.
    pub open_directory: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    /// The next name into the buffer (NUL-terminated): 1, or 0 at the end.
    pub read_directory: unsafe extern "C" fn(*mut c_void, *mut c_char, usize) -> c_int,
    pub close_directory: unsafe extern "C" fn(*mut c_void),
    /// A warning libmagic reports (`php_error_docref()`).
    pub report_warning: unsafe extern "C" fn(*const c_char, usize),
}

unsafe extern "C" {
    pub fn nphp_magic_set_host_callbacks(host_callbacks: *const MagicHostCallbacks);
    pub fn nphp_magic_open(flag_bits: c_int) -> *mut magic_set;
    pub fn nphp_magic_load(magic: *mut magic_set, file_name: *const c_char) -> c_int;
    pub fn nphp_magic_buffer(
        magic: *mut magic_set,
        buffer: *const c_void,
        byte_count: usize,
    ) -> *const c_char;
    pub fn nphp_magic_stream(magic: *mut magic_set, stream: *mut php_stream) -> *const c_char;
    /// A shim stream over a host stream nphp opened (not closed with it).
    pub fn nphp_magic_wrap_stream(host_stream: *mut c_void) -> *mut php_stream;
    pub fn nphp_magic_release_stream(stream: *mut php_stream);
    pub fn magic_close(magic: *mut magic_set);
    pub fn magic_error(magic: *mut magic_set) -> *const c_char;
    pub fn magic_errno(magic: *mut magic_set) -> c_int;
    pub fn magic_getflags(magic: *mut magic_set) -> c_int;
    pub fn magic_setflags(magic: *mut magic_set, flag_bits: c_int) -> c_int;
    pub fn magic_version() -> c_int;
}
