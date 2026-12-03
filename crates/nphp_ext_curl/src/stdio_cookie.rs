//! A C `FILE *` that writes to a PHP stream, for `CURLOPT_STDERR`.
//!
//! libcurl writes its verbose output with `fprintf()` to the `FILE *` it
//! is given. php-src gives it `php_stream_cast(..., PHP_STREAM_AS_STDIO)`,
//! which for a stream without a descriptor of its own is an
//! `fopencookie()` stream writing through the PHP stream; this is the same,
//! unbuffered, writing through the context the running curl function lent
//! (`callback_context`). What libcurl writes while no curl function runs
//! is dropped.

use std::ffi::{c_char, c_int, c_void};

use nphp_ext_api::ResourceHandle;
use nphp_ext_api::php_stream::PhpStream;

use crate::callback_context::run_in_context;

/// glibc's and musl's `cookie_io_functions_t`.
#[repr(C)]
struct CookieFunctionTable {
    read_function: Option<unsafe extern "C" fn(*mut c_void, *mut c_char, usize) -> isize>,
    write_function: Option<unsafe extern "C" fn(*mut c_void, *const c_char, usize) -> isize>,
    seek_function: Option<unsafe extern "C" fn(*mut c_void, *mut i64, c_int) -> c_int>,
    close_function: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
}

unsafe extern "C" {
    fn fopencookie(
        cookie_pointer: *mut c_void,
        mode_text: *const c_char,
        function_table: CookieFunctionTable,
    ) -> *mut libc::FILE;
}

/// What the `FILE *` writes to.
struct StreamCookie {
    stream_resource: ResourceHandle,
}

/// A new unbuffered `FILE *` writing to the stream; null when the C
/// library can't make one. `fclose()` frees it.
pub(crate) fn open_stream_file(stream_resource: &ResourceHandle) -> *mut libc::FILE {
    let cookie_pointer = Box::into_raw(Box::new(StreamCookie {
        stream_resource: stream_resource.clone(),
    }));
    let function_table = CookieFunctionTable {
        read_function: None,
        write_function: Some(write_cookie_bytes),
        seek_function: None,
        close_function: Some(close_cookie),
    };
    // SAFETY: the cookie is a live box; `close_cookie` frees it.
    let file_pointer = unsafe { fopencookie(cookie_pointer.cast(), c"w".as_ptr(), function_table) };
    if file_pointer.is_null() {
        // SAFETY: fopencookie() failed, so the box is still ours.
        drop(unsafe { Box::from_raw(cookie_pointer) });
        return file_pointer;
    }
    // SAFETY: a new FILE; no I/O happened on it yet.
    unsafe { libc::setvbuf(file_pointer, std::ptr::null_mut(), libc::_IONBF, 0) };
    file_pointer
}

/// Closes a `FILE *` from [`open_stream_file`] (null is fine).
pub(crate) fn close_stream_file(file_pointer: *mut libc::FILE) {
    if !file_pointer.is_null() {
        // SAFETY: the FILE came from open_stream_file() and is closed once.
        unsafe { libc::fclose(file_pointer) };
    }
}

unsafe extern "C" fn write_cookie_bytes(
    cookie_pointer: *mut c_void,
    byte_pointer: *const c_char,
    byte_count: usize,
) -> isize {
    // SAFETY: the C library passes our cookie and a buffer of `byte_count`
    // bytes.
    let (stream_cookie, written_bytes) = unsafe {
        (
            &*(cookie_pointer as *const StreamCookie),
            std::slice::from_raw_parts(byte_pointer.cast::<u8>(), byte_count),
        )
    };
    let Some(php_stream) = PhpStream::find_resource_stream(&stream_cookie.stream_resource) else {
        return byte_count as isize;
    };
    run_in_context(|native_context| php_stream.write_bytes(native_context, written_bytes))
        .flatten()
        .map_or(byte_count as isize, |written_count| written_count as isize)
}

unsafe extern "C" fn close_cookie(cookie_pointer: *mut c_void) -> c_int {
    // SAFETY: the C library closes the FILE once, with our cookie.
    drop(unsafe { Box::from_raw(cookie_pointer as *mut StreamCookie) });
    0
}
