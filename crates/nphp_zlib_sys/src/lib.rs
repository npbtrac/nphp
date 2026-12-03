//! zlib 1.4, the release of <https://zlib.net/> (`zlib-1.4.tar.xz`,
//! checked against its published SHA-256), built by `build.rs` and linked
//! statically, so nphp needs no system zlib and works the same on musl.
//!
//! Only the functions and constants nphp uses are declared, with the C
//! names and types of `zlib.h`. Crates that build C code against zlib get
//! its headers through `DEP_NPHP_ZLIB_INCLUDE` (this crate's `links`
//! metadata). To update zlib, replace `zlib/` with the files of a newer
//! release (the same list) and the version in `Cargo.toml`.

#![allow(non_camel_case_types, non_snake_case)]

use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};

/// `ZLIB_VERSION`, as a C string for the `*Init2_()` version check.
pub const ZLIB_VERSION: &[u8] = b"1.4\0";
/// `ZLIB_VERNUM`.
pub const ZLIB_VERNUM: i64 = 0x1400;

pub const Z_NO_FLUSH: c_int = 0;
pub const Z_PARTIAL_FLUSH: c_int = 1;
pub const Z_SYNC_FLUSH: c_int = 2;
pub const Z_FULL_FLUSH: c_int = 3;
pub const Z_FINISH: c_int = 4;
pub const Z_BLOCK: c_int = 5;
pub const Z_TREES: c_int = 6;

pub const Z_OK: c_int = 0;
pub const Z_STREAM_END: c_int = 1;
pub const Z_NEED_DICT: c_int = 2;
pub const Z_ERRNO: c_int = -1;
pub const Z_STREAM_ERROR: c_int = -2;
pub const Z_DATA_ERROR: c_int = -3;
pub const Z_MEM_ERROR: c_int = -4;
pub const Z_BUF_ERROR: c_int = -5;
pub const Z_VERSION_ERROR: c_int = -6;

pub const Z_DEFAULT_COMPRESSION: c_int = -1;

pub const Z_FILTERED: c_int = 1;
pub const Z_HUFFMAN_ONLY: c_int = 2;
pub const Z_RLE: c_int = 3;
pub const Z_FIXED: c_int = 4;
pub const Z_DEFAULT_STRATEGY: c_int = 0;

pub const Z_TEXT: c_int = 1;
pub const Z_DEFLATED: c_int = 8;
pub const MAX_WBITS: c_int = 15;
pub const MAX_MEM_LEVEL: c_int = 9;

/// zlib's allocation callbacks; nphp leaves them null (zlib's own
/// `malloc`/`free`).
pub type alloc_func = Option<unsafe extern "C" fn(*mut c_void, c_uint, c_uint) -> *mut c_void>;
pub type free_func = Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>;

/// zlib's `z_stream`: the state of one deflate or inflate.
#[repr(C)]
pub struct z_stream {
    pub next_in: *const u8,
    pub avail_in: c_uint,
    pub total_in: c_ulong,
    pub next_out: *mut u8,
    pub avail_out: c_uint,
    pub total_out: c_ulong,
    pub msg: *const c_char,
    pub state: *mut c_void,
    pub zalloc: alloc_func,
    pub zfree: free_func,
    pub opaque: *mut c_void,
    pub data_type: c_int,
    pub adler: c_ulong,
    pub reserved: c_ulong,
}

impl z_stream {
    /// A stream before `deflateInit2()` or `inflateInit2()`, as php-src's
    /// `memset(&Z, 0, sizeof(z_stream))` leaves it.
    pub fn create_zeroed() -> z_stream {
        z_stream {
            next_in: std::ptr::null(),
            avail_in: 0,
            total_in: 0,
            next_out: std::ptr::null_mut(),
            avail_out: 0,
            total_out: 0,
            msg: std::ptr::null(),
            state: std::ptr::null_mut(),
            zalloc: None,
            zfree: None,
            opaque: std::ptr::null_mut(),
            data_type: 0,
            adler: 0,
            reserved: 0,
        }
    }
}

/// An open gzip file (`gzFile`).
#[repr(C)]
pub struct gzFile_s {
    _opaque_data: [u8; 0],
}

pub type gzFile = *mut gzFile_s;

/// `z_off_t`: `off_t`, as `zconf.h` makes it with `HAVE_UNISTD_H`.
pub type z_off_t = libc::off_t;

unsafe extern "C" {
    pub fn zlibVersion() -> *const c_char;
    pub fn crc32(crc_value: c_ulong, buffer_pointer: *const u8, buffer_length: c_uint) -> c_ulong;
    pub fn zError(error_code: c_int) -> *const c_char;

    pub fn deflateInit2_(
        stream_pointer: *mut z_stream,
        compression_level: c_int,
        compression_method: c_int,
        window_bits: c_int,
        memory_level: c_int,
        compression_strategy: c_int,
        version_text: *const c_char,
        stream_size: c_int,
    ) -> c_int;
    pub fn deflate(stream_pointer: *mut z_stream, flush_mode: c_int) -> c_int;
    pub fn deflateEnd(stream_pointer: *mut z_stream) -> c_int;
    pub fn deflateReset(stream_pointer: *mut z_stream) -> c_int;
    pub fn deflateSetDictionary(
        stream_pointer: *mut z_stream,
        dictionary_pointer: *const u8,
        dictionary_length: c_uint,
    ) -> c_int;

    pub fn inflateInit2_(
        stream_pointer: *mut z_stream,
        window_bits: c_int,
        version_text: *const c_char,
        stream_size: c_int,
    ) -> c_int;
    pub fn inflate(stream_pointer: *mut z_stream, flush_mode: c_int) -> c_int;
    pub fn inflateEnd(stream_pointer: *mut z_stream) -> c_int;
    pub fn inflateReset(stream_pointer: *mut z_stream) -> c_int;
    pub fn inflateSetDictionary(
        stream_pointer: *mut z_stream,
        dictionary_pointer: *const u8,
        dictionary_length: c_uint,
    ) -> c_int;

    pub fn gzdopen(file_descriptor: c_int, mode_text: *const c_char) -> gzFile;
    pub fn gzsetparams(
        gz_file: gzFile,
        compression_level: c_int,
        compression_strategy: c_int,
    ) -> c_int;
    pub fn gzread(gz_file: gzFile, buffer_pointer: *mut c_void, buffer_length: c_uint) -> c_int;
    pub fn gzwrite(gz_file: gzFile, buffer_pointer: *const c_void, buffer_length: c_uint) -> c_int;
    pub fn gzflush(gz_file: gzFile, flush_mode: c_int) -> c_int;
    pub fn gzseek(gz_file: gzFile, seek_offset: z_off_t, seek_whence: c_int) -> z_off_t;
    pub fn gzeof(gz_file: gzFile) -> c_int;
    pub fn gzclose(gz_file: gzFile) -> c_int;
    pub fn gzerror(gz_file: gzFile, error_number: *mut c_int) -> *const c_char;
}

/// `deflateInit2()`, the macro: the version and the struct size checked.
///
/// # Safety
///
/// `stream_pointer` points at a zeroed or ended [`z_stream`].
pub unsafe fn deflateInit2(
    stream_pointer: *mut z_stream,
    compression_level: c_int,
    compression_method: c_int,
    window_bits: c_int,
    memory_level: c_int,
    compression_strategy: c_int,
) -> c_int {
    // SAFETY: the caller's stream; the version is a NUL-terminated string.
    unsafe {
        deflateInit2_(
            stream_pointer,
            compression_level,
            compression_method,
            window_bits,
            memory_level,
            compression_strategy,
            ZLIB_VERSION.as_ptr().cast(),
            std::mem::size_of::<z_stream>() as c_int,
        )
    }
}

/// `inflateInit2()`, the macro.
///
/// # Safety
///
/// `stream_pointer` points at a zeroed or ended [`z_stream`].
pub unsafe fn inflateInit2(stream_pointer: *mut z_stream, window_bits: c_int) -> c_int {
    // SAFETY: the caller's stream; the version is a NUL-terminated string.
    unsafe {
        inflateInit2_(
            stream_pointer,
            window_bits,
            ZLIB_VERSION.as_ptr().cast(),
            std::mem::size_of::<z_stream>() as c_int,
        )
    }
}

/// `zError()`'s message for a status, as text.
pub fn describe_zlib_error(error_code: c_int) -> String {
    // SAFETY: zError returns a static NUL-terminated string for any code.
    let message_pointer = unsafe { zError(error_code) };
    if message_pointer.is_null() {
        return String::new();
    }
    // SAFETY: checked non-null above; zlib's messages are static.
    unsafe { std::ffi::CStr::from_ptr(message_pointer) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_linked_version_matches_header() {
        // SAFETY: zlibVersion returns a static NUL-terminated string.
        let linked_version = unsafe { std::ffi::CStr::from_ptr(zlibVersion()) };
        assert_eq!(linked_version.to_bytes_with_nul(), ZLIB_VERSION);
    }

    #[test]
    fn test_deflate_then_inflate_round_trip() {
        let source_bytes = b"hello hello hello hello zlib".repeat(10);
        let mut deflate_stream = z_stream::create_zeroed();
        let mut packed_bytes = vec![0u8; 1024];
        // SAFETY: the stream is zeroed; the buffers outlive the calls.
        unsafe {
            assert_eq!(
                deflateInit2(&mut deflate_stream, -1, Z_DEFLATED, 31, 8, 0),
                Z_OK
            );
            deflate_stream.next_in = source_bytes.as_ptr();
            deflate_stream.avail_in = source_bytes.len() as c_uint;
            deflate_stream.next_out = packed_bytes.as_mut_ptr();
            deflate_stream.avail_out = packed_bytes.len() as c_uint;
            assert_eq!(deflate(&mut deflate_stream, Z_FINISH), Z_STREAM_END);
            packed_bytes.truncate(deflate_stream.total_out as usize);
            deflateEnd(&mut deflate_stream);
        }
        let mut inflate_stream = z_stream::create_zeroed();
        let mut unpacked_bytes = vec![0u8; source_bytes.len()];
        // SAFETY: as above.
        unsafe {
            assert_eq!(inflateInit2(&mut inflate_stream, 47), Z_OK);
            inflate_stream.next_in = packed_bytes.as_ptr();
            inflate_stream.avail_in = packed_bytes.len() as c_uint;
            inflate_stream.next_out = unpacked_bytes.as_mut_ptr();
            inflate_stream.avail_out = unpacked_bytes.len() as c_uint;
            assert_eq!(inflate(&mut inflate_stream, Z_FINISH), Z_STREAM_END);
            inflateEnd(&mut inflate_stream);
        }
        assert_eq!(unpacked_bytes, source_bytes);
    }
}
