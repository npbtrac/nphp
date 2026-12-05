//! gzip files as streams, ported from php-src's
//! `ext/zlib/zlib_fopen_wrapper.c`: `gzopen()`, `gzfile()`, `readgzfile()`
//! and the `compress.zlib://` wrapper.
//!
//! As in php-src, the file is opened through the streams (any wrapper
//! whose stream has a file descriptor), and zlib's own gzip file functions
//! (`gzdopen()` on a duplicate of that descriptor) read and write it, so
//! the gzip format, the transparent reading of files that aren't
//! compressed, and `gzseek()`'s rules are zlib's.

use std::ffi::{CString, c_int, c_uint, c_void};
use std::io;

use nphp_ext_api::php_stream::{
    self, NativeStreamBackend, NativeStreamOpening, NativeWrapperEntry, PhpStream, SEEK_END,
    StreamContext, StreamOpenFlag,
};
use nphp_ext_api::{
    ArrayKey, FileLockKind, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    PhpArray, PhpValue, ResourceHandle,
};
use nphp_zlib_sys as zlib;

use crate::cut_at_nul;

/// `compress.zlib://` (php-src's `php_stream_gzip_wrapper`).
pub(crate) const GZ_WRAPPER_ITEMS: &[NativeWrapperEntry] = &[NativeWrapperEntry {
    protocol_name: "compress.zlib",
    wrapper_label: "ZLIB",
    open_stream: open_gz_stream,
    path_operations: None,
    is_url: false,
    make_stream: None,
}];

/// php-src's `php_gz_stream_data_t`: zlib's gzip file on a duplicate of
/// the inner stream's descriptor, and the inner stream, closed with it.
struct GzFileStream {
    gz_file: zlib::gzFile,
    inner_resource: Option<ResourceHandle>,
    /// Written since the last flush: a stream freed without `fclose()`
    /// flushes first, as php-src's does.
    was_written: bool,
}

impl GzFileStream {
    /// php-src's `php_gziop_report_errors()`: a notice when the C library
    /// failed (`Z_ERRNO`).
    fn report_gz_errors(
        &self,
        native_context: &mut dyn NativeContext,
        byte_count: usize,
        verb_text: &str,
    ) {
        let errno_value = io::Error::last_os_error();
        let mut error_number: c_int = 0;
        // SAFETY: the file is open; gzerror only reads its state.
        unsafe { zlib::gzerror(self.gz_file, &mut error_number) };
        if error_number == zlib::Z_ERRNO {
            native_context.report_notice(&format!(
                "{verb_text} of {byte_count} bytes failed with errno={} {}",
                errno_value.raw_os_error().unwrap_or(0),
                php_stream::describe_io_error(&errno_value)
            ));
        }
    }

    /// Closes the gzip file (finishing what was written) once.
    fn close_gz_file(&mut self) {
        if self.gz_file.is_null() {
            return;
        }
        // SAFETY: the file is open and closed only here.
        unsafe { zlib::gzclose(self.gz_file) };
        self.gz_file = std::ptr::null_mut();
    }
}

impl NativeStreamBackend for GzFileStream {
    /// php-src's `php_gziop_read()`.
    fn read_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
    ) -> (Option<usize>, bool) {
        if self.gz_file.is_null() {
            return (None, true);
        }
        let mut remaining_count = read_buffer.len();
        let mut total_read = 0;
        let mut is_eof = false;
        loop {
            let chunk_size = remaining_count.min(i32::MAX as usize);
            let buffer_slice = &mut read_buffer[total_read..total_read + chunk_size];
            // SAFETY: zlib writes at most `chunk_size` bytes into the slice.
            let read_count = unsafe {
                zlib::gzread(
                    self.gz_file,
                    buffer_slice.as_mut_ptr().cast::<c_void>(),
                    chunk_size as c_uint,
                )
            };
            remaining_count -= chunk_size;
            // SAFETY: the file is open.
            if unsafe { zlib::gzeof(self.gz_file) } != 0 {
                is_eof = true;
            }
            if read_count < 0 {
                self.report_gz_errors(native_context, chunk_size, "Read");
                return (None, is_eof);
            }
            total_read += read_count as usize;
            if remaining_count == 0 || is_eof || read_count as usize != chunk_size {
                break;
            }
        }
        (Some(total_read), is_eof)
    }

    /// php-src's `php_gziop_write()`.
    fn write_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize> {
        if self.gz_file.is_null() {
            return None;
        }
        let mut total_written = 0;
        while total_written < written_bytes.len() {
            let chunk_size = (written_bytes.len() - total_written).min(i32::MAX as usize);
            let chunk_slice = &written_bytes[total_written..total_written + chunk_size];
            // SAFETY: zlib reads at most `chunk_size` bytes from the slice.
            let written_count = unsafe {
                zlib::gzwrite(
                    self.gz_file,
                    chunk_slice.as_ptr().cast::<c_void>(),
                    chunk_size as c_uint,
                )
            };
            if written_count < 0 {
                self.report_gz_errors(native_context, chunk_size, "Write");
                return None;
            }
            self.was_written = true;
            total_written += written_count as usize;
            if written_count == 0 {
                break;
            }
        }
        Some(total_written)
    }

    /// php-src's `php_gziop_seek()`: zlib's `gzseek()`, which can't seek
    /// from the end.
    fn seek_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64> {
        if seek_whence == SEEK_END {
            native_context.report_warning("SEEK_END is not supported");
            return None;
        }
        if self.gz_file.is_null() {
            return None;
        }
        let zlib_whence = if seek_whence == php_stream::SEEK_CUR {
            libc::SEEK_CUR
        } else {
            libc::SEEK_SET
        };
        // `z_off_t` is 32 bits on some systems.
        #[allow(clippy::useless_conversion)]
        let zlib_offset = zlib::z_off_t::try_from(seek_offset).ok()?;
        // SAFETY: the file is open.
        let new_offset = unsafe { zlib::gzseek(self.gz_file, zlib_offset, zlib_whence) };
        #[allow(clippy::useless_conversion)]
        let new_position = i64::from(new_offset);
        (new_position >= 0).then_some(new_position)
    }

    /// php-src's `php_gziop_flush()`: `gzflush(Z_SYNC_FLUSH)`.
    fn flush_native(&mut self, _native_context: &mut dyn NativeContext) -> bool {
        if self.gz_file.is_null() {
            return false;
        }
        self.was_written = false;
        // SAFETY: the file is open.
        unsafe { zlib::gzflush(self.gz_file, zlib::Z_SYNC_FLUSH) == zlib::Z_OK }
    }

    /// php-src's `php_gziop_close()`.
    fn close_native(&mut self, native_context: &mut dyn NativeContext) {
        self.close_gz_file();
        if let Some(inner_resource) = self.inner_resource.take() {
            php_stream::close_stream_resource(native_context, &inner_resource);
        }
    }

    /// php-src passes `PHP_STREAM_OPTION_LOCKING` to the inner stream.
    fn lock_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        lock_request: Option<(FileLockKind, bool)>,
    ) -> Option<io::Result<()>> {
        let inner_stream = PhpStream::find_resource_stream(self.inner_resource.as_ref()?)?;
        match lock_request {
            Some((lock_kind, is_nonblocking)) => {
                inner_stream.lock_stream(native_context, lock_kind, is_nonblocking)
            }
            None => inner_stream.can_lock(native_context).then_some(Ok(())),
        }
    }
}

impl Drop for GzFileStream {
    fn drop(&mut self) {
        if self.was_written && !self.gz_file.is_null() {
            // SAFETY: the file is open.
            unsafe { zlib::gzflush(self.gz_file, zlib::Z_SYNC_FLUSH) };
        }
        self.close_gz_file();
    }
}

/// The `zlib` `level` option of a stream context, if set.
fn read_context_level(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
) -> Option<i64> {
    let context_payload = stream_context?.get_payload::<StreamContext>()?;
    let level_value = {
        let option_array = context_payload.option_array.borrow();
        let PhpValue::Array(zlib_options) = option_array
            .get_value(&ArrayKey::from("zlib"))?
            .resolve_reference()
        else {
            return None;
        };
        zlib_options
            .get_value(&ArrayKey::from("level"))?
            .resolve_reference()
    };
    Some(native_context.convert_to_int(&level_value))
}

/// php-src's `php_stream_gzopen()`: opens the inner stream (the path
/// after `compress.zlib://` or `zlib:`) and zlib's gzip file on its
/// descriptor. A zlib stream reads or writes, never both.
fn open_gz_stream(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<NativeStreamOpening>, NativeError> {
    if mode_bytes.contains(&b'+') {
        if open_flag.report_errors {
            native_context.report_warning(
                "Cannot open a zlib stream for reading and writing at the same time!",
            );
        }
        return Ok(None);
    }
    let inner_path =
        if path_bytes.len() >= 16 && path_bytes[..16].eq_ignore_ascii_case(b"compress.zlib://") {
            &path_bytes[16..]
        } else if path_bytes.len() >= 5 && path_bytes[..5].eq_ignore_ascii_case(b"zlib:") {
            &path_bytes[5..]
        } else {
            path_bytes
        };
    let Some(inner_resource) = php_stream::open_stream(
        native_context,
        inner_path,
        mode_bytes,
        open_flag,
        stream_context.clone(),
    )?
    else {
        return Ok(None);
    };
    let Some(inner_resource) =
        make_stream_seekable(native_context, inner_resource, inner_path, open_flag)?
    else {
        return Ok(None);
    };
    let Some(inner_stream) = PhpStream::find_resource_stream(&inner_resource) else {
        return Ok(None);
    };
    let Some(file_descriptor) = inner_stream.cast_to_descriptor(native_context, false, false)
    else {
        php_stream::close_stream_resource(native_context, &inner_resource);
        return Ok(None);
    };
    let mode_text = CString::new(cut_at_nul(mode_bytes)).unwrap_or_default();
    // SAFETY: dup only copies the descriptor, which zlib then owns.
    let duplicate_descriptor = unsafe { libc::dup(file_descriptor) };
    let gz_file = if duplicate_descriptor < 0 {
        std::ptr::null_mut()
    } else {
        // SAFETY: the descriptor is a fresh duplicate; the mode is a
        // NUL-terminated string that outlives the call.
        let gz_file = unsafe { zlib::gzdopen(duplicate_descriptor, mode_text.as_ptr()) };
        if gz_file.is_null() {
            // SAFETY: zlib didn't take the descriptor.
            unsafe { libc::close(duplicate_descriptor) };
        }
        gz_file
    };
    if gz_file.is_null() {
        if open_flag.report_errors {
            native_context.report_warning("gzopen failed");
        }
        php_stream::close_stream_resource(native_context, &inner_resource);
        return Ok(None);
    }
    if let Some(compression_level) = read_context_level(native_context, stream_context.as_ref()) {
        // SAFETY: the file is open.
        let set_status = unsafe {
            zlib::gzsetparams(
                gz_file,
                compression_level.clamp(i64::from(c_int::MIN), i64::from(c_int::MAX)) as c_int,
                zlib::Z_DEFAULT_STRATEGY,
            )
        };
        if set_status != zlib::Z_OK {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                "failed setting compression level".to_string(),
            );
        }
    }
    Ok(Some(NativeStreamOpening {
        stream_backend: Box::new(GzFileStream {
            gz_file,
            inner_resource: Some(inner_resource),
            was_written: false,
        }),
        stream_type: "ZLIB",
        is_unbuffered: true,
        opened_path: None,
    }))
}

/// php-src's `STREAM_MUST_SEEK` with `PHP_STREAM_PREFER_STDIO`
/// (`php_stream_make_seekable()`): a stream that can't seek is copied into
/// a temporary file, which replaces it. `None` (after "could not make
/// seekable" when `report_errors`) when the copy failed.
fn make_stream_seekable(
    native_context: &mut dyn NativeContext,
    inner_resource: ResourceHandle,
    inner_path: &[u8],
    open_flag: StreamOpenFlag,
) -> Result<Option<ResourceHandle>, NativeError> {
    let Some(inner_stream) = PhpStream::find_resource_stream(&inner_resource) else {
        return Ok(None);
    };
    if inner_stream.describe_meta_data().is_seekable {
        return Ok(Some(inner_resource));
    }
    let mut copied_bytes = Vec::new();
    let mut is_copied = true;
    loop {
        match inner_stream.read_bytes(native_context, 8192) {
            Some(chunk_bytes) if !chunk_bytes.is_empty() => {
                copied_bytes.extend_from_slice(&chunk_bytes)
            }
            Some(_) => break,
            None => {
                is_copied = false;
                break;
            }
        }
    }
    php_stream::close_stream_resource(native_context, &inner_resource);
    let temp_resource = if is_copied {
        let temp_directory = nphp_ext_standard::run_sys_get_temp_dir(native_context)?;
        let temp_directory = native_context.convert_to_string(&temp_directory)?;
        php_stream::create_temp_file_stream(
            native_context,
            &php_stream::make_os_path(temp_directory.get_byte_slice()),
        )
    } else {
        None
    };
    let Some(temp_resource) = temp_resource else {
        if open_flag.report_errors {
            php_stream::report_path_warning(
                native_context,
                inner_path,
                &format!(
                    "could not make seekable - {}",
                    String::from_utf8_lossy(inner_path)
                ),
            );
        }
        return Ok(None);
    };
    if let Some(temp_stream) = PhpStream::find_resource_stream(&temp_resource) {
        temp_stream.write_bytes(native_context, &copied_bytes);
        temp_stream.seek_position(native_context, 0, php_stream::SEEK_SET);
    }
    Ok(Some(temp_resource))
}

/// php-src's `zpp` `p`: a path must not contain NUL bytes.
fn read_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Vec<u8>, NativeError> {
    let path_text = native_context.read_string_argument(parameter_index);
    if path_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    Ok(path_text.get_byte_slice().to_vec())
}

/// Opens a gzip file for `gzopen()`, `gzfile()` and `readgzfile()`
/// (`php_stream_gzopen()` called directly, with the default context):
/// the stream has no wrapper and no `uri`.
fn open_gz_resource(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    use_include_path: bool,
) -> Result<Option<ResourceHandle>, NativeError> {
    let default_context = php_stream::ensure_default_context(native_context);
    let open_flag = StreamOpenFlag {
        use_include_path,
        report_errors: true,
        is_for_include: false,
        is_header_only: false,
    };
    Ok(open_gz_stream(
        native_context,
        path_bytes,
        mode_bytes,
        open_flag,
        Some(default_context),
    )?
    .map(|stream_opening| php_stream::register_native_stream(stream_opening, mode_bytes)))
}

/// `gzopen(string $filename, string $mode, bool $use_include_path = false)`
pub(crate) fn run_gzopen(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_bytes = read_path_argument(native_context, 0)?;
    let mode_text = native_context.read_string_argument(1);
    let use_include_path = native_context.read_bool_argument(2);
    Ok(
        match open_gz_resource(
            native_context,
            &path_bytes,
            mode_text.get_byte_slice(),
            use_include_path,
        )? {
            Some(resource_handle) => PhpValue::Resource(resource_handle),
            None => PhpValue::Bool(false),
        },
    )
}

/// `gzfile(string $filename, bool $use_include_path = false): array|false`:
/// the lines (each cut at a NUL byte, as php-src copies a C string).
pub(crate) fn run_gzfile(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_bytes = read_path_argument(native_context, 0)?;
    let use_include_path = native_context.read_bool_argument(1);
    let Some(resource_handle) =
        open_gz_resource(native_context, &path_bytes, b"rb", use_include_path)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let mut line_array = PhpArray::create_empty();
    if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) {
        while let Some(line_bytes) = php_stream.read_line(native_context, Some(8191)) {
            let _ = line_array.push_value(nphp_ext_api::make_string_value(cut_at_nul(&line_bytes)));
        }
    }
    php_stream::close_stream_resource(native_context, &resource_handle);
    Ok(PhpValue::Array(line_array))
}

/// `readgzfile(string $filename, bool $use_include_path = false): int|false`
pub(crate) fn run_readgzfile(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_bytes = read_path_argument(native_context, 0)?;
    let use_include_path = native_context.read_bool_argument(1);
    let Some(resource_handle) =
        open_gz_resource(native_context, &path_bytes, b"rb", use_include_path)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let mut passed_count = 0;
    if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) {
        let content_bytes = php_stream.read_remaining(native_context, None);
        native_context.write_output(&content_bytes);
        passed_count = content_bytes.len();
    }
    php_stream::close_stream_resource(native_context, &resource_handle);
    Ok(PhpValue::Int(passed_count as i64))
}
