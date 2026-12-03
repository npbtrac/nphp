//! PHP's streams (php-src's `main/streams`): what `fopen()`, `opendir()`,
//! `tmpfile()`, `STDIN` and `php://memory` give, as "stream" resources.
//!
//! A [`PhpStream`] keeps php-src's generic state (the position the script
//! sees, the end-of-file flag, the read buffer) over a [`StreamBackend`]
//! that does the actual reads and writes (php-src's `php_stream_ops`):
//!
//! - a plain file, through [`FileAccess::open_file`] (`plain_wrapper.c`);
//! - memory, for `php://memory` and `php://temp` (`memory.c`; a temp
//!   stream never spills to a file here, which no script can tell);
//! - the process's standard input, output and error (`STDIN`,
//!   `php://stdout`, ...): output goes to the engine's output past the
//!   output buffers, so it keeps its order with `echo`;
//! - the script's output (`php://output`), through the output buffers;
//! - the request body (`php://input`), empty from the command line;
//! - a directory listing (`opendir()`).
//!
//! Plain files read through an 8 KB buffer, as in php-src, which decides
//! when `feof()` turns true: only after a read found nothing more. Memory
//! streams read directly.
//!
//! A stream's warnings are collected while it is borrowed and reported
//! after: an error handler may run user code that uses the same stream.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nphp_runtime::{PhpArray, PhpString, PhpValue, ResourceHandle};

use crate::file_access::{FileAccess, FileLockKind, FileMetadata, FileOpenOption, OpenFile};
use crate::{DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError};

/// The type name of a stream resource.
pub const STREAM_RESOURCE_TYPE: &str = "stream";

/// The type name of a stream context resource.
pub const CONTEXT_RESOURCE_TYPE: &str = "stream-context";

/// php-src's default chunk size: how much a buffered read asks for.
const CHUNK_SIZE: usize = 8192;

/// `fseek()`'s `whence`.
pub const SEEK_SET: i64 = 0;
pub const SEEK_CUR: i64 = 1;
pub const SEEK_END: i64 = 2;

/// A stream: what a "stream" resource holds.
pub struct PhpStream {
    stream_state: RefCell<StreamState>,
}

/// What `stream_get_meta_data()` reports.
#[derive(Debug, Clone)]
pub struct StreamMetaData {
    pub is_timed_out: bool,
    pub is_blocked: bool,
    pub is_eof: bool,
    pub wrapper_type: Option<&'static str>,
    pub stream_type: &'static str,
    pub mode_text: Vec<u8>,
    pub unread_count: i64,
    pub is_seekable: bool,
    pub uri_text: Option<Vec<u8>>,
    /// A temp stream's own entries, which replace `timed_out`, `blocked`
    /// and `eof` (a `data:` stream's `mediatype` and `base64`).
    pub own_meta: Option<PhpArray>,
}

/// How [`open_stream`] opens.
#[derive(Debug, Clone, Copy, Default)]
pub struct StreamOpenFlag {
    /// Look for a relative path in `include_path` too.
    pub use_include_path: bool,
    /// Warn when it fails ("Failed to open stream: ...").
    pub report_errors: bool,
}

/// What a "stream-context" resource holds (`stream_context_create()`).
#[derive(Default)]
pub struct StreamContext {
    /// The options: wrapper name => option name => value.
    pub option_array: RefCell<PhpArray>,
    /// The `notification` parameter (a callable), when set.
    pub notification_value: RefCell<Option<PhpValue>>,
}

/// The streams' state in one request.
#[derive(Default)]
pub struct StreamRegistry {
    /// The default context (`FG(default_context)`), made on first use.
    pub default_context: Option<ResourceHandle>,
    /// The directory `opendir()` opened last (`DIRG(default_dir)`).
    pub default_directory: Option<ResourceHandle>,
}

impl PhpStream {
    /// The stream a resource holds, when it is an open stream.
    pub fn find_resource_stream(resource_handle: &ResourceHandle) -> Option<Rc<PhpStream>> {
        resource_handle.get_payload::<PhpStream>()
    }

    /// `fread()`: up to `max_length` bytes; `None` when the read failed
    /// (php-src's -1).
    pub fn read_bytes(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: usize,
    ) -> Option<Vec<u8>> {
        let mut notice_items = Vec::new();
        let read_result = self
            .stream_state
            .borrow_mut()
            .read_buffered(max_length, &mut notice_items);
        report_notice_items(native_context, notice_items);
        read_result
    }

    /// `fgets()`: a line with its `\n`, of at most `max_length` bytes;
    /// `None` at the end.
    pub fn read_line(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: Option<usize>,
    ) -> Option<Vec<u8>> {
        let mut notice_items = Vec::new();
        let line_result = self
            .stream_state
            .borrow_mut()
            .read_line(max_length, &mut notice_items);
        report_notice_items(native_context, notice_items);
        line_result
    }

    /// `stream_get_line()`: up to the delimiter (not included), or
    /// `max_length` bytes; `None` at the end.
    pub fn read_record(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: usize,
        delimiter_bytes: &[u8],
    ) -> Option<Vec<u8>> {
        let mut notice_items = Vec::new();
        let record_result = self.stream_state.borrow_mut().read_record(
            max_length,
            delimiter_bytes,
            &mut notice_items,
        );
        report_notice_items(native_context, notice_items);
        record_result
    }

    /// Everything left, or at most `max_length` bytes
    /// (`stream_get_contents()`, php-src's `_php_stream_copy_to_mem()`).
    pub fn read_remaining(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: Option<usize>,
    ) -> Vec<u8> {
        let mut notice_items = Vec::new();
        let mut content_bytes = Vec::new();
        {
            let mut state_guard = self.stream_state.borrow_mut();
            loop {
                let wanted_length = match max_length {
                    Some(max_length) if content_bytes.len() >= max_length => break,
                    Some(max_length) => (max_length - content_bytes.len()).min(CHUNK_SIZE),
                    None => CHUNK_SIZE,
                };
                match state_guard.read_buffered(wanted_length, &mut notice_items) {
                    Some(chunk_bytes) if !chunk_bytes.is_empty() => {
                        content_bytes.extend_from_slice(&chunk_bytes)
                    }
                    _ => break,
                }
                if state_guard.is_eof && state_guard.get_buffered_count() == 0 {
                    break;
                }
            }
        }
        report_notice_items(native_context, notice_items);
        content_bytes
    }

    /// `fwrite()`: how many bytes were written; `None` when it failed.
    pub fn write_bytes(
        &self,
        native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize> {
        if written_bytes.is_empty() {
            return Some(0);
        }
        let output_target = self.stream_state.borrow().find_output_target();
        if let Some(output_target) = output_target {
            let is_written = match output_target {
                OutputTarget::ScriptOutput => native_context.write_output(written_bytes),
                OutputTarget::StandardOutput => native_context.write_standard_output(written_bytes),
                OutputTarget::StandardError => native_context.write_standard_error(written_bytes),
            };
            if !is_written {
                return None;
            }
            let mut state_guard = self.stream_state.borrow_mut();
            state_guard.stream_position += written_bytes.len() as i64;
            return Some(written_bytes.len());
        }
        let mut notice_items = Vec::new();
        let write_result = self
            .stream_state
            .borrow_mut()
            .write_buffered(written_bytes, &mut notice_items);
        report_notice_items(native_context, notice_items);
        write_result
    }

    /// `fseek()`: whether it moved (php-src's 0 or -1).
    pub fn seek_position(
        &self,
        native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> bool {
        let mut notice_items = Vec::new();
        let is_moved =
            self.stream_state
                .borrow_mut()
                .seek_stream(seek_offset, seek_whence, &mut notice_items);
        report_notice_items(native_context, notice_items);
        is_moved
    }

    /// `ftell()`: the position the script has reached; -1 when the stream
    /// can't seek.
    pub fn get_position(&self) -> i64 {
        self.stream_state.borrow().stream_position
    }

    /// `feof()`.
    pub fn is_at_end(&self) -> bool {
        let state_guard = self.stream_state.borrow();
        state_guard.get_buffered_count() == 0 && state_guard.is_eof
    }

    /// `fflush()`: false for a stream that can't flush (`php://input`).
    pub fn flush_stream(&self) -> bool {
        !matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::RequestInput(_)
        )
    }

    /// Whether `ftruncate()` works on the stream.
    pub fn can_truncate(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::PlainFile(_)
                | StreamBackend::MemoryBuffer(_)
                | StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError
        )
    }

    /// `ftruncate()`: whether the size changed.
    pub fn truncate_stream(&self, new_size: u64) -> bool {
        let mut state_guard = self.stream_state.borrow_mut();
        match &mut state_guard.stream_backend {
            StreamBackend::PlainFile(plain_file) => {
                plain_file.open_file.truncate_file(new_size).is_ok()
            }
            StreamBackend::MemoryBuffer(memory_buffer) => memory_buffer.truncate_memory(new_size),
            StreamBackend::StandardInput(_) => truncate_descriptor(0, new_size),
            StreamBackend::StandardOutput => truncate_descriptor(1, new_size),
            StreamBackend::StandardError => truncate_descriptor(2, new_size),
            _ => false,
        }
    }

    /// `fstat()`: `None` for a stream that has no status.
    pub fn read_metadata(&self) -> Option<FileMetadata> {
        let state_guard = self.stream_state.borrow();
        match &state_guard.stream_backend {
            StreamBackend::PlainFile(plain_file) => plain_file.open_file.read_open_metadata().ok(),
            StreamBackend::MemoryBuffer(memory_buffer) => Some(memory_buffer.read_memory_stat()),
            StreamBackend::StandardInput(_) => read_descriptor_metadata(0),
            StreamBackend::StandardOutput => read_descriptor_metadata(1),
            StreamBackend::StandardError => read_descriptor_metadata(2),
            _ => None,
        }
    }

    /// `flock()`: `Err` with the reason when it failed, or `None` when the
    /// stream can't be locked.
    pub fn lock_stream(
        &self,
        lock_kind: FileLockKind,
        is_nonblocking: bool,
    ) -> Option<io::Result<()>> {
        let mut state_guard = self.stream_state.borrow_mut();
        match &mut state_guard.stream_backend {
            StreamBackend::PlainFile(plain_file) => {
                Some(plain_file.open_file.lock_file(lock_kind, is_nonblocking))
            }
            _ => None,
        }
    }

    /// Whether `flock()` works on the stream (`stream_supports_lock()`).
    pub fn can_lock(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::PlainFile(_)
        )
    }

    /// `fsync()` / `fdatasync()`: `None` when the stream can't sync.
    pub fn sync_stream(&self, is_data_only: bool) -> Option<bool> {
        let mut state_guard = self.stream_state.borrow_mut();
        match &mut state_guard.stream_backend {
            StreamBackend::PlainFile(plain_file) => {
                Some(plain_file.open_file.sync_file(is_data_only).is_ok())
            }
            StreamBackend::StandardInput(_)
            | StreamBackend::StandardOutput
            | StreamBackend::StandardError => Some(true),
            _ => None,
        }
    }

    /// `stream_isatty()`.
    pub fn is_terminal_stream(&self) -> bool {
        let state_guard = self.stream_state.borrow();
        let file_descriptor = match &state_guard.stream_backend {
            StreamBackend::PlainFile(plain_file) => return plain_file.open_file.is_terminal_file(),
            StreamBackend::StandardInput(_) => 0,
            StreamBackend::StandardOutput => 1,
            StreamBackend::StandardError => 2,
            _ => return false,
        };
        // SAFETY: isatty only inspects the descriptor.
        unsafe { libc::isatty(file_descriptor) == 1 }
    }

    /// `stream_is_local()`: every stream nphp opens is.
    pub fn is_local_stream(&self) -> bool {
        true
    }

    /// Whether `opendir()` opened it.
    pub fn is_directory_stream(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::DirectoryListing(_)
        )
    }

    /// Whether `fclose()` must refuse it (a directory handle).
    pub fn is_fclose_refused(&self) -> bool {
        self.is_directory_stream()
    }

    /// `readdir()`: the next name, `None` after the last.
    pub fn read_directory_entry(&self) -> Option<Vec<u8>> {
        let mut state_guard = self.stream_state.borrow_mut();
        let StreamBackend::DirectoryListing(directory_listing) = &mut state_guard.stream_backend
        else {
            return None;
        };
        let entry_name = directory_listing
            .name_items
            .get(directory_listing.entry_index)?
            .clone();
        directory_listing.entry_index += 1;
        Some(entry_name)
    }

    /// `rewinddir()`.
    pub fn rewind_directory(&self) {
        let mut state_guard = self.stream_state.borrow_mut();
        if let StreamBackend::DirectoryListing(directory_listing) = &mut state_guard.stream_backend
        {
            directory_listing.entry_index = 0;
        }
    }

    /// `stream_set_blocking()`: php-src fails only when `fcntl()` does,
    /// and a stream without the option counts as done.
    pub fn set_blocking(&self, is_blocking: bool) -> bool {
        let mut state_guard = self.stream_state.borrow_mut();
        if matches!(
            state_guard.stream_backend,
            StreamBackend::PlainFile(_)
                | StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError
        ) {
            state_guard.is_blocking = is_blocking;
        }
        true
    }

    /// `stream_set_chunk_size()`: the previous size.
    pub fn set_chunk_size(&self, chunk_size: usize) -> usize {
        let mut state_guard = self.stream_state.borrow_mut();
        std::mem::replace(&mut state_guard.chunk_size, chunk_size)
    }

    /// `stream_set_read_buffer()` with 0 turns the read buffer off.
    pub fn set_read_buffering(&self, is_buffered: bool) {
        self.stream_state.borrow_mut().is_unbuffered = !is_buffered;
    }

    /// `stream_get_meta_data()`.
    pub fn describe_meta_data(&self) -> StreamMetaData {
        let state_guard = self.stream_state.borrow();
        StreamMetaData {
            is_timed_out: false,
            is_blocked: state_guard.is_blocking,
            is_eof: state_guard.get_buffered_count() == 0 && state_guard.is_eof,
            wrapper_type: state_guard.wrapper_type,
            stream_type: state_guard.stream_type,
            mode_text: state_guard.mode_text.clone(),
            unread_count: state_guard.get_buffered_count() as i64,
            is_seekable: state_guard.is_seekable(),
            uri_text: state_guard.uri_text.clone(),
            own_meta: state_guard.own_meta.clone(),
        }
    }

    /// The context the stream was opened with, if any.
    pub fn get_context(&self) -> Option<ResourceHandle> {
        self.stream_state.borrow().stream_context.clone()
    }

    pub fn set_context(&self, stream_context: ResourceHandle) {
        self.stream_state.borrow_mut().stream_context = Some(stream_context);
    }

    /// Frees what the stream holds (`fclose()`): a `tmpfile()` file is
    /// deleted.
    pub fn close_stream(&self) {
        let mut state_guard = self.stream_state.borrow_mut();
        state_guard.stream_backend = StreamBackend::ClosedStream;
        state_guard.enclosed_resource = None;
        state_guard.read_buffer.clear();
        state_guard.read_offset = 0;
    }

    fn create_stream(stream_backend: StreamBackend, stream_shape: StreamShape) -> PhpStream {
        let is_unbuffered = matches!(
            stream_backend,
            StreamBackend::MemoryBuffer(_) | StreamBackend::DirectoryListing(_)
        );
        let is_unseekable = match &stream_backend {
            StreamBackend::StandardInput(standard_input) => !standard_input.is_seekable,
            StreamBackend::StandardOutput | StreamBackend::StandardError => true,
            _ => false,
        };
        PhpStream {
            stream_state: RefCell::new(StreamState {
                stream_backend,
                mode_text: stream_shape.mode_text,
                wrapper_type: stream_shape.wrapper_type,
                stream_type: stream_shape.stream_type,
                uri_text: stream_shape.uri_text,
                stream_context: None,
                enclosed_resource: None,
                own_meta: matches!(stream_shape.stream_type, "TEMP").then(PhpArray::create_empty),
                is_eof: false,
                stream_position: if is_unseekable { -1 } else { 0 },
                read_buffer: Vec::new(),
                read_offset: 0,
                is_unbuffered,
                is_unseekable,
                is_blocking: true,
                chunk_size: CHUNK_SIZE,
            }),
        }
    }
}

/// Opens a stream for `fopen()` and the other functions that take a file
/// name (php-src's `php_stream_open_wrapper_ex()`). `Ok(None)` when it
/// failed, after the warnings; `Err` for an empty path (a `ValueError`).
/// Only the network and user wrappers keep `stream_context` (none of
/// nphp's wrappers do yet): `stream_context_get_options()` of a file
/// stream gives a new, empty context, as in PHP.
pub fn open_stream(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<ResourceHandle>, NativeError> {
    if path_bytes.is_empty() {
        return Err(NativeError::create_value_error("Path must not be empty"));
    }
    drop(stream_context);
    let (wrapper_kind, open_path) =
        locate_stream_wrapper(native_context, path_bytes, open_flag.report_errors);
    let open_result = match wrapper_kind {
        WrapperKind::PlainFiles => {
            open_plain_file(native_context, &open_path, mode_bytes, open_flag)
        }
        WrapperKind::PhpWrapper => open_php_url(native_context, &open_path, mode_bytes),
        WrapperKind::DataWrapper => open_data_url(&open_path, mode_bytes),
        WrapperKind::NoWrapper => Err(WrapperFailure::DisplayedMessage(
            "no suitable wrapper could be found".to_string(),
        )),
    };
    let wrapper_kind_label = match &open_result {
        Ok(php_stream) => php_stream.stream_state.borrow().stream_type,
        Err(_) => "",
    };
    match open_result {
        Ok(php_stream) => {
            let has_enclosed_stream = matches!(wrapper_kind_label, "TEMP" | "RFC2397");
            let resource_handle =
                ResourceHandle::create_resource(STREAM_RESOURCE_TYPE, Rc::new(php_stream));
            let php_stream = PhpStream::find_resource_stream(&resource_handle)
                .expect("the resource was just made from a stream");
            {
                let mut state_guard = php_stream.stream_state.borrow_mut();
                if has_enclosed_stream {
                    state_guard.enclosed_resource = Some(ResourceHandle::create_resource(
                        STREAM_RESOURCE_TYPE,
                        Rc::new(()),
                    ));
                }
                state_guard.uri_text = Some(path_bytes.to_vec());
                // php-src asks an appending stream where it is.
                if mode_bytes.contains(&b'a') && state_guard.stream_position == 0 {
                    state_guard.refresh_append_position();
                }
            }
            Ok(Some(resource_handle))
        }
        Err(WrapperFailure::ThrownError(native_error)) => Err(native_error),
        Err(wrapper_failure) => {
            if open_flag.report_errors {
                let reason_text = match wrapper_failure {
                    WrapperFailure::OpenFailure(io_error) => describe_io_error(&io_error),
                    WrapperFailure::DisplayedMessage(reason_text) => reason_text,
                    WrapperFailure::OperationFailure => "operation failed".to_string(),
                    WrapperFailure::ThrownError(_) => unreachable!("handled above"),
                };
                report_path_warning(
                    native_context,
                    path_bytes,
                    &format!("Failed to open stream: {reason_text}"),
                );
            }
            Ok(None)
        }
    }
}

/// `opendir()` (php-src's `php_stream_opendir()`): `None` after the
/// warning when it failed.
pub fn open_directory_stream(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<ResourceHandle> {
    if path_bytes.is_empty() {
        return None;
    }
    let (wrapper_kind, open_path) = locate_stream_wrapper(native_context, path_bytes, true);
    let failure_reason = match wrapper_kind {
        WrapperKind::PlainFiles => {
            let file_access = native_context.get_file_access();
            match file_access.read_directory_listing(&make_os_path(&open_path)) {
                Ok(name_items) => {
                    let php_stream = PhpStream::create_stream(
                        StreamBackend::DirectoryListing(DirectoryListing {
                            name_items,
                            entry_index: 0,
                        }),
                        StreamShape {
                            mode_text: b"r".to_vec(),
                            wrapper_type: Some("plainfile"),
                            stream_type: "dir",
                            uri_text: Some(path_bytes.to_vec()),
                        },
                    );
                    return Some(ResourceHandle::create_resource(
                        STREAM_RESOURCE_TYPE,
                        Rc::new(php_stream),
                    ));
                }
                Err(io_error) => describe_io_error(&io_error),
            }
        }
        WrapperKind::PhpWrapper | WrapperKind::DataWrapper => "not implemented".to_string(),
        WrapperKind::NoWrapper => "no suitable wrapper could be found".to_string(),
    };
    report_path_warning(
        native_context,
        path_bytes,
        &format!("Failed to open directory: {failure_reason}"),
    );
    None
}

/// `tmpfile()`: a new file in the temporary directory, opened "r+b",
/// deleted when the stream closes. `None` after a warning when it failed.
pub fn create_temp_file_stream(
    native_context: &mut dyn NativeContext,
    temp_directory: &Path,
) -> Option<ResourceHandle> {
    let file_access = native_context.get_file_access();
    let temp_path = match file_access.create_temp_file(temp_directory, b"php") {
        Ok(temp_path) => temp_path,
        Err(_) => {
            native_context.report_warning(
                "Unable to create temporary file, Check permissions in temporary files directory.",
            );
            return None;
        }
    };
    let open_option = FileOpenOption {
        can_read: true,
        can_write: true,
        ..FileOpenOption::default()
    };
    let open_file = match file_access.open_file(&temp_path, &open_option) {
        Ok(open_file) => open_file,
        Err(_) => {
            let _ = file_access.remove_file(&temp_path);
            return None;
        }
    };
    let path_bytes = convert_path_to_bytes(&temp_path);
    let php_stream = PhpStream::create_stream(
        StreamBackend::PlainFile(PlainFile {
            open_file,
            temp_file: Some((file_access, temp_path)),
        }),
        StreamShape {
            mode_text: b"r+b".to_vec(),
            wrapper_type: Some("plainfile"),
            stream_type: "STDIO",
            uri_text: Some(path_bytes),
        },
    );
    Some(ResourceHandle::create_resource(
        STREAM_RESOURCE_TYPE,
        Rc::new(php_stream),
    ))
}

/// `STDIN`, `STDOUT` and `STDERR`, which the command line defines before
/// the script runs (ids 1, 2 and 3).
pub fn create_standard_stream_items() -> Vec<(&'static str, ResourceHandle)> {
    let standard_input = StandardInput {
        is_seekable: is_descriptor_seekable(0),
    };
    [
        (
            "STDIN",
            StreamBackend::StandardInput(standard_input),
            b"rb".as_slice(),
            "php://stdin",
        ),
        (
            "STDOUT",
            StreamBackend::StandardOutput,
            b"wb".as_slice(),
            "php://stdout",
        ),
        (
            "STDERR",
            StreamBackend::StandardError,
            b"wb".as_slice(),
            "php://stderr",
        ),
    ]
    .into_iter()
    .map(|(constant_name, stream_backend, mode_bytes, uri_text)| {
        let php_stream = PhpStream::create_stream(
            stream_backend,
            StreamShape {
                mode_text: mode_bytes.to_vec(),
                wrapper_type: Some("PHP"),
                stream_type: "STDIO",
                uri_text: Some(uri_text.as_bytes().to_vec()),
            },
        );
        (
            constant_name,
            ResourceHandle::create_resource(STREAM_RESOURCE_TYPE, Rc::new(php_stream)),
        )
    })
    .collect()
}

/// The stream of argument `parameter_index` (php-src's
/// `PHP_Z_PARAM_STREAM`): a `TypeError` when it isn't an open stream.
pub fn read_stream_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<(ResourceHandle, Rc<PhpStream>), NativeError> {
    let argument_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    let PhpValue::Resource(resource_handle) = argument_value else {
        return Err(create_resource_type_error(
            native_context,
            parameter_index,
            parameter_name,
            &argument_value,
        ));
    };
    match PhpStream::find_resource_stream(&resource_handle) {
        Some(php_stream) => Ok((resource_handle, php_stream)),
        None => Err(native_context.create_argument_error(
            "TypeError",
            parameter_index + 1,
            parameter_name,
            "must be an open stream resource",
        )),
    }
}

/// The `TypeError` for an argument that must be a resource.
pub fn create_resource_type_error(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
    argument_value: &PhpValue,
) -> NativeError {
    native_context.create_argument_error(
        "TypeError",
        parameter_index + 1,
        parameter_name,
        &format!(
            "must be of type resource, {} given",
            describe_value_name(argument_value)
        ),
    )
}

/// The context argument (`$context = null`): the default context when
/// none was given and `use_default`, as php-src's
/// `php_stream_context_from_zval()`; a `TypeError` for anything that isn't
/// a context.
pub fn read_context_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    use_default: bool,
) -> Result<Option<ResourceHandle>, NativeError> {
    let argument_value = if native_context.get_argument_count() > parameter_index {
        native_context
            .read_argument(parameter_index)
            .resolve_reference()
    } else {
        PhpValue::Null
    };
    match argument_value {
        PhpValue::Null => Ok(if use_default {
            Some(ensure_default_context(native_context))
        } else {
            None
        }),
        PhpValue::Resource(resource_handle) => {
            if resource_handle.get_payload::<StreamContext>().is_some() {
                Ok(Some(resource_handle))
            } else {
                Err(NativeError::create_type_error(format!(
                    "{}(): supplied resource is not a valid Stream-Context resource",
                    native_context.get_function_name()
                )))
            }
        }
        other_value => Err(create_resource_type_error(
            native_context,
            parameter_index,
            "context",
            &other_value,
        )),
    }
}

/// The request's default context, made the first time it is needed.
pub fn ensure_default_context(native_context: &mut dyn NativeContext) -> ResourceHandle {
    let stream_registry = native_context
        .get_extension_state()
        .get_state::<StreamRegistry>();
    stream_registry
        .default_context
        .get_or_insert_with(|| {
            ResourceHandle::create_resource(
                CONTEXT_RESOURCE_TYPE,
                Rc::new(StreamContext::default()),
            )
        })
        .clone()
}

/// Whether a path names a wrapper (`php://memory`, `file:///x`,
/// `data:...`, or one nphp doesn't have), which only a stream opens.
pub fn has_wrapper_scheme(path_bytes: &[u8]) -> bool {
    let scheme_length = path_bytes
        .iter()
        .take_while(|byte_value| {
            byte_value.is_ascii_alphanumeric() || matches!(byte_value, b'+' | b'-' | b'.')
        })
        .count();
    scheme_length > 1
        && path_bytes.get(scheme_length) == Some(&b':')
        && (path_bytes[scheme_length + 1..].starts_with(b"//")
            || (scheme_length == 4 && path_bytes[..5].eq_ignore_ascii_case(b"data:")))
}

/// Uses up one resource id, as php-src does when a function opens and
/// frees a stream on its own (`file_get_contents()`, `include`, ...), so
/// the ids that follow are PHP's.
pub fn consume_stream_id() {
    drop(ResourceHandle::create_resource(
        STREAM_RESOURCE_TYPE,
        Rc::new(()),
    ));
}

/// Closes a stream resource (`fclose()`): the resource stays, closed.
pub fn close_stream_resource(resource_handle: &ResourceHandle) {
    if let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) {
        php_stream.close_stream();
    }
    resource_handle.close_resource();
}

/// The names `stream_get_wrappers()` lists.
pub fn collect_wrapper_names() -> Vec<&'static str> {
    vec!["php", "file", "data"]
}

/// php-src's `zend_zval_value_name()`: how type errors name a value.
pub fn describe_value_name(php_value: &PhpValue) -> String {
    match php_value {
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        other_value => other_value.get_type_name(),
    }
}

/// php-src's `php_stream_parse_fopen_modes()`: `None` for a mode it
/// doesn't know.
pub fn parse_open_mode(mode_bytes: &[u8]) -> Option<FileOpenOption> {
    let mut open_option = FileOpenOption::default();
    match mode_bytes.first()? {
        b'r' => {}
        b'w' => {
            open_option.is_truncate = true;
            open_option.can_create = true;
        }
        b'a' => {
            open_option.can_create = true;
            open_option.is_append = true;
        }
        b'x' => {
            open_option.can_create = true;
            open_option.is_exclusive = true;
        }
        b'c' => open_option.can_create = true,
        _ => return None,
    }
    if mode_bytes.contains(&b'+') {
        open_option.can_read = true;
        open_option.can_write = true;
    } else if mode_bytes[0] == b'r' {
        open_option.can_read = true;
    } else {
        open_option.can_write = true;
    }
    Some(open_option)
}

/// An `io::Error` as PHP words it: `strerror()`'s text, without Rust's
/// " (os error N)".
pub fn describe_io_error(io_error: &io::Error) -> String {
    match io_error.raw_os_error() {
        Some(error_number) => {
            // SAFETY: strerror returns a valid NUL-terminated string.
            let message_pointer = unsafe { libc::strerror(error_number) };
            // SAFETY: as above.
            unsafe { std::ffi::CStr::from_ptr(message_pointer) }
                .to_string_lossy()
                .into_owned()
        }
        None => io_error.to_string(),
    }
}

/// A path as the operating system takes it.
pub fn make_os_path(path_bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(path_bytes))
}

/// A path's bytes.
pub fn convert_path_to_bytes(file_path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    file_path.as_os_str().as_bytes().to_vec()
}

/// php-src's `php_error_docref1()`: a warning that names the path, as
/// `fopen(/nope): Failed to open stream: ...`.
pub fn report_path_warning(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    warning_text: &str,
) {
    let function_name = native_context.get_function_name();
    native_context.report_diagnostic(
        DiagnosticLevel::Warning,
        format!(
            "{function_name}({}): {warning_text}",
            PhpString::from(path_bytes).convert_to_lossy_text()
        ),
    );
}

/// A message to report once the stream is no longer borrowed.
struct StreamNotice {
    diagnostic_level: DiagnosticLevel,
    notice_text: String,
}

fn report_notice_items(native_context: &mut dyn NativeContext, notice_items: Vec<StreamNotice>) {
    for stream_notice in notice_items {
        match stream_notice.diagnostic_level {
            DiagnosticLevel::Notice => native_context.report_notice(&stream_notice.notice_text),
            _ => native_context.report_warning(&stream_notice.notice_text),
        }
    }
}

/// Where a stream's writes go when they need the engine.
#[derive(Clone, Copy)]
enum OutputTarget {
    ScriptOutput,
    StandardOutput,
    StandardError,
}

/// How a stream looks from `stream_get_meta_data()`.
struct StreamShape {
    mode_text: Vec<u8>,
    wrapper_type: Option<&'static str>,
    stream_type: &'static str,
    uri_text: Option<Vec<u8>>,
}

/// php-src's `php_stream`: the state every stream has.
struct StreamState {
    stream_backend: StreamBackend,
    mode_text: Vec<u8>,
    wrapper_type: Option<&'static str>,
    stream_type: &'static str,
    uri_text: Option<Vec<u8>>,
    stream_context: Option<ResourceHandle>,
    /// The memory stream a temp stream keeps its bytes in: php-src makes
    /// it a resource of its own, right after the temp stream.
    enclosed_resource: Option<ResourceHandle>,
    /// A temp stream's meta data entries (see [`StreamMetaData::own_meta`]).
    own_meta: Option<PhpArray>,
    is_eof: bool,
    /// The position the script has reached (`ftell()`); it starts at -1
    /// when the stream can't seek, and moves with every read and write
    /// all the same, as in php-src.
    stream_position: i64,
    /// Bytes read ahead; the unread ones start at `read_offset`.
    read_buffer: Vec<u8>,
    read_offset: usize,
    /// `PHP_STREAM_FLAG_NO_BUFFER`.
    is_unbuffered: bool,
    /// `PHP_STREAM_FLAG_NO_SEEK`.
    is_unseekable: bool,
    is_blocking: bool,
    chunk_size: usize,
}

impl StreamState {
    fn get_buffered_count(&self) -> usize {
        self.read_buffer.len() - self.read_offset
    }

    fn is_seekable(&self) -> bool {
        self.has_seek_operation() && !self.is_unseekable
    }

    fn has_seek_operation(&self) -> bool {
        matches!(
            self.stream_backend,
            StreamBackend::PlainFile(_)
                | StreamBackend::MemoryBuffer(_)
                | StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError
                | StreamBackend::RequestInput(_)
                | StreamBackend::DirectoryListing(_)
        )
    }

    fn find_output_target(&self) -> Option<OutputTarget> {
        match self.stream_backend {
            StreamBackend::ScriptOutput => Some(OutputTarget::ScriptOutput),
            StreamBackend::StandardOutput => Some(OutputTarget::StandardOutput),
            StreamBackend::StandardError => Some(OutputTarget::StandardError),
            _ => None,
        }
    }

    /// After opening for appending: the position is the end.
    fn refresh_append_position(&mut self) {
        if !self.is_seekable() {
            return;
        }
        if let Some(new_position) = self.seek_backend(0, SEEK_CUR) {
            self.stream_position = new_position;
        }
    }

    /// php-src's `_php_stream_read()`.
    fn read_buffered(
        &mut self,
        mut wanted_length: usize,
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<Vec<u8>> {
        let mut read_bytes = Vec::new();
        let is_greedy = matches!(
            self.stream_backend,
            StreamBackend::PlainFile(_) | StreamBackend::MemoryBuffer(_)
        );
        while wanted_length > 0 {
            let buffered_count = self.get_buffered_count();
            if buffered_count > 0 {
                let taken_count = buffered_count.min(wanted_length);
                read_bytes.extend_from_slice(
                    &self.read_buffer[self.read_offset..self.read_offset + taken_count],
                );
                self.read_offset += taken_count;
                wanted_length -= taken_count;
            }
            if wanted_length == 0 {
                break;
            }
            let taken_count = if self.is_unbuffered || self.chunk_size == 1 {
                let mut chunk_bytes = vec![0; wanted_length];
                match self.read_backend(&mut chunk_bytes, notice_items) {
                    Some(chunk_length) => {
                        read_bytes.extend_from_slice(&chunk_bytes[..chunk_length]);
                        chunk_length
                    }
                    None => {
                        if read_bytes.is_empty() {
                            return None;
                        }
                        break;
                    }
                }
            } else {
                if !self.fill_read_buffer(wanted_length, notice_items) {
                    if read_bytes.is_empty() {
                        return None;
                    }
                    break;
                }
                let taken_count = self.get_buffered_count().min(wanted_length);
                read_bytes.extend_from_slice(
                    &self.read_buffer[self.read_offset..self.read_offset + taken_count],
                );
                self.read_offset += taken_count;
                taken_count
            };
            if taken_count == 0 {
                break;
            }
            wanted_length -= taken_count;
            if !is_greedy {
                break;
            }
        }
        if !read_bytes.is_empty() {
            self.stream_position += read_bytes.len() as i64;
        }
        Some(read_bytes)
    }

    /// php-src's `_php_stream_fill_read_buffer()` (no filters): reads one
    /// chunk when fewer than `wanted_length` bytes are buffered. False
    /// when the read failed.
    fn fill_read_buffer(
        &mut self,
        wanted_length: usize,
        notice_items: &mut Vec<StreamNotice>,
    ) -> bool {
        if self.get_buffered_count() >= wanted_length {
            return true;
        }
        if self.read_offset > 0 {
            self.read_buffer.drain(..self.read_offset);
            self.read_offset = 0;
        }
        let mut chunk_bytes = vec![0; self.chunk_size.max(1)];
        match self.read_backend(&mut chunk_bytes, notice_items) {
            Some(chunk_length) => {
                self.read_buffer
                    .extend_from_slice(&chunk_bytes[..chunk_length]);
                true
            }
            None => false,
        }
    }

    /// php-src's `_php_stream_get_line()`.
    fn read_line(
        &mut self,
        max_length: Option<usize>,
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<Vec<u8>> {
        // `max_length` counts the NUL php-src adds: at most
        // `max_length - 1` bytes.
        let mut remaining_room = max_length.map(|max_length| max_length.saturating_sub(1));
        if remaining_room == Some(0) {
            return None;
        }
        let mut line_bytes = Vec::new();
        loop {
            let buffered_count = self.get_buffered_count();
            if buffered_count > 0 {
                let unread_slice = &self.read_buffer[self.read_offset..];
                let (mut copy_count, mut is_done) = match unread_slice
                    .iter()
                    .position(|byte_value| *byte_value == b'\n')
                {
                    Some(line_end) => (line_end + 1, true),
                    None => (buffered_count, false),
                };
                if let Some(room_left) = remaining_room
                    && copy_count >= room_left
                {
                    copy_count = room_left;
                    is_done = true;
                }
                line_bytes.extend_from_slice(&unread_slice[..copy_count]);
                self.read_offset += copy_count;
                self.stream_position += copy_count as i64;
                if let Some(room_left) = remaining_room.as_mut() {
                    *room_left -= copy_count;
                }
                if is_done {
                    break;
                }
            } else if self.is_eof {
                break;
            } else {
                let wanted_length = match remaining_room {
                    Some(room_left) => room_left.min(self.chunk_size),
                    None => self.chunk_size,
                };
                if !self.fill_read_buffer(wanted_length, notice_items) && self.is_eof {
                    break;
                }
                if self.get_buffered_count() == 0 {
                    break;
                }
            }
        }
        if line_bytes.is_empty() {
            None
        } else {
            Some(line_bytes)
        }
    }

    /// php-src's `php_stream_get_record()`.
    fn read_record(
        &mut self,
        max_length: usize,
        delimiter_bytes: &[u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<Vec<u8>> {
        let max_length = if max_length == 0 {
            CHUNK_SIZE
        } else {
            max_length
        };
        // Read until the buffer holds the delimiter, `max_length` bytes or
        // everything left.
        loop {
            let unread_slice = &self.read_buffer[self.read_offset..];
            let found_index = find_subslice(unread_slice, delimiter_bytes);
            if found_index.is_some() || unread_slice.len() >= max_length || self.is_eof {
                break;
            }
            let before_count = self.get_buffered_count();
            self.fill_read_buffer(before_count + 1, notice_items);
            if self.get_buffered_count() == before_count {
                break;
            }
        }
        let unread_slice = &self.read_buffer[self.read_offset..];
        let search_slice = &unread_slice[..unread_slice.len().min(max_length)];
        let (record_length, skip_length) = match find_subslice(search_slice, delimiter_bytes) {
            Some(found_index) => (found_index, delimiter_bytes.len()),
            None => {
                if search_slice.len() < max_length && !self.is_eof {
                    return None;
                }
                if search_slice.is_empty() {
                    return None;
                }
                (search_slice.len(), 0)
            }
        };
        let record_bytes = unread_slice[..record_length].to_vec();
        let consumed_count = (record_length + skip_length).min(unread_slice.len());
        self.read_offset += consumed_count;
        self.stream_position += consumed_count as i64;
        Some(record_bytes)
    }

    /// php-src's `_php_stream_write_buffer()`.
    fn write_buffered(
        &mut self,
        written_bytes: &[u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        if !self.can_write_backend() {
            notice_items.push(StreamNotice {
                diagnostic_level: DiagnosticLevel::Notice,
                notice_text: "Stream is not writable".to_string(),
            });
            return None;
        }
        // Write where the script is, not where the read-ahead got to.
        if self.is_seekable() && self.get_buffered_count() > 0 {
            self.read_buffer.clear();
            self.read_offset = 0;
            if let Some(new_position) = self.seek_backend(self.stream_position, SEEK_SET) {
                self.stream_position = new_position;
            }
        }
        let mut written_count = 0;
        while written_count < written_bytes.len() {
            match self.write_backend(&written_bytes[written_count..], notice_items) {
                Some(chunk_count) if chunk_count > 0 => {
                    written_count += chunk_count;
                    self.stream_position += chunk_count as i64;
                }
                _ => {
                    if written_count == 0 {
                        return None;
                    }
                    break;
                }
            }
        }
        Some(written_count)
    }

    /// php-src's `_php_stream_seek()`.
    fn seek_stream(
        &mut self,
        mut seek_offset: i64,
        mut seek_whence: i64,
        notice_items: &mut Vec<StreamNotice>,
    ) -> bool {
        if !self.is_unbuffered {
            let buffered_count = self.get_buffered_count() as i64;
            match seek_whence {
                SEEK_CUR if seek_offset > 0 && seek_offset <= buffered_count => {
                    self.read_offset += seek_offset as usize;
                    self.stream_position += seek_offset;
                    self.is_eof = false;
                    return true;
                }
                SEEK_SET
                    if seek_offset > self.stream_position
                        && seek_offset <= self.stream_position + buffered_count =>
                {
                    self.read_offset += (seek_offset - self.stream_position) as usize;
                    self.stream_position = seek_offset;
                    self.is_eof = false;
                    return true;
                }
                _ => {}
            }
        }
        if self.is_seekable() {
            match seek_whence {
                SEEK_CUR => {
                    seek_offset = self.stream_position.saturating_add(seek_offset);
                    seek_whence = SEEK_SET;
                }
                SEEK_SET if seek_offset < 0 => return false,
                _ => {}
            }
            let seek_result = self.seek_backend(seek_offset, seek_whence);
            if let Some(new_position) = seek_result {
                self.stream_position = new_position;
                self.is_eof = false;
            }
            self.read_buffer.clear();
            self.read_offset = 0;
            return seek_result.is_some();
        }
        // Emulate a forward seek with reads.
        if seek_whence == SEEK_CUR && seek_offset >= 0 {
            let mut remaining_count = seek_offset as usize;
            while remaining_count > 0 {
                match self.read_buffered(remaining_count.min(1024), notice_items) {
                    Some(read_bytes) if !read_bytes.is_empty() => {
                        remaining_count -= read_bytes.len()
                    }
                    _ => return false,
                }
            }
            self.is_eof = false;
            return true;
        }
        notice_items.push(StreamNotice {
            diagnostic_level: DiagnosticLevel::Warning,
            notice_text: "Stream does not support seeking".to_string(),
        });
        false
    }

    /// The backend's read (php-src's `ops->read`): bytes read, `None` for
    /// -1. Sets `is_eof` as the backend does.
    fn read_backend(
        &mut self,
        read_buffer: &mut [u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        let requested_count = read_buffer.len();
        match &mut self.stream_backend {
            StreamBackend::PlainFile(plain_file) => {
                match plain_file.open_file.read_bytes(read_buffer) {
                    Ok(0) => {
                        self.is_eof = true;
                        Some(0)
                    }
                    Ok(read_count) => Some(read_count),
                    Err(io_error) => {
                        report_read_failure(requested_count, &io_error, notice_items);
                        if io_error.raw_os_error() != Some(libc::EBADF) {
                            self.is_eof = true;
                        }
                        None
                    }
                }
            }
            StreamBackend::StandardInput(_) => {
                // SAFETY: reads into the buffer, within its length.
                let read_count =
                    unsafe { libc::read(0, read_buffer.as_mut_ptr().cast(), read_buffer.len()) };
                if read_count < 0 {
                    let io_error = io::Error::last_os_error();
                    report_read_failure(requested_count, &io_error, notice_items);
                    self.is_eof = true;
                    None
                } else {
                    if read_count == 0 {
                        self.is_eof = true;
                    }
                    Some(read_count as usize)
                }
            }
            StreamBackend::StandardOutput | StreamBackend::StandardError => {
                let io_error = io::Error::from_raw_os_error(libc::EBADF);
                report_read_failure(requested_count, &io_error, notice_items);
                None
            }
            StreamBackend::MemoryBuffer(memory_buffer)
            | StreamBackend::RequestInput(memory_buffer) => {
                let read_count = memory_buffer.read_memory(read_buffer);
                // A temp stream reads its inner memory stream greedily, so
                // a short read already found the end.
                let is_temp_stream = self.enclosed_resource.is_some();
                if read_count == 0 || (is_temp_stream && read_count < requested_count) {
                    self.is_eof = true;
                }
                Some(read_count)
            }
            StreamBackend::ScriptOutput => {
                self.is_eof = true;
                None
            }
            StreamBackend::DirectoryListing(_) | StreamBackend::ClosedStream => None,
        }
    }

    fn can_write_backend(&self) -> bool {
        !matches!(
            self.stream_backend,
            StreamBackend::DirectoryListing(_) | StreamBackend::ClosedStream
        )
    }

    /// The backend's write: bytes written, `None` for -1.
    fn write_backend(
        &mut self,
        written_bytes: &[u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        match &mut self.stream_backend {
            StreamBackend::PlainFile(plain_file) => {
                match plain_file.open_file.write_bytes(written_bytes) {
                    Ok(written_count) => Some(written_count),
                    Err(io_error) => {
                        if !matches!(io_error.kind(), io::ErrorKind::WouldBlock) {
                            notice_items.push(StreamNotice {
                                diagnostic_level: DiagnosticLevel::Notice,
                                notice_text: format!(
                                    "Write of {} bytes failed with errno={} {}",
                                    written_bytes.len(),
                                    io_error.raw_os_error().unwrap_or(0),
                                    describe_io_error(&io_error)
                                ),
                            });
                            None
                        } else {
                            Some(0)
                        }
                    }
                }
            }
            StreamBackend::StandardInput(_) => {
                // SAFETY: writes from the slice, within its length.
                let written_count =
                    unsafe { libc::write(0, written_bytes.as_ptr().cast(), written_bytes.len()) };
                if written_count < 0 {
                    let io_error = io::Error::last_os_error();
                    notice_items.push(StreamNotice {
                        diagnostic_level: DiagnosticLevel::Notice,
                        notice_text: format!(
                            "Write of {} bytes failed with errno={} {}",
                            written_bytes.len(),
                            io_error.raw_os_error().unwrap_or(0),
                            describe_io_error(&io_error)
                        ),
                    });
                    None
                } else {
                    Some(written_count as usize)
                }
            }
            StreamBackend::MemoryBuffer(memory_buffer) => memory_buffer.write_memory(written_bytes),
            StreamBackend::RequestInput(_) => None,
            // These go through the engine (see `PhpStream::write_bytes`).
            StreamBackend::ScriptOutput
            | StreamBackend::StandardOutput
            | StreamBackend::StandardError => Some(written_bytes.len()),
            StreamBackend::DirectoryListing(_) | StreamBackend::ClosedStream => None,
        }
    }

    /// The backend's seek: the new position, `None` for -1.
    fn seek_backend(&mut self, seek_offset: i64, seek_whence: i64) -> Option<i64> {
        match &mut self.stream_backend {
            StreamBackend::PlainFile(plain_file) => {
                let seek_from = match seek_whence {
                    SEEK_SET => io::SeekFrom::Start(u64::try_from(seek_offset).ok()?),
                    SEEK_CUR => io::SeekFrom::Current(seek_offset),
                    SEEK_END => io::SeekFrom::End(seek_offset),
                    _ => return None,
                };
                plain_file
                    .open_file
                    .seek_position(seek_from)
                    .ok()
                    .and_then(|new_position| i64::try_from(new_position).ok())
            }
            StreamBackend::StandardInput(_) => {
                let seek_whence = match seek_whence {
                    SEEK_SET => libc::SEEK_SET,
                    SEEK_CUR => libc::SEEK_CUR,
                    SEEK_END => libc::SEEK_END,
                    _ => return None,
                };
                // SAFETY: lseek only moves the descriptor's offset.
                let new_position = unsafe { libc::lseek(0, seek_offset, seek_whence) };
                (new_position >= 0).then_some(new_position)
            }
            StreamBackend::MemoryBuffer(memory_buffer)
            | StreamBackend::RequestInput(memory_buffer) => {
                memory_buffer.seek_memory(seek_offset, seek_whence)
            }
            StreamBackend::DirectoryListing(directory_listing) => {
                directory_listing.entry_index = 0;
                Some(0)
            }
            _ => None,
        }
    }
}

/// php-src's `php_stream_ops`: what a stream reads from and writes to.
enum StreamBackend {
    PlainFile(PlainFile),
    MemoryBuffer(MemoryBuffer),
    StandardInput(StandardInput),
    StandardOutput,
    StandardError,
    /// `php://output`.
    ScriptOutput,
    /// `php://input`.
    RequestInput(MemoryBuffer),
    DirectoryListing(DirectoryListing),
    /// After `fclose()`.
    ClosedStream,
}

struct PlainFile {
    open_file: Box<dyn OpenFile>,
    /// A `tmpfile()` file, deleted with the stream.
    temp_file: Option<(Rc<dyn FileAccess>, PathBuf)>,
}

impl Drop for PlainFile {
    fn drop(&mut self) {
        if let Some((file_access, temp_path)) = &self.temp_file {
            let _ = file_access.remove_file(temp_path);
        }
    }
}

struct StandardInput {
    is_seekable: bool,
}

struct DirectoryListing {
    name_items: Vec<Vec<u8>>,
    entry_index: usize,
}

/// php-src's `php_stream_memory_data`.
struct MemoryBuffer {
    content_bytes: Vec<u8>,
    byte_position: usize,
    memory_mode: MemoryMode,
}

/// php-src's `TEMP_STREAM_*` modes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MemoryMode {
    ReadWrite,
    ReadOnly,
    AppendOnly,
}

impl MemoryMode {
    /// php-src's `php_stream_mode_from_str()`.
    fn parse_mode(mode_bytes: &[u8]) -> Self {
        if mode_bytes.contains(&b'a') {
            MemoryMode::AppendOnly
        } else if mode_bytes.contains(&b'w') || mode_bytes.contains(&b'+') {
            MemoryMode::ReadWrite
        } else {
            MemoryMode::ReadOnly
        }
    }

    /// php-src's `_php_stream_mode_to_str()`.
    fn get_mode_text(self) -> &'static [u8] {
        match self {
            MemoryMode::ReadOnly => b"rb",
            MemoryMode::AppendOnly => b"a+b",
            MemoryMode::ReadWrite => b"w+b",
        }
    }
}

impl MemoryBuffer {
    fn read_memory(&mut self, read_buffer: &mut [u8]) -> usize {
        if self.byte_position >= self.content_bytes.len() {
            return 0;
        }
        let read_count = read_buffer
            .len()
            .min(self.content_bytes.len() - self.byte_position);
        read_buffer[..read_count].copy_from_slice(
            &self.content_bytes[self.byte_position..self.byte_position + read_count],
        );
        self.byte_position += read_count;
        read_count
    }

    fn write_memory(&mut self, written_bytes: &[u8]) -> Option<usize> {
        match self.memory_mode {
            MemoryMode::ReadOnly => return None,
            MemoryMode::AppendOnly => self.byte_position = self.content_bytes.len(),
            MemoryMode::ReadWrite => {}
        }
        let end_position = self.byte_position + written_bytes.len();
        if end_position > self.content_bytes.len() {
            self.content_bytes.resize(end_position, 0);
        }
        self.content_bytes[self.byte_position..end_position].copy_from_slice(written_bytes);
        self.byte_position = end_position;
        Some(written_bytes.len())
    }

    /// php-src's `php_stream_memory_seek()`.
    fn seek_memory(&mut self, seek_offset: i64, seek_whence: i64) -> Option<i64> {
        let content_length = self.content_bytes.len() as i64;
        let new_position = match seek_whence {
            SEEK_CUR => self.byte_position as i64 + seek_offset,
            SEEK_SET => seek_offset,
            SEEK_END => content_length + seek_offset,
            _ => return None,
        };
        if new_position < 0 {
            self.byte_position = 0;
            return None;
        }
        self.byte_position = new_position as usize;
        Some(new_position)
    }

    fn truncate_memory(&mut self, new_size: u64) -> bool {
        if self.memory_mode == MemoryMode::ReadOnly {
            return false;
        }
        let Ok(new_size) = usize::try_from(new_size) else {
            return false;
        };
        self.content_bytes.resize(new_size, 0);
        if self.byte_position > new_size {
            self.byte_position = new_size;
        }
        true
    }

    /// php-src's `php_stream_memory_stat()`.
    fn read_memory_stat(&self) -> FileMetadata {
        let permission_bits = if self.memory_mode == MemoryMode::ReadOnly {
            0o444
        } else {
            0o666
        };
        FileMetadata {
            file_kind: crate::FileKind::PlainFile,
            file_mode: 0o100000 | permission_bits,
            file_size: self.content_bytes.len() as u64,
            device_id: 0xC,
            inode_number: 0,
            link_count: 1,
            user_id: 0,
            group_id: 0,
            special_device_id: u64::MAX,
            access_time: 0,
            modify_time: 0,
            change_time: 0,
            block_size: u64::MAX,
            block_count: u64::MAX,
        }
    }
}

/// Which wrapper opens a path.
enum WrapperKind {
    PlainFiles,
    PhpWrapper,
    DataWrapper,
    NoWrapper,
}

/// Why a wrapper didn't open a stream.
enum WrapperFailure {
    /// The plain-files wrapper: the error's text.
    OpenFailure(io::Error),
    /// Another wrapper's message.
    DisplayedMessage(String),
    /// "operation failed": the wrapper said why already.
    OperationFailure,
    /// An exception instead of a warning.
    ThrownError(NativeError),
}

/// php-src's `php_stream_locate_url_wrapper()`: the wrapper and the path
/// it opens (`file:///x` opens `/x`).
fn locate_stream_wrapper(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    report_errors: bool,
) -> (WrapperKind, Vec<u8>) {
    let scheme_length = path_bytes
        .iter()
        .take_while(|byte_value| {
            byte_value.is_ascii_alphanumeric() || matches!(byte_value, b'+' | b'-' | b'.')
        })
        .count();
    let has_scheme = scheme_length > 1
        && path_bytes.get(scheme_length) == Some(&b':')
        && (path_bytes[scheme_length + 1..].starts_with(b"//")
            || (scheme_length == 4 && path_bytes[..5].eq_ignore_ascii_case(b"data:")));
    if !has_scheme {
        return (WrapperKind::PlainFiles, path_bytes.to_vec());
    }
    let scheme_name = path_bytes[..scheme_length].to_ascii_lowercase();
    match scheme_name.as_slice() {
        b"php" => (WrapperKind::PhpWrapper, path_bytes.to_vec()),
        b"data" => (WrapperKind::DataWrapper, path_bytes.to_vec()),
        b"file" => {
            let is_localhost = path_bytes.len() >= 17
                && path_bytes[..17].eq_ignore_ascii_case(b"file://localhost/");
            let after_slashes = scheme_length + 3;
            if !is_localhost
                && after_slashes < path_bytes.len()
                && path_bytes[after_slashes] != b'/'
            {
                if report_errors {
                    native_context.report_warning(&format!(
                        "Remote host file access not supported, {}",
                        PhpString::from(path_bytes).convert_to_lossy_text()
                    ));
                }
                return (WrapperKind::NoWrapper, path_bytes.to_vec());
            }
            let mut open_start = if is_localhost { 16 } else { scheme_length + 2 };
            // Keep one slash: `file:////x` opens `/x`.
            while path_bytes.get(open_start + 1) == Some(&b'/') {
                open_start += 1;
            }
            (WrapperKind::PlainFiles, path_bytes[open_start..].to_vec())
        }
        _ => {
            let wrapper_name = &path_bytes[..scheme_length.min(31)];
            native_context.report_warning(&format!(
                "Unable to find the wrapper \"{}\" - did you forget to enable it when you configured PHP?",
                PhpString::from(wrapper_name).convert_to_lossy_text()
            ));
            (WrapperKind::PlainFiles, path_bytes.to_vec())
        }
    }
}

/// php-src's `_php_stream_fopen()`.
fn open_plain_file(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
) -> Result<PhpStream, WrapperFailure> {
    let Some(open_option) = parse_open_mode(mode_bytes) else {
        return Err(WrapperFailure::DisplayedMessage(format!(
            "`{}' is not a valid mode for fopen",
            PhpString::from(mode_bytes).convert_to_lossy_text()
        )));
    };
    let file_access = native_context.get_file_access();
    let mut file_path = make_os_path(path_bytes);
    if open_flag.use_include_path
        && let Some(found_path) = resolve_include_path(native_context, &*file_access, path_bytes)
    {
        file_path = found_path;
    }
    let open_file = file_access
        .open_file(&file_path, &open_option)
        .map_err(WrapperFailure::OpenFailure)?;
    Ok(PhpStream::create_stream(
        StreamBackend::PlainFile(PlainFile {
            open_file,
            temp_file: None,
        }),
        StreamShape {
            mode_text: mode_bytes.to_vec(),
            wrapper_type: Some("plainfile"),
            stream_type: "STDIO",
            uri_text: None,
        },
    ))
}

/// php-src's `php_resolve_path()` for a relative path: the first
/// `include_path` directory that has it.
fn resolve_include_path(
    native_context: &mut dyn NativeContext,
    file_access: &dyn FileAccess,
    path_bytes: &[u8],
) -> Option<PathBuf> {
    if path_bytes.starts_with(b"/")
        || path_bytes.starts_with(b"./")
        || path_bytes.starts_with(b"../")
    {
        return None;
    }
    let include_path = native_context.read_ini_value("include_path")?;
    for directory_bytes in include_path
        .get_byte_slice()
        .split(|byte_value| *byte_value == b':')
    {
        if directory_bytes.is_empty() {
            continue;
        }
        let mut candidate_bytes = directory_bytes.to_vec();
        candidate_bytes.push(b'/');
        candidate_bytes.extend_from_slice(path_bytes);
        let candidate_path = make_os_path(&candidate_bytes);
        if file_access.is_path_present(&candidate_path) {
            return Some(candidate_path);
        }
    }
    None
}

/// php-src's `php_stream_url_wrap_php()`.
fn open_php_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
) -> Result<PhpStream, WrapperFailure> {
    let resource_name = &path_bytes[6..];
    let lower_name = resource_name.to_ascii_lowercase();
    let php_shape = |stream_type: &'static str, mode_text: &[u8]| StreamShape {
        mode_text: mode_text.to_vec(),
        wrapper_type: Some("PHP"),
        stream_type,
        uri_text: None,
    };
    if lower_name.starts_with(b"temp") {
        let limit_text = &resource_name[4..];
        if limit_text.len() >= 11 && limit_text[..11].eq_ignore_ascii_case(b"/maxmemory:") {
            let limit_value = parse_leading_int(&limit_text[11..]);
            if limit_value < 0 {
                return Err(WrapperFailure::ThrownError(
                    native_context.create_argument_error(
                        "ValueError",
                        2,
                        "mode",
                        "must be greater than or equal to 0",
                    ),
                ));
            }
        }
        let memory_mode = MemoryMode::parse_mode(mode_bytes);
        return Ok(PhpStream::create_stream(
            StreamBackend::MemoryBuffer(MemoryBuffer {
                content_bytes: Vec::new(),
                byte_position: 0,
                memory_mode,
            }),
            php_shape("TEMP", memory_mode.get_mode_text()),
        ));
    }
    match lower_name.as_slice() {
        b"memory" => {
            let memory_mode = MemoryMode::parse_mode(mode_bytes);
            Ok(PhpStream::create_stream(
                StreamBackend::MemoryBuffer(MemoryBuffer {
                    content_bytes: Vec::new(),
                    byte_position: 0,
                    memory_mode,
                }),
                php_shape("MEMORY", memory_mode.get_mode_text()),
            ))
        }
        b"output" => Ok(PhpStream::create_stream(
            StreamBackend::ScriptOutput,
            php_shape("Output", b"wb"),
        )),
        b"input" => Ok(PhpStream::create_stream(
            StreamBackend::RequestInput(MemoryBuffer {
                content_bytes: Vec::new(),
                byte_position: 0,
                memory_mode: MemoryMode::ReadOnly,
            }),
            php_shape("Input", b"rb"),
        )),
        b"stdin" => Ok(PhpStream::create_stream(
            StreamBackend::StandardInput(StandardInput {
                is_seekable: is_descriptor_seekable(0),
            }),
            php_shape("STDIO", mode_bytes),
        )),
        b"stdout" => Ok(PhpStream::create_stream(
            StreamBackend::StandardOutput,
            php_shape("STDIO", mode_bytes),
        )),
        b"stderr" => Ok(PhpStream::create_stream(
            StreamBackend::StandardError,
            php_shape("STDIO", mode_bytes),
        )),
        _ if lower_name.starts_with(b"fd/") => Err(WrapperFailure::DisplayedMessage(
            "php://fd/ streams are not supported".to_string(),
        )),
        _ if lower_name.starts_with(b"filter/") => Err(WrapperFailure::DisplayedMessage(
            "php://filter streams are not supported yet".to_string(),
        )),
        _ => {
            native_context.report_warning("Invalid php:// URL specified");
            Err(WrapperFailure::OperationFailure)
        }
    }
}

/// php-src's RFC 2397 wrapper (`data:text/plain;base64,SGk=`): a temp
/// stream holding the decoded bytes, read-only for "r" and "rb", with the
/// media type and parameters in its meta data.
fn open_data_url(path_bytes: &[u8], mode_bytes: &[u8]) -> Result<PhpStream, WrapperFailure> {
    let make_failure = |reason_text: &str| {
        Err(WrapperFailure::DisplayedMessage(format!(
            "rfc2397: {reason_text}"
        )))
    };
    let mut data_part = &path_bytes[5..];
    if data_part.starts_with(b"//") {
        data_part = &data_part[2..];
    }
    let Some(comma_index) = data_part.iter().position(|byte_value| *byte_value == b',') else {
        return make_failure("no comma in URL");
    };
    let mut meta_array = PhpArray::create_empty();
    let mut is_base64 = false;
    if comma_index > 0 {
        let mut header_part = &data_part[..comma_index];
        let semicolon_index = header_part
            .iter()
            .position(|byte_value| *byte_value == b';');
        let slash_index = header_part
            .iter()
            .position(|byte_value| *byte_value == b'/');
        match (semicolon_index, slash_index) {
            (None, None) => return make_failure("illegal media type"),
            (None, Some(_)) => {
                set_meta_entry(&mut meta_array, b"mediatype", header_part);
                header_part = &[];
            }
            (Some(semicolon_index), Some(slash_index)) if slash_index < semicolon_index => {
                set_meta_entry(
                    &mut meta_array,
                    b"mediatype",
                    &header_part[..semicolon_index],
                );
                header_part = &header_part[semicolon_index..];
            }
            _ if header_part != b";base64" => return make_failure("illegal media type"),
            _ => {}
        }
        while let Some(parameter_part) = header_part.strip_prefix(b";") {
            let equals_index = parameter_part
                .iter()
                .position(|byte_value| *byte_value == b'=');
            let next_index = parameter_part
                .iter()
                .position(|byte_value| *byte_value == b';');
            match equals_index {
                Some(equals_index)
                    if next_index.is_none_or(|next_index| equals_index < next_index) =>
                {
                    let value_end = next_index.unwrap_or(parameter_part.len());
                    let parameter_name = &parameter_part[..equals_index];
                    if parameter_name != b"mediatype" {
                        set_meta_entry(
                            &mut meta_array,
                            parameter_name,
                            &parameter_part[equals_index + 1..value_end],
                        );
                    }
                    header_part = &parameter_part[value_end..];
                }
                _ => {
                    if !parameter_part.starts_with(b"base64") {
                        return make_failure("illegal parameter");
                    }
                    is_base64 = true;
                    header_part = &parameter_part[6..];
                    break;
                }
            }
        }
        if !header_part.is_empty() {
            return make_failure("illegal URL");
        }
    }
    meta_array.set_value(
        nphp_runtime::ArrayKey::String(PhpString::from("base64")),
        PhpValue::Bool(is_base64),
    );
    let payload_part = &data_part[comma_index + 1..];
    let content_bytes = if is_base64 {
        match decode_base64(payload_part) {
            Some(content_bytes) => content_bytes,
            None => return make_failure("unable to decode"),
        }
    } else {
        decode_url_bytes(payload_part)
    };
    let is_read_only = mode_bytes.first() == Some(&b'r') && mode_bytes.get(1) != Some(&b'+');
    let php_stream = PhpStream::create_stream(
        StreamBackend::MemoryBuffer(MemoryBuffer {
            content_bytes,
            byte_position: 0,
            memory_mode: if is_read_only {
                MemoryMode::ReadOnly
            } else {
                MemoryMode::ReadWrite
            },
        }),
        StreamShape {
            mode_text: mode_bytes.to_vec(),
            wrapper_type: Some("RFC2397"),
            stream_type: "RFC2397",
            uri_text: None,
        },
    );
    php_stream.stream_state.borrow_mut().own_meta = Some(meta_array);
    Ok(php_stream)
}

fn set_meta_entry(meta_array: &mut PhpArray, entry_name: &[u8], entry_value: &[u8]) {
    meta_array.set_value(
        nphp_runtime::ArrayKey::String(PhpString::from(entry_name)),
        PhpValue::String(PhpString::from(entry_value)),
    );
}

fn decode_base64(encoded_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoded_bytes = Vec::new();
    let mut bit_buffer = 0u32;
    let mut bit_count = 0;
    for byte_value in encoded_bytes {
        let digit_value = match byte_value {
            b'A'..=b'Z' => byte_value - b'A',
            b'a'..=b'z' => byte_value - b'a' + 26,
            b'0'..=b'9' => byte_value - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bit_buffer = (bit_buffer << 6) | u32::from(digit_value);
        bit_count += 6;
        if bit_count >= 8 {
            bit_count -= 8;
            decoded_bytes.push((bit_buffer >> bit_count) as u8);
        }
    }
    Some(decoded_bytes)
}

fn decode_url_bytes(encoded_bytes: &[u8]) -> Vec<u8> {
    let mut decoded_bytes = Vec::with_capacity(encoded_bytes.len());
    let mut byte_index = 0;
    while byte_index < encoded_bytes.len() {
        if encoded_bytes[byte_index] == b'%'
            && byte_index + 2 < encoded_bytes.len()
            && let (Some(high_digit), Some(low_digit)) = (
                (encoded_bytes[byte_index + 1] as char).to_digit(16),
                (encoded_bytes[byte_index + 2] as char).to_digit(16),
            )
        {
            decoded_bytes.push((high_digit * 16 + low_digit) as u8);
            byte_index += 3;
            continue;
        }
        decoded_bytes.push(encoded_bytes[byte_index]);
        byte_index += 1;
    }
    decoded_bytes
}

/// `strtol()`'s value of a leading integer (0 when there is none).
fn parse_leading_int(text_bytes: &[u8]) -> i64 {
    let mut byte_index = 0;
    let is_negative = matches!(text_bytes.first(), Some(b'-'));
    if matches!(text_bytes.first(), Some(b'-' | b'+')) {
        byte_index = 1;
    }
    let mut int_value: i64 = 0;
    while let Some(digit_byte) = text_bytes
        .get(byte_index)
        .filter(|byte_value| byte_value.is_ascii_digit())
    {
        int_value = int_value
            .saturating_mul(10)
            .saturating_add(i64::from(digit_byte - b'0'));
        byte_index += 1;
    }
    if is_negative { -int_value } else { int_value }
}

fn find_subslice(haystack_bytes: &[u8], needle_bytes: &[u8]) -> Option<usize> {
    if needle_bytes.is_empty() {
        return None;
    }
    haystack_bytes
        .windows(needle_bytes.len())
        .position(|window_bytes| window_bytes == needle_bytes)
}

fn report_read_failure(
    requested_count: usize,
    io_error: &io::Error,
    notice_items: &mut Vec<StreamNotice>,
) {
    notice_items.push(StreamNotice {
        diagnostic_level: DiagnosticLevel::Notice,
        notice_text: format!(
            "Read of {requested_count} bytes failed with errno={} {}",
            io_error.raw_os_error().unwrap_or(0),
            describe_io_error(io_error)
        ),
    });
}

fn truncate_descriptor(file_descriptor: i32, new_size: u64) -> bool {
    let Ok(new_size) = libc::off_t::try_from(new_size) else {
        return false;
    };
    // SAFETY: ftruncate only works on the descriptor.
    unsafe { libc::ftruncate(file_descriptor, new_size) == 0 }
}

/// php-src's `detect_is_seekable()`: pipes and terminals aren't.
fn is_descriptor_seekable(file_descriptor: i32) -> bool {
    // SAFETY: fstat fills the zeroed struct for the descriptor.
    let mut file_status: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    if unsafe { libc::fstat(file_descriptor, &mut file_status) } != 0 {
        return false;
    }
    let file_type = file_status.st_mode & libc::S_IFMT;
    file_type != libc::S_IFIFO && file_type != libc::S_IFCHR && file_type != libc::S_IFSOCK
}

fn read_descriptor_metadata(file_descriptor: i32) -> Option<FileMetadata> {
    // SAFETY: fstat fills the zeroed struct for the descriptor.
    let mut file_status: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    if unsafe { libc::fstat(file_descriptor, &mut file_status) } != 0 {
        return None;
    }
    let file_kind = match file_status.st_mode & libc::S_IFMT {
        libc::S_IFREG => crate::FileKind::PlainFile,
        libc::S_IFDIR => crate::FileKind::DirectoryNode,
        libc::S_IFLNK => crate::FileKind::SymbolicLink,
        libc::S_IFIFO => crate::FileKind::NamedPipe,
        libc::S_IFCHR => crate::FileKind::CharDevice,
        libc::S_IFBLK => crate::FileKind::BlockDevice,
        libc::S_IFSOCK => crate::FileKind::UnixSocket,
        _ => crate::FileKind::UnknownKind,
    };
    Some(FileMetadata {
        file_kind,
        file_mode: file_status.st_mode,
        file_size: file_status.st_size as u64,
        device_id: file_status.st_dev,
        inode_number: file_status.st_ino,
        link_count: file_status.st_nlink,
        user_id: file_status.st_uid,
        group_id: file_status.st_gid,
        special_device_id: file_status.st_rdev,
        access_time: file_status.st_atime,
        modify_time: file_status.st_mtime,
        change_time: file_status.st_ctime,
        block_size: file_status.st_blksize as u64,
        block_count: file_status.st_blocks as u64,
    })
}
