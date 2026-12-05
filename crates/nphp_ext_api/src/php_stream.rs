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
//! - a directory listing (`opendir()`);
//! - an extension's stream ([`NativeStreamBackend`]), which its wrapper
//!   ([`NativeWrapperEntry`], zlib's `compress.zlib://`) opens.
//!
//! Plain files read through an 8 KB buffer, as in php-src, which decides
//! when `feof()` turns true: only after a read found nothing more. Memory
//! streams read directly.
//!
//! A stream's warnings are collected while it is borrowed and reported
//! after: an error handler may run user code that uses the same stream.
//!
//! A stream may have read and write filters (`stream_filter`): reads fill
//! the buffer through the read chain, writes go through the write chain.

use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nphp_runtime::php_resource::WeakResourceHandle;
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue, ResourceHandle};

use crate::file_access::{FileAccess, FileLockKind, FileMetadata, FileOpenOption, OpenFile};
use crate::{DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError};

mod pipe_stream;
pub mod socket_crypto;
pub mod socket_transport;
mod stream_filter;
mod user_wrapper;

pub use pipe_stream::{
    close_pipe_stream, collect_popen_descriptors, convert_wait_status, create_crypto_socket_stream,
    create_pipe_stream, create_socket_stream,
};
use socket_crypto::NativeTransportEntry;
pub use stream_filter::{
    BRIGADE_RESOURCE_TYPE, BUCKET_RESOURCE_TYPE, BucketBrigade, FILTER_CHAIN_ALL,
    FILTER_CHAIN_READ, FILTER_CHAIN_WRITE, FILTER_FATAL_ERROR, FILTER_FEED_ME,
    FILTER_FLAG_FLUSH_CLOSE, FILTER_FLAG_FLUSH_INC, FILTER_FLAG_NORMAL, FILTER_PASS_ON,
    FILTER_RESOURCE_TYPE, FilterBucket, FilterRegistry, NativeFilter, NativeFilterEntry,
    NativeFilterMaker, StreamFilter, create_stream_filter, read_filter_registry,
};
pub use user_wrapper::UserWrapperClass;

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
    /// The `crypto` entry of a socket whose crypto is on.
    pub crypto_meta: Option<PhpArray>,
    pub is_timed_out: bool,
    pub is_blocked: bool,
    pub is_eof: bool,
    /// A user stream's wrapper object (php-src's `wrapperdata`).
    pub wrapper_data: Option<PhpValue>,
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
    /// Opened for `include` (php-src's `STREAM_OPEN_FOR_INCLUDE`).
    pub is_for_include: bool,
    /// Only the response headers are wanted (php-src's
    /// `STREAM_ONLY_GET_HEADERS`, `get_headers()`).
    pub is_header_only: bool,
}

/// What a "stream-context" resource holds (`stream_context_create()`).
#[derive(Default)]
pub struct StreamContext {
    /// The options: wrapper name => option name => value.
    pub option_array: RefCell<PhpArray>,
    /// The `notification` parameter (a callable), when set.
    pub notification_value: RefCell<Option<PhpValue>>,
    /// php-src's `notifier->progress`, `progress_max` and whether its
    /// mask has `PHP_STREAM_NOTIFIER_PROGRESS` (set once a URL wrapper
    /// started counting).
    notifier_progress: std::cell::Cell<(i64, i64, bool)>,
}

impl StreamContext {
    /// php-src's `php_stream_context_get_option()`: the option's value
    /// (references resolved), `None` when it isn't set.
    pub fn find_option(&self, wrapper_name: &[u8], option_name: &[u8]) -> Option<PhpValue> {
        let option_array = self.option_array.borrow();
        let wrapper_value = option_array
            .get_value(&ArrayKey::String(PhpString::from(wrapper_name)))?
            .resolve_reference();
        let PhpValue::Array(wrapper_options) = wrapper_value else {
            return None;
        };
        wrapper_options
            .get_value(&ArrayKey::String(PhpString::from(option_name)))
            .map(PhpValue::resolve_reference)
    }

    /// php-src's `php_stream_context_set_option()`.
    pub fn set_option(&self, wrapper_name: &[u8], option_name: &[u8], option_value: PhpValue) {
        let mut option_array = self.option_array.borrow_mut();
        let wrapper_key = ArrayKey::String(PhpString::from(wrapper_name));
        let mut wrapper_options = match option_array.get_value(&wrapper_key) {
            Some(wrapper_value) => match wrapper_value.resolve_reference() {
                PhpValue::Array(wrapper_options) => wrapper_options,
                _ => PhpArray::create_empty(),
            },
            None => PhpArray::create_empty(),
        };
        wrapper_options.set_value(ArrayKey::String(PhpString::from(option_name)), option_value);
        option_array.set_value(wrapper_key, PhpValue::Array(wrapper_options));
    }

    /// php-src's `php_stream_context_unset_option()`.
    pub fn remove_option(&self, wrapper_name: &[u8], option_name: &[u8]) {
        let mut option_array = self.option_array.borrow_mut();
        let wrapper_key = ArrayKey::String(PhpString::from(wrapper_name));
        if let Some(PhpValue::Array(mut wrapper_options)) = option_array
            .get_value(&wrapper_key)
            .map(PhpValue::resolve_reference)
        {
            wrapper_options.remove_value(&ArrayKey::String(PhpString::from(option_name)));
            option_array.set_value(wrapper_key, PhpValue::Array(wrapper_options));
        }
    }
}

/// The option of a stream context resource (see
/// [`StreamContext::find_option`]).
pub fn find_context_option(
    stream_context: Option<&ResourceHandle>,
    wrapper_name: &[u8],
    option_name: &[u8],
) -> Option<PhpValue> {
    stream_context?
        .get_payload::<StreamContext>()?
        .find_option(wrapper_name, option_name)
}

/// A stream an extension's wrapper opened (php-src's `php_stream_ops`).
/// It may report its own warnings and notices.
pub trait NativeStreamBackend {
    /// `ops->read`: how many bytes it read into `read_buffer`, `None` for
    /// -1; and whether the end is reached (php-src's `stream->eof`).
    fn read_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
    ) -> (Option<usize>, bool);

    /// `ops->write`: how many bytes it took, `None` for -1.
    fn write_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
    ) -> Option<usize>;

    /// `ops->seek` (`SEEK_SET`, `SEEK_CUR` or `SEEK_END`): the new
    /// position, `None` for -1.
    fn seek_native(
        &mut self,
        native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64>;

    /// `ops->flush`: whether it flushed (php-src's 0).
    fn flush_native(&mut self, native_context: &mut dyn NativeContext) -> bool;

    /// `ops->close`: frees what the stream holds.
    fn close_native(&mut self, native_context: &mut dyn NativeContext);

    /// `flock()` through `ops->set_option(PHP_STREAM_OPTION_LOCKING)`
    /// (`None` asks whether it can lock): `None` when the stream can't.
    fn lock_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        _lock_request: Option<(FileLockKind, bool)>,
    ) -> Option<io::Result<()>> {
        None
    }

    /// Whether the stream has `ops->seek` (a zip entry that libzip can't
    /// seek in has none): without it, `fseek()` only moves forward by
    /// reading, as php-src does.
    fn can_seek_native(&self) -> bool {
        true
    }

    /// `fstat()` through `ops->stat`: `None` when the stream has none or
    /// it failed.
    fn stat_native(&mut self, _native_context: &mut dyn NativeContext) -> Option<FileMetadata> {
        None
    }
}

/// A stream an extension's wrapper opened, and how it looks.
pub struct NativeStreamOpening {
    pub stream_backend: Box<dyn NativeStreamBackend>,
    /// `stream_get_meta_data()`'s `stream_type` (php-src's `ops->label`).
    pub stream_type: &'static str,
    /// php-src's `PHP_STREAM_FLAG_NO_BUFFER`: reads go straight to the
    /// stream.
    pub is_unbuffered: bool,
    /// The path the stream is known by (php-src's `opened_path`): the
    /// name `include` gives the file (`__FILE__`, `include_once`).
    pub opened_path: Option<Vec<u8>>,
}

/// A wrapper's `dir_opener`: the names a listing gives, `None` when it
/// fails.
pub type NativeDirectoryOpener =
    fn(&mut dyn NativeContext, &[u8], Option<ResourceHandle>) -> Option<Vec<Vec<u8>>>;

/// A wrapper's `rename(from, to, options)`.
pub type NativePathRenamer =
    fn(&mut dyn NativeContext, &[u8], &[u8], i64, Option<ResourceHandle>) -> bool;

/// A wrapper's `stream_mkdir(path, mode, options)`.
pub type NativeDirectoryMaker =
    fn(&mut dyn NativeContext, &[u8], u32, i64, Option<ResourceHandle>) -> bool;

/// The path operations of an extension's wrapper (php-src's
/// `wops->url_stat`, `dir_opener`, `unlink`, `rename`, `stream_mkdir` and
/// `stream_rmdir`). Each gets the whole path and the request's context;
/// `options` holds php-src's flags (`REPORT_ERRORS` is 8,
/// `PHP_STREAM_MKDIR_RECURSIVE` 1, `PHP_STREAM_URL_STAT_LINK` 1 and
/// `_QUIET` 2). An operation reports its own warnings, or logs them with
/// [`log_wrapper_error`] where php-src logs them.
pub struct NativePathOperations {
    /// `url_stat`: the file's status, `None` when it fails.
    pub stat_url: fn(&mut dyn NativeContext, &[u8], i64) -> Option<FileMetadata>,
    /// `dir_opener`: the names a directory listing gives, in order;
    /// `None` when it fails (after logging why).
    pub open_directory: NativeDirectoryOpener,
    /// `unlink(path, options)`.
    pub unlink_url: fn(&mut dyn NativeContext, &[u8], i64, Option<ResourceHandle>) -> bool,
    /// `rename(from, to, options)`.
    pub rename_url: NativePathRenamer,
    /// `stream_mkdir(path, mode, options)`.
    pub make_directory: NativeDirectoryMaker,
    /// `stream_rmdir(path, options)`.
    pub remove_directory: fn(&mut dyn NativeContext, &[u8], i64, Option<ResourceHandle>) -> bool,
    /// `stream_get_meta_data()`'s `stream_type` of a directory stream
    /// (php-src's directory `ops->label`).
    pub directory_stream_type: &'static str,
}

/// php-src's `wops->stream_opener` of an extension's wrapper: gets the
/// whole path (`compress.zlib://x.gz`), the mode, and how to open (with
/// `report_errors` when it should warn itself); `Ok(None)` when it failed.
pub type NativeWrapperOpener = fn(
    &mut dyn NativeContext,
    &[u8],
    &[u8],
    StreamOpenFlag,
    Option<ResourceHandle>,
) -> Result<Option<NativeStreamOpening>, NativeError>;

/// A protocol an extension registers (php-src's
/// `php_register_url_stream_wrapper()`).
pub struct NativeWrapperEntry {
    pub protocol_name: &'static str,
    /// `stream_get_meta_data()`'s `wrapper_type` (php-src's
    /// `wops->label`).
    pub wrapper_label: &'static str,
    pub open_stream: NativeWrapperOpener,
    /// The path operations, `None` for a wrapper that only opens streams
    /// (`compress.zlib://`: the file functions refuse its paths).
    pub path_operations: Option<&'static NativePathOperations>,
    /// php-src's `is_url`: `allow_url_fopen` and `allow_url_include`
    /// decide whether it may open (`http://`, `ftp://`).
    pub is_url: bool,
    /// Opens a stream of the core's own kind (a socket stream, for
    /// `http://`) in place of `open_stream`'s backend.
    pub make_stream: Option<NativeStreamMaker>,
}

/// A wrapper's `stream_opener` that makes a whole stream resource itself
/// (the `http://` wrapper's socket): gets what [`NativeWrapperOpener`]
/// gets; `Ok(None)` when it failed (after logging why with
/// [`log_wrapper_error`]).
pub type NativeStreamMaker = fn(
    &mut dyn NativeContext,
    &[u8],
    &[u8],
    StreamOpenFlag,
    Option<ResourceHandle>,
) -> Result<Option<ResourceHandle>, NativeError>;

/// A wrapper's `stream_opener` for wrappers whose streams
/// [`NativeWrapperEntry::make_stream`] makes: never called.
pub fn open_no_backend(
    _native_context: &mut dyn NativeContext,
    _path_bytes: &[u8],
    _mode_bytes: &[u8],
    _open_flag: StreamOpenFlag,
    _stream_context: Option<ResourceHandle>,
) -> Result<Option<NativeStreamOpening>, NativeError> {
    Ok(None)
}

/// The streams' state in one request.
#[derive(Default)]
pub struct StreamRegistry {
    /// The extensions' wrappers, in the order they were loaded:
    /// `stream_get_wrappers()` lists them first.
    native_wrapper_items: Vec<(Vec<u8>, WrapperKind)>,
    /// The default context (`FG(default_context)`), made on first use.
    pub default_context: Option<ResourceHandle>,
    /// The directory `opendir()` opened last (`DIRG(default_dir)`).
    pub default_directory: Option<ResourceHandle>,
    /// The wrappers by protocol, in the order `stream_get_wrappers()`
    /// lists them (php-src's `FG(stream_wrappers)`); `None` while they are
    /// the built-in ones.
    wrapper_items: Option<Vec<(Vec<u8>, WrapperKind)>>,
    /// The path a user wrapper is opening (php-src's
    /// `FG(user_stream_current_filename)`).
    user_open_path: Option<Vec<u8>>,
    /// The last `stat()` and `lstat()` of a wrapper path (php-src's
    /// `BG(CurrentStatFile)` and `BG(CurrentLStatFile)`).
    stat_cache: Option<(Vec<u8>, FileMetadata)>,
    link_stat_cache: Option<(Vec<u8>, FileMetadata)>,
    /// The filters `stream_filter_register()` added.
    filter_registry: FilterRegistry,
    /// The errors an extension's wrapper logged while opening (php-src's
    /// `FG(wrapper_errors)`), shown in the open's warning.
    logged_error_items: Vec<String>,
    /// The transports the extensions registered (php-src's
    /// `xport_hash` past the core's own).
    transport_items: Vec<&'static NativeTransportEntry>,
    /// The headers of the last HTTP response (php-src's
    /// `BG(last_http_headers)`): `http_get_last_response_headers()`.
    pub last_http_headers: Option<PhpArray>,
}

impl StreamRegistry {
    /// The wrappers, the built-in ones until a change.
    fn read_wrapper_items(&mut self) -> &mut Vec<(Vec<u8>, WrapperKind)> {
        let native_wrapper_items = &self.native_wrapper_items;
        // php-src's core registers `http` and `ftp` after its own
        // wrappers (`php`, `file`, `data`); the other extensions' come
        // first.
        let is_core_url =
            |wrapper_name: &Vec<u8>| matches!(wrapper_name.as_slice(), b"http" | b"ftp");
        self.wrapper_items.get_or_insert_with(|| {
            native_wrapper_items
                .iter()
                .filter(|(wrapper_name, _)| !is_core_url(wrapper_name))
                .cloned()
                .chain(create_builtin_wrapper_items())
                .chain(
                    native_wrapper_items
                        .iter()
                        .filter(|(wrapper_name, _)| is_core_url(wrapper_name))
                        .cloned(),
                )
                .collect()
        })
    }

    /// The wrapper of a protocol: the exact name, then in lowercase.
    fn find_wrapper_kind(&mut self, protocol_name: &[u8]) -> Option<WrapperKind> {
        let wrapper_items = self.read_wrapper_items();
        let find_named = |wanted_name: &[u8]| {
            wrapper_items
                .iter()
                .find(|(wrapper_name, _)| wrapper_name.as_slice() == wanted_name)
                .map(|(_, wrapper_kind)| wrapper_kind.clone())
        };
        find_named(protocol_name).or_else(|| find_named(&protocol_name.to_ascii_lowercase()))
    }
}

/// php-src's wrappers that nphp has, as the command line registers them.
/// Registers an extension's wrappers and filters, when the engine loads
/// it (php-src's extensions do it in `MINIT`).
pub fn register_extension_streams(
    extension_state: &mut crate::ExtensionStateMap,
    wrapper_entry_items: &'static [NativeWrapperEntry],
    filter_entry_items: &'static [NativeFilterEntry],
    transport_entry_items: &'static [NativeTransportEntry],
) {
    let stream_registry = extension_state.get_state::<StreamRegistry>();
    socket_transport::register_transport_items(stream_registry, transport_entry_items);
    for wrapper_entry in wrapper_entry_items {
        stream_registry.native_wrapper_items.push((
            wrapper_entry.protocol_name.as_bytes().to_vec(),
            WrapperKind::NativeWrapper(wrapper_entry),
        ));
    }
    stream_registry.wrapper_items = None;
    for filter_entry in filter_entry_items {
        stream_registry
            .filter_registry
            .register_native_filter(filter_entry);
    }
}

fn create_builtin_wrapper_items() -> Vec<(Vec<u8>, WrapperKind)> {
    vec![
        (b"php".to_vec(), WrapperKind::PhpWrapper),
        (b"file".to_vec(), WrapperKind::PlainFiles),
        (b"data".to_vec(), WrapperKind::DataWrapper),
    ]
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
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.read_buffered(native_context, max_length, notice_items)
            },
        )
    }

    /// `fgets()`: a line with its `\n`, of at most `max_length` bytes;
    /// `None` at the end.
    pub fn read_line(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: Option<usize>,
    ) -> Option<Vec<u8>> {
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.read_line(native_context, max_length, notice_items)
            },
        )
    }

    /// `stream_get_line()`: up to the delimiter (not included), or
    /// `max_length` bytes; `None` at the end.
    pub fn read_record(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: usize,
        delimiter_bytes: &[u8],
    ) -> Option<Vec<u8>> {
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.read_record(native_context, max_length, delimiter_bytes, notice_items)
            },
        )
    }

    /// Everything left, or at most `max_length` bytes
    /// (`stream_get_contents()`, php-src's `_php_stream_copy_to_mem()`).
    pub fn read_remaining(
        &self,
        native_context: &mut dyn NativeContext,
        max_length: Option<usize>,
    ) -> Vec<u8> {
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                let mut content_bytes = Vec::new();
                loop {
                    let wanted_length = match max_length {
                        Some(max_length) if content_bytes.len() >= max_length => break,
                        Some(max_length) => (max_length - content_bytes.len()).min(CHUNK_SIZE),
                        None => CHUNK_SIZE,
                    };
                    // php-src reads until a read gives nothing, past the
                    // end-of-file flag.
                    match stream_state.read_buffered(native_context, wanted_length, notice_items) {
                        Some(chunk_bytes) if !chunk_bytes.is_empty() => {
                            content_bytes.extend_from_slice(&chunk_bytes)
                        }
                        _ => break,
                    }
                }
                content_bytes
            },
        )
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
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.write_buffered(native_context, written_bytes, notice_items)
            },
        )
    }

    /// `fseek()`: whether it moved (php-src's 0 or -1).
    pub fn seek_position(
        &self,
        native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> bool {
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.seek_stream(native_context, seek_offset, seek_whence, notice_items)
            },
        )
    }

    /// `ftell()`: the position the script has reached; -1 when the stream
    /// can't seek.
    pub fn get_position(&self) -> i64 {
        self.stream_state.borrow().stream_position
    }

    /// `feof()` (php-src's `_php_stream_eof()`): a user stream is asked
    /// (`stream_eof()`) while it isn't at its end yet.
    pub fn is_at_end(&self, native_context: &mut dyn NativeContext) -> bool {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            if stream_state.get_buffered_count() > 0 {
                return false;
            }
            if !stream_state.is_eof
                && let StreamBackend::UserStream(user_stream) = &stream_state.stream_backend
                && !user_wrapper::check_user_liveness(native_context, user_stream)
            {
                stream_state.is_eof = true;
            }
            let is_blocking = stream_state.is_blocking;
            if !stream_state.is_eof
                && let StreamBackend::DescriptorPipe(descriptor_pipe) =
                    &mut stream_state.stream_backend
                && !descriptor_pipe.check_socket_liveness(is_blocking)
            {
                stream_state.is_eof = true;
            }
            stream_state.is_eof
        })
    }

    /// `fflush()`: false for a stream that can't flush (`php://input`, a
    /// user stream whose `stream_flush()` says so).
    pub fn flush_stream(&self, native_context: &mut dyn NativeContext) -> bool {
        self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.flush_state(native_context, false, notice_items)
            },
        )
    }

    /// Whether `ftruncate()` works on the stream.
    pub fn can_truncate(&self, native_context: &mut dyn NativeContext) -> bool {
        self.run_with_state(
            native_context,
            |stream_state, native_context, _| match &stream_state.stream_backend {
                StreamBackend::PlainFile(_)
                | StreamBackend::MemoryBuffer(_)
                | StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError
                | StreamBackend::DescriptorPipe(_) => true,
                StreamBackend::UserStream(user_stream) => {
                    user_wrapper::has_user_method(native_context, user_stream, "stream_truncate")
                }
                _ => false,
            },
        )
    }

    /// `ftruncate()`: whether the size changed.
    pub fn truncate_stream(&self, native_context: &mut dyn NativeContext, new_size: u64) -> bool {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::PlainFile(plain_file) => {
                    plain_file.open_file.truncate_file(new_size).is_ok()
                }
                StreamBackend::MemoryBuffer(memory_buffer) => {
                    memory_buffer.truncate_memory(new_size)
                }
                StreamBackend::StandardInput(_) => truncate_descriptor(0, new_size),
                StreamBackend::StandardOutput => truncate_descriptor(1, new_size),
                StreamBackend::StandardError => truncate_descriptor(2, new_size),
                StreamBackend::DescriptorPipe(descriptor_pipe) => {
                    truncate_descriptor(descriptor_pipe.file_descriptor, new_size)
                }
                StreamBackend::UserStream(user_stream) => {
                    user_wrapper::truncate_user_stream(native_context, user_stream, new_size)
                }
                _ => false,
            }
        })
    }

    /// `fstat()`: `None` for a stream that has no status.
    pub fn read_metadata(&self, native_context: &mut dyn NativeContext) -> Option<FileMetadata> {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::PlainFile(plain_file) => {
                    plain_file.open_file.read_open_metadata().ok()
                }
                StreamBackend::MemoryBuffer(memory_buffer) => {
                    Some(memory_buffer.read_memory_stat())
                }
                StreamBackend::StandardInput(_) => read_descriptor_metadata(0),
                StreamBackend::StandardOutput => read_descriptor_metadata(1),
                StreamBackend::StandardError => read_descriptor_metadata(2),
                StreamBackend::DescriptorPipe(descriptor_pipe) => {
                    read_descriptor_metadata(descriptor_pipe.file_descriptor)
                }
                StreamBackend::UserStream(user_stream) => {
                    user_wrapper::stat_user_stream(native_context, user_stream)
                }
                StreamBackend::NativeStream(native_backend) => {
                    native_backend.stat_native(native_context)
                }
                _ => None,
            }
        })
    }

    /// `flock()`: `Err` with the reason when it failed, or `None` when the
    /// stream can't be locked.
    pub fn lock_stream(
        &self,
        native_context: &mut dyn NativeContext,
        lock_kind: FileLockKind,
        is_nonblocking: bool,
    ) -> Option<io::Result<()>> {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::PlainFile(plain_file) => {
                    Some(plain_file.open_file.lock_file(lock_kind, is_nonblocking))
                }
                StreamBackend::UserStream(user_stream) => user_wrapper::lock_user_stream(
                    native_context,
                    user_stream,
                    Some((lock_kind, is_nonblocking)),
                ),
                StreamBackend::NativeStream(native_backend) => {
                    native_backend.lock_native(native_context, Some((lock_kind, is_nonblocking)))
                }
                _ => None,
            }
        })
    }

    /// Whether `flock()` works on the stream (`stream_supports_lock()`).
    pub fn can_lock(&self, native_context: &mut dyn NativeContext) -> bool {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::PlainFile(_) => true,
                StreamBackend::UserStream(user_stream) => matches!(
                    user_wrapper::lock_user_stream(native_context, user_stream, None),
                    Some(Ok(()))
                ),
                StreamBackend::NativeStream(native_backend) => matches!(
                    native_backend.lock_native(native_context, None),
                    Some(Ok(()))
                ),
                _ => false,
            }
        })
    }

    /// `fsync()` / `fdatasync()`: `None` when the stream can't sync.
    pub fn sync_stream(
        &self,
        native_context: &mut dyn NativeContext,
        is_data_only: bool,
    ) -> Option<bool> {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::PlainFile(plain_file) => {
                    Some(plain_file.open_file.sync_file(is_data_only).is_ok())
                }
                StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError => Some(true),
                StreamBackend::DescriptorPipe(descriptor_pipe) => {
                    // SAFETY: fsync and fdatasync only work on the descriptor.
                    Some(unsafe {
                        if is_data_only {
                            libc::fdatasync(descriptor_pipe.file_descriptor) == 0
                        } else {
                            libc::fsync(descriptor_pipe.file_descriptor) == 0
                        }
                    })
                }
                // php-src syncs a user stream with `stream_flush()`.
                StreamBackend::UserStream(user_stream) => {
                    Some(user_wrapper::flush_user_stream(native_context, user_stream))
                }
                _ => None,
            }
        })
    }

    /// php-src's `php_stream_cast()` to a descriptor, with its warnings:
    /// the stream's descriptor (which stays the stream's), `None` when the
    /// stream has none. For select (`is_for_select`), the buffers stay as
    /// they are; otherwise the stream flushes and, when it seeks, moves the
    /// descriptor to where the script is, dropping what it read ahead.
    /// Bytes still read ahead after that are lost to whoever reads the
    /// descriptor, with a warning unless `is_internal` (php-src's
    /// `PHP_STREAM_CAST_INTERNAL`). A user stream's `stream_cast()` gives
    /// the stream to cast in its place.
    pub fn cast_to_descriptor(
        &self,
        native_context: &mut dyn NativeContext,
        is_for_select: bool,
        is_internal: bool,
    ) -> Option<i32> {
        if !is_for_select {
            self.run_with_state(
                native_context,
                |stream_state, native_context, notice_items| {
                    stream_state.flush_state(native_context, false, notice_items);
                    if stream_state.is_seekable() {
                        let stream_position = stream_state.stream_position;
                        stream_state.seek_backend(native_context, stream_position, SEEK_SET);
                        stream_state.read_buffer.clear();
                        stream_state.read_offset = 0;
                    }
                },
            );
        }
        if is_for_select {
            self.fill_pending_crypto(native_context);
        }
        let (has_filter_items, stream_type, user_object) = {
            let state_guard = self.stream_state.borrow();
            let user_object = match &state_guard.stream_backend {
                StreamBackend::UserStream(user_stream) => Some((
                    user_stream.wrapper_object.clone(),
                    user_stream.class_name.clone(),
                )),
                _ => None,
            };
            (
                state_guard.has_filter_items(),
                state_guard.stream_type,
                user_object,
            )
        };
        if has_filter_items {
            native_context.report_warning("Cannot cast a filtered stream on this system");
            return None;
        }
        let file_descriptor = match user_object {
            Some((wrapper_object, class_name)) => {
                self.cast_user_stream(native_context, wrapper_object, &class_name, is_for_select)
            }
            None => {
                let state_guard = self.stream_state.borrow();
                match &state_guard.stream_backend {
                    StreamBackend::PlainFile(plain_file) => {
                        plain_file.open_file.get_raw_descriptor()
                    }
                    StreamBackend::StandardInput(_) => Some(0),
                    StreamBackend::StandardOutput => Some(1),
                    StreamBackend::StandardError => Some(2),
                    // php-src's openssl cast refuses a plain descriptor
                    // while crypto is on (its bytes are encrypted).
                    StreamBackend::DescriptorPipe(descriptor_pipe)
                        if !is_for_select && descriptor_pipe.is_crypto_active() =>
                    {
                        None
                    }
                    StreamBackend::DescriptorPipe(descriptor_pipe) => {
                        Some(descriptor_pipe.file_descriptor)
                    }
                    _ => None,
                }
            }
        };
        let Some(file_descriptor) = file_descriptor else {
            native_context.report_warning(&format!(
                "Cannot represent a stream of type {stream_type} as a {}",
                if is_for_select {
                    "select()able descriptor"
                } else {
                    "File Descriptor"
                }
            ));
            return None;
        };
        let unread_count = self.count_unread_bytes();
        if unread_count > 0 && !is_internal {
            native_context.report_warning(&format!(
                "{unread_count} bytes of buffered data lost during stream conversion!"
            ));
        }
        Some(file_descriptor)
    }

    /// How many bytes the stream has read ahead and the script hasn't read
    /// yet (php-src's `writepos - readpos`).
    pub fn count_unread_bytes(&self) -> usize {
        self.stream_state.borrow().get_buffered_count()
    }

    /// `stream_isatty()`.
    pub fn is_terminal_stream(&self) -> bool {
        let state_guard = self.stream_state.borrow();
        let file_descriptor = match &state_guard.stream_backend {
            StreamBackend::PlainFile(plain_file) => return plain_file.open_file.is_terminal_file(),
            StreamBackend::StandardInput(_) => 0,
            StreamBackend::StandardOutput => 1,
            StreamBackend::StandardError => 2,
            StreamBackend::DescriptorPipe(descriptor_pipe) => descriptor_pipe.file_descriptor,
            _ => return false,
        };
        // SAFETY: isatty only inspects the descriptor.
        unsafe { libc::isatty(file_descriptor) == 1 }
    }

    /// `stream_is_local()`: false only for a user wrapper registered as a
    /// URL wrapper.
    pub fn is_local_stream(&self) -> bool {
        !matches!(
            &self.stream_state.borrow().stream_backend,
            StreamBackend::UserStream(user_stream) if user_stream.is_url_wrapper
        )
    }

    /// Whether `opendir()` opened it.
    pub fn is_directory_stream(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::DirectoryListing(_) | StreamBackend::UserDirectory(_)
        )
    }

    /// Whether `fclose()` must refuse it: a directory handle, or a stream
    /// a user wrapper's method is running on (php-src's
    /// `PHP_STREAM_FLAG_NO_FCLOSE`).
    pub fn is_fclose_refused(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::DirectoryListing(_)
                | StreamBackend::UserDirectory(_)
                | StreamBackend::BusyStream
        )
    }

    /// `readdir()`: the next name, `None` after the last.
    pub fn read_directory_entry(&self, native_context: &mut dyn NativeContext) -> Option<Vec<u8>> {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::DirectoryListing(directory_listing) => {
                    let entry_name = directory_listing
                        .name_items
                        .get(directory_listing.entry_index)?
                        .clone();
                    directory_listing.entry_index += 1;
                    Some(entry_name)
                }
                StreamBackend::UserDirectory(user_stream) => {
                    user_wrapper::read_user_directory(native_context, user_stream)
                }
                _ => None,
            }
        })
    }

    /// `rewinddir()`.
    pub fn rewind_directory(&self, native_context: &mut dyn NativeContext) {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::DirectoryListing(directory_listing) => {
                    directory_listing.entry_index = 0
                }
                StreamBackend::UserDirectory(user_stream) => {
                    user_wrapper::call_user_method(
                        native_context,
                        user_stream,
                        "dir_rewinddir",
                        Vec::new(),
                    );
                }
                _ => {}
            }
        })
    }

    /// `stream_set_blocking()`: php-src fails only when the option fails
    /// (`fcntl()`, or a user stream's `stream_set_option()`); a stream
    /// without the option counts as done.
    pub fn set_blocking(&self, native_context: &mut dyn NativeContext, is_blocking: bool) -> bool {
        self.run_with_state(
            native_context,
            |stream_state, native_context, _| match &stream_state.stream_backend {
                StreamBackend::PlainFile(_)
                | StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError => {
                    stream_state.is_blocking = is_blocking;
                    true
                }
                // php-src's stdio ops change the descriptor's
                // `O_NONBLOCK`, which the meta data's "blocked" reads.
                StreamBackend::DescriptorPipe(descriptor_pipe) => {
                    let is_changed = descriptor_pipe.set_descriptor_blocking(is_blocking);
                    if is_changed {
                        stream_state.is_blocking = is_blocking;
                    }
                    is_changed
                }
                StreamBackend::UserStream(user_stream) => user_wrapper::set_user_option(
                    native_context,
                    user_stream,
                    [user_wrapper::STREAM_OPTION_BLOCKING, i64::from(is_blocking)],
                    PhpValue::Null,
                ),
                _ => true,
            },
        )
    }

    /// `stream_set_read_buffer()` / `stream_set_write_buffer()` on a user
    /// stream: its `stream_set_option()` decides. `None` for other
    /// streams.
    pub fn set_user_buffering(
        &self,
        native_context: &mut dyn NativeContext,
        is_read_buffer: bool,
        buffer_size: i64,
    ) -> Option<bool> {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            let StreamBackend::UserStream(user_stream) = &stream_state.stream_backend else {
                return None;
            };
            let option_code = if is_read_buffer {
                user_wrapper::STREAM_OPTION_READ_BUFFER
            } else {
                user_wrapper::STREAM_OPTION_WRITE_BUFFER
            };
            // php-src's `PHP_STREAM_BUFFER_NONE` with `BUFSIZ`, or
            // `PHP_STREAM_BUFFER_FULL` with the size.
            let (buffer_mode, extra_size) = if buffer_size == 0 {
                (0, 8192)
            } else {
                (2, buffer_size)
            };
            Some(user_wrapper::set_user_option(
                native_context,
                user_stream,
                [option_code, buffer_mode],
                PhpValue::Int(extra_size),
            ))
        })
    }

    /// `stream_set_timeout()`: a socket's timeout (php-src's
    /// `PHP_STREAM_OPTION_READ_TIMEOUT`, which also clears `timed_out`;
    /// -1 seconds waits forever), or what a user stream's
    /// `stream_set_option()` says; `None` for other streams.
    pub fn set_user_timeout(
        &self,
        native_context: &mut dyn NativeContext,
        timeout_seconds: i64,
        timeout_microseconds: i64,
    ) -> Option<bool> {
        self.run_with_state(native_context, |stream_state, native_context, _| {
            match &mut stream_state.stream_backend {
                StreamBackend::DescriptorPipe(descriptor_pipe) => {
                    let socket_timeout = descriptor_pipe.socket_timeout.as_mut()?;
                    socket_timeout.timeout_duration =
                        make_socket_duration(timeout_seconds, timeout_microseconds);
                    socket_timeout.is_timed_out = false;
                    Some(true)
                }
                StreamBackend::UserStream(user_stream) => Some(user_wrapper::set_user_option(
                    native_context,
                    user_stream,
                    [user_wrapper::STREAM_OPTION_READ_TIMEOUT, timeout_seconds],
                    PhpValue::Int(timeout_microseconds),
                )),
                _ => None,
            }
        })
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
        let wrapper_data = match &state_guard.stream_backend {
            StreamBackend::UserStream(user_stream) | StreamBackend::UserDirectory(user_stream) => {
                Some(PhpValue::Object(user_stream.wrapper_object.clone()))
            }
            _ => None,
        };
        let is_timed_out = match &state_guard.stream_backend {
            StreamBackend::DescriptorPipe(descriptor_pipe) => descriptor_pipe
                .socket_timeout
                .as_ref()
                .is_some_and(|socket_timeout| socket_timeout.is_timed_out),
            _ => false,
        };
        let crypto_meta = match &state_guard.stream_backend {
            StreamBackend::DescriptorPipe(descriptor_pipe) => descriptor_pipe
                .crypto_layer
                .as_ref()
                .filter(|crypto_layer| crypto_layer.is_crypto_active())
                .and_then(|crypto_layer| crypto_layer.describe_crypto_meta()),
            _ => None,
        };
        let wrapper_data = wrapper_data.or_else(|| state_guard.wrapper_value.clone());
        StreamMetaData {
            crypto_meta,
            is_timed_out,
            is_blocked: state_guard.is_blocking,
            is_eof: state_guard.get_buffered_count() == 0 && state_guard.is_eof,
            wrapper_data,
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

    /// Makes a socket stream the stream a URL wrapper opened (the end of
    /// php-src's `php_stream_url_wrap_http_ex()`): its wrapper type, its
    /// `wrapperdata` (the response headers), the mode it was opened with,
    /// and position 0 where the body starts.
    pub fn adopt_wrapper_stream(
        &self,
        wrapper_type: &'static str,
        wrapper_value: Option<PhpValue>,
        mode_bytes: &[u8],
    ) {
        let mut state_guard = self.stream_state.borrow_mut();
        state_guard.wrapper_type = Some(wrapper_type);
        if wrapper_value.is_some() {
            state_guard.wrapper_value = wrapper_value;
        }
        state_guard.mode_text = mode_bytes.to_vec();
        state_guard.stream_position = 0;
    }

    /// Frees what the stream holds (`fclose()`): a `tmpfile()` file is
    /// deleted, a user stream's `stream_close()` (or `dir_closedir()`)
    /// runs.
    pub fn close_stream(&self, native_context: &mut dyn NativeContext) {
        // php-src's `_php_stream_free()`: a stream that was written to, or
        // has write filters, flushes first ("closing" for the filters).
        let needs_flush = {
            let state_guard = self.stream_state.borrow();
            state_guard.was_written || !state_guard.write_filter_items.is_empty()
        };
        if needs_flush {
            self.run_with_state(
                native_context,
                |stream_state, native_context, notice_items| {
                    stream_state.flush_state(native_context, true, notice_items);
                },
            );
        }
        let (closed_backend, read_filter_items, write_filter_items) = {
            let mut state_guard = self.stream_state.borrow_mut();
            state_guard.enclosed_resource = None;
            state_guard.read_buffer.clear();
            state_guard.read_offset = 0;
            state_guard.was_written = false;
            (
                std::mem::replace(&mut state_guard.stream_backend, StreamBackend::ClosedStream),
                std::mem::take(&mut state_guard.read_filter_items),
                std::mem::take(&mut state_guard.write_filter_items),
            )
        };
        match closed_backend {
            StreamBackend::UserStream(user_stream) => {
                user_wrapper::close_user_stream(native_context, user_stream, "stream_close")
            }
            StreamBackend::UserDirectory(user_stream) => {
                user_wrapper::close_user_stream(native_context, user_stream, "dir_closedir")
            }
            StreamBackend::NativeStream(mut native_backend) => {
                native_backend.close_native(native_context)
            }
            other_backend => drop(other_backend),
        }
        // Then the filters go, their resources closed, read filters first.
        for stream_filter in read_filter_items.into_iter().chain(write_filter_items) {
            stream_filter.dispose_filter(native_context);
        }
        // php-src's `wops->stream_closer` runs last (the `ftp://`
        // wrapper's control connection).
        let close_hook = self.stream_state.borrow_mut().close_hook.take();
        if let Some(close_hook) = close_hook {
            close_hook(native_context);
        }
    }

    /// Sets what runs once `fclose()` closed the stream (php-src's
    /// `wops->stream_closer`, with the stream's mode): the `ftp://`
    /// wrapper reads the transfer's result on its control connection.
    pub fn set_close_hook(&self, close_hook: CloseHook) {
        self.stream_state.borrow_mut().close_hook = Some(close_hook);
    }

    /// Whether the stream has filters.
    pub fn has_stream_filters(&self) -> bool {
        self.stream_state.borrow().has_filter_items()
    }

    /// Whether an extension's wrapper opened the stream.
    pub fn is_native_stream(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::NativeStream(_)
        )
    }

    /// Whether an operation on the stream is running (a user wrapper's or
    /// filter's code is using it).
    pub fn is_stream_busy(&self) -> bool {
        matches!(
            self.stream_state.borrow().stream_backend,
            StreamBackend::BusyStream
        )
    }

    /// The `r`, `w`, `a`, `+` of the mode the stream was opened with.
    pub fn get_mode_text(&self) -> Vec<u8> {
        self.stream_state.borrow().mode_text.clone()
    }

    /// `stream_filter_append()` and `stream_filter_prepend()` (php-src's
    /// `php_stream_filter_append_ex()` and `_prepend_ex()`): puts the
    /// filter on a chain. Appending a read filter runs what is already
    /// buffered through it; false (after a warning) when that failed,
    /// and the filter is then off the chain again.
    pub fn attach_stream_filter(
        self: &Rc<Self>,
        native_context: &mut dyn NativeContext,
        stream_filter: &Rc<StreamFilter>,
        is_read_chain: bool,
        is_appended: bool,
    ) -> bool {
        stream_filter.attach_filter(Rc::downgrade(self), is_read_chain);
        {
            let mut state_guard = self.stream_state.borrow_mut();
            let filter_items = if is_read_chain {
                &mut state_guard.read_filter_items
            } else {
                &mut state_guard.write_filter_items
            };
            if is_appended {
                filter_items.push(stream_filter.clone());
            } else {
                filter_items.insert(0, stream_filter.clone());
            }
        }
        if !is_read_chain || !is_appended {
            return true;
        }
        let is_filtered = self.run_with_state(native_context, |stream_state, native_context, _| {
            stream_state.filter_buffered_bytes(native_context, stream_filter)
        });
        if !is_filtered {
            self.detach_stream_filter(stream_filter);
            stream_filter.dispose_filter(native_context);
        }
        is_filtered
    }

    /// `stream_filter_remove()`: flushes what the filter holds (and the
    /// filters after it) on, then takes it off. False when a filter failed.
    pub fn remove_stream_filter(
        &self,
        native_context: &mut dyn NativeContext,
        stream_filter: &Rc<StreamFilter>,
    ) -> bool {
        let is_read_chain = stream_filter.is_read_filter();
        let filter_index = {
            let state_guard = self.stream_state.borrow();
            let filter_items = if is_read_chain {
                &state_guard.read_filter_items
            } else {
                &state_guard.write_filter_items
            };
            filter_items
                .iter()
                .position(|filter_item| Rc::ptr_eq(filter_item, stream_filter))
        };
        let Some(filter_index) = filter_index else {
            return false;
        };
        let is_flushed = self.run_with_state(
            native_context,
            |stream_state, native_context, notice_items| {
                stream_state.flush_from_filter(
                    native_context,
                    is_read_chain,
                    filter_index,
                    notice_items,
                )
            },
        );
        if !is_flushed {
            return false;
        }
        self.detach_stream_filter(stream_filter);
        stream_filter.dispose_filter(native_context);
        true
    }

    /// Takes the filter off whichever chain holds it.
    fn detach_stream_filter(&self, stream_filter: &Rc<StreamFilter>) {
        let mut state_guard = self.stream_state.borrow_mut();
        state_guard
            .read_filter_items
            .retain(|filter_item| !Rc::ptr_eq(filter_item, stream_filter));
        state_guard
            .write_filter_items
            .retain(|filter_item| !Rc::ptr_eq(filter_item, stream_filter));
    }

    /// Runs `run_operation` on the stream's state, taken out of the stream
    /// while it runs: a user wrapper's method may use the same stream,
    /// which then finds it busy. The warnings are reported after.
    fn run_with_state<ResultType>(
        &self,
        native_context: &mut dyn NativeContext,
        run_operation: impl FnOnce(
            &mut StreamState,
            &mut dyn NativeContext,
            &mut Vec<StreamNotice>,
        ) -> ResultType,
    ) -> ResultType {
        let busy_state = StreamState::create_busy_state(&self.stream_state.borrow());
        let mut taken_state = self.stream_state.replace(busy_state);
        let mut notice_items = Vec::new();
        let operation_result = run_operation(&mut taken_state, native_context, &mut notice_items);
        self.stream_state.replace(taken_state);
        report_notice_items(native_context, notice_items);
        operation_result
    }

    /// php-src's `php_userstreamop_cast()`: `stream_cast($cast_as)` gives
    /// the stream whose descriptor stands for this one.
    fn cast_user_stream(
        &self,
        native_context: &mut dyn NativeContext,
        wrapper_object: ObjectHandle,
        class_name: &PhpString,
        is_for_select: bool,
    ) -> Option<i32> {
        let class_text = class_name.convert_to_lossy_text();
        let callable_value = PhpValue::Array(PhpArray::create_list(vec![
            PhpValue::Object(wrapper_object.clone()),
            PhpValue::from("stream_cast"),
        ]));
        if !native_context.check_callable(&callable_value) {
            native_context
                .report_warning(&format!("{class_text}::stream_cast is not implemented!"));
            return None;
        }
        // `PHP_STREAM_AS_FD_FOR_SELECT`, or `PHP_STREAM_AS_STDIO`.
        let cast_kind = if is_for_select { 3 } else { 0 };
        // The stream is busy while the method runs: it can't be closed.
        let call_result = self.run_with_state(native_context, |_, native_context, _| {
            native_context.call_method(
                &wrapper_object,
                "stream_cast",
                vec![PhpValue::Int(cast_kind)],
            )
        });
        let cast_value = match call_result {
            Ok(cast_value) => cast_value.resolve_reference(),
            Err(native_error) => {
                native_context.keep_pending_error(native_error);
                return None;
            }
        };
        if !native_context.convert_to_bool(&cast_value) {
            return None;
        }
        let inner_stream = match &cast_value {
            PhpValue::Resource(resource_handle) => PhpStream::find_resource_stream(resource_handle)
                .map(|inner_stream| (resource_handle.clone(), inner_stream)),
            _ => None,
        };
        let Some((inner_resource, inner_stream)) = inner_stream else {
            native_context.report_warning(&format!(
                "{class_text}::stream_cast must return a stream resource"
            ));
            return None;
        };
        let own_resource = self.stream_state.borrow().own_resource.upgrade_handle();
        if own_resource.is_some_and(|own_resource| own_resource.is_same_resource(&inner_resource)) {
            native_context
                .report_warning(&format!("{class_text}::stream_cast must not return itself"));
            return None;
        }
        inner_stream.cast_to_descriptor(native_context, is_for_select, false)
    }

    fn create_stream(stream_backend: StreamBackend, stream_shape: StreamShape) -> PhpStream {
        let is_unbuffered = matches!(
            stream_backend,
            StreamBackend::MemoryBuffer(_)
                | StreamBackend::DirectoryListing(_)
                | StreamBackend::UserDirectory(_)
        );
        let is_unseekable = match &stream_backend {
            StreamBackend::StandardInput(standard_input) => !standard_input.is_seekable,
            StreamBackend::StandardOutput
            | StreamBackend::StandardError
            | StreamBackend::DescriptorPipe(_) => true,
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
                was_written: false,
                opened_path: None,
                own_resource: WeakResourceHandle::default(),
                read_filter_items: Vec::new(),
                write_filter_items: Vec::new(),
                has_fatal_error: false,
                wrapper_value: None,
                has_buffered_data: false,
                close_hook: None,
            }),
        }
    }
}

/// Opens a stream for `fopen()` and the other functions that take a file
/// name (php-src's `php_stream_open_wrapper_ex()`). `Ok(None)` when it
/// failed, after the warnings; `Err` for an empty path (a `ValueError`).
/// A user wrapper's object gets `stream_context` as its `$context`; no
/// stream keeps it (only php-src's network wrappers do), so
/// `stream_context_get_options()` of a stream gives a new, empty context.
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
    let (mut wrapper_kind, open_path) =
        locate_stream_wrapper(native_context, path_bytes, open_flag.report_errors);
    if let WrapperKind::NativeWrapper(wrapper_entry) = &wrapper_kind
        && wrapper_entry.is_url
        && !check_url_allowed(native_context, path_bytes, open_flag)
    {
        wrapper_kind = WrapperKind::NoWrapper;
    }
    if let WrapperKind::NativeWrapper(wrapper_entry) = &wrapper_kind
        && let Some(make_stream) = wrapper_entry.make_stream
    {
        return open_made_stream(
            native_context,
            make_stream,
            path_bytes,
            mode_bytes,
            open_flag,
            stream_context,
        );
    }
    if matches!(wrapper_kind, WrapperKind::PhpWrapper)
        && open_path.len() >= 13
        && open_path[6..13].eq_ignore_ascii_case(b"filter/")
    {
        return open_filter_url(
            native_context,
            path_bytes,
            &open_path[13..],
            mode_bytes,
            open_flag,
            stream_context,
        );
    }
    let open_result = match wrapper_kind {
        WrapperKind::PlainFiles => {
            open_plain_file(native_context, &open_path, mode_bytes, open_flag)
        }
        WrapperKind::PhpWrapper => open_php_url(native_context, &open_path, mode_bytes),
        WrapperKind::DataWrapper => open_data_url(&open_path, mode_bytes),
        WrapperKind::UserWrapper(wrapper_class) => open_user_url(
            native_context,
            &wrapper_class,
            &open_path,
            mode_bytes,
            open_flag,
            stream_context,
        ),
        WrapperKind::NativeWrapper(wrapper_entry) => open_native_url(
            native_context,
            wrapper_entry,
            path_bytes,
            mode_bytes,
            open_flag,
            stream_context,
        ),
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
            let resource_handle = register_stream_resource(php_stream);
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
                    state_guard.refresh_append_position(native_context);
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
                    WrapperFailure::SilentFailure => return Ok(None),
                    WrapperFailure::ThrownError(_) => unreachable!("handled above"),
                };
                report_open_warning(
                    native_context,
                    path_bytes,
                    &format!("Failed to open stream: {reason_text}"),
                );
            }
            Ok(None)
        }
    }
}

/// php-src's `allow_url_fopen` and `allow_url_include` check of
/// `php_stream_locate_url_wrapper()`: whether a URL wrapper may open the
/// path (a warning when it may not).
fn check_url_allowed(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    open_flag: StreamOpenFlag,
) -> bool {
    let allows_fopen = read_ini_flag(native_context, "allow_url_fopen");
    let allows_include = read_ini_flag(native_context, "allow_url_include");
    if allows_fopen && (!open_flag.is_for_include || allows_include) {
        return true;
    }
    if open_flag.report_errors {
        let scheme_length = path_bytes
            .iter()
            .position(|byte_value| *byte_value == b':')
            .unwrap_or(0);
        let setting_text = if allows_fopen {
            "allow_url_include=0"
        } else {
            "allow_url_fopen=0"
        };
        native_context.report_warning(&format!(
            "{}:// wrapper is disabled in the server configuration by {setting_text}",
            PhpString::from(&path_bytes[..scheme_length]).convert_to_lossy_text()
        ));
    }
    false
}

/// A boolean INI setting, as php-src's `OnUpdateBool` reads it.
pub fn read_ini_flag(native_context: &mut dyn NativeContext, setting_name: &str) -> bool {
    native_context
        .read_ini_value(setting_name)
        .is_some_and(|setting_value| {
            let setting_text = setting_value.convert_to_lossy_text().to_ascii_lowercase();
            matches!(setting_text.as_str(), "on" | "yes" | "true")
                || parse_leading_int(setting_text.as_bytes()) != 0
        })
}

/// Whether a path opens through a URL wrapper (php-src's
/// `wrapper->is_url`): `http://`, `ftp://`, or a user wrapper registered
/// with `STREAM_IS_URL`.
pub fn is_url_path(native_context: &mut dyn NativeContext, path_bytes: &[u8]) -> bool {
    if !has_wrapper_scheme(path_bytes) {
        return false;
    }
    match locate_wrapper_quietly(native_context, path_bytes) {
        (WrapperKind::NativeWrapper(wrapper_entry), _) => wrapper_entry.is_url,
        (WrapperKind::UserWrapper(wrapper_class), _) => wrapper_class.is_url_wrapper,
        _ => false,
    }
}

/// Opens through a wrapper that makes its stream itself
/// ([`NativeWrapperEntry::make_stream`]); its logged errors are the
/// warning's reason, "operation failed" when it logged none.
fn open_made_stream(
    native_context: &mut dyn NativeContext,
    make_stream: NativeStreamMaker,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<ResourceHandle>, NativeError> {
    read_stream_registry(native_context)
        .logged_error_items
        .clear();
    let made_stream = make_stream(
        native_context,
        path_bytes,
        mode_bytes,
        open_flag,
        stream_context,
    )?;
    let logged_errors = take_logged_errors(native_context);
    match made_stream {
        Some(resource_handle) => {
            if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) {
                php_stream.stream_state.borrow_mut().uri_text = Some(path_bytes.to_vec());
            }
            Ok(Some(resource_handle))
        }
        None => {
            if open_flag.report_errors {
                let reason_text = logged_errors.unwrap_or_else(|| "operation failed".to_string());
                report_open_warning(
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
    stream_context: Option<ResourceHandle>,
) -> Option<ResourceHandle> {
    match open_directory_quietly(native_context, path_bytes, stream_context) {
        Ok(resource_handle) => Some(resource_handle),
        Err(Some(failure_reason)) => {
            report_open_warning(
                native_context,
                path_bytes,
                &format!("Failed to open directory: {failure_reason}"),
            );
            None
        }
        Err(None) => None,
    }
}

/// [`open_directory_stream`] without its warning: why it failed, `None`
/// when it failed silently (an exception a user wrapper threw).
fn open_directory_quietly(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    stream_context: Option<ResourceHandle>,
) -> Result<ResourceHandle, Option<String>> {
    if path_bytes.is_empty() {
        return Err(None);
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
                    return Ok(register_stream_resource(php_stream));
                }
                Err(io_error) => describe_io_error(&io_error),
            }
        }
        WrapperKind::UserWrapper(wrapper_class) => {
            match run_user_open(native_context, &open_path, |native_context| {
                user_wrapper::open_user_directory(
                    native_context,
                    &wrapper_class,
                    &open_path,
                    0,
                    stream_context,
                )
            }) {
                Ok(user_stream) => {
                    let php_stream = PhpStream::create_stream(
                        StreamBackend::UserDirectory(user_stream),
                        StreamShape {
                            mode_text: b"r".to_vec(),
                            wrapper_type: Some("user-space"),
                            stream_type: "user-space-dir",
                            uri_text: Some(path_bytes.to_vec()),
                        },
                    );
                    return Ok(register_stream_resource(php_stream));
                }
                Err(WrapperFailure::SilentFailure) => return Err(None),
                Err(WrapperFailure::DisplayedMessage(message_text)) => message_text,
                Err(_) => "operation failed".to_string(),
            }
        }
        WrapperKind::NativeWrapper(NativeWrapperEntry {
            wrapper_label,
            path_operations: Some(path_operations),
            ..
        }) => {
            read_stream_registry(native_context)
                .logged_error_items
                .clear();
            let listing_result =
                (path_operations.open_directory)(native_context, &open_path, stream_context);
            let logged_errors = take_logged_errors(native_context);
            match listing_result {
                Some(name_items) => {
                    let php_stream = PhpStream::create_stream(
                        StreamBackend::DirectoryListing(DirectoryListing {
                            name_items,
                            entry_index: 0,
                        }),
                        StreamShape {
                            mode_text: b"r".to_vec(),
                            wrapper_type: Some(wrapper_label),
                            stream_type: path_operations.directory_stream_type,
                            uri_text: Some(path_bytes.to_vec()),
                        },
                    );
                    return Ok(register_stream_resource(php_stream));
                }
                None => logged_errors.unwrap_or_else(|| "operation failed".to_string()),
            }
        }
        WrapperKind::PhpWrapper | WrapperKind::DataWrapper | WrapperKind::NativeWrapper(_) => {
            "not implemented".to_string()
        }
        WrapperKind::NoWrapper => "no suitable wrapper could be found".to_string(),
    };
    Err(Some(failure_reason))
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
    Some(register_stream_resource(php_stream))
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
        (constant_name, register_stream_resource(php_stream))
    })
    .collect()
}

/// Makes a "stream" resource of the stream, which the stream knows (php-src
/// registers a stream when it makes it).
fn register_stream_resource(php_stream: PhpStream) -> ResourceHandle {
    let resource_handle =
        ResourceHandle::create_resource(STREAM_RESOURCE_TYPE, Rc::new(php_stream));
    if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) {
        php_stream.stream_state.borrow_mut().own_resource = resource_handle.downgrade_handle();
    }
    resource_handle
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
    ensure_default_context_handle(native_context)
}

/// `PHP_STREAM_NOTIFY_*`: the codes a context's `notification` callback
/// gets.
pub const NOTIFY_CONNECT: i64 = 2;
pub const NOTIFY_AUTH_REQUIRED: i64 = 3;
pub const NOTIFY_MIME_TYPE_IS: i64 = 4;
pub const NOTIFY_FILE_SIZE_IS: i64 = 5;
pub const NOTIFY_REDIRECTED: i64 = 6;
pub const NOTIFY_PROGRESS: i64 = 7;
pub const NOTIFY_COMPLETED: i64 = 8;
pub const NOTIFY_FAILURE: i64 = 9;
pub const NOTIFY_AUTH_RESULT: i64 = 10;
/// `PHP_STREAM_NOTIFY_SEVERITY_INFO` and `_ERR`.
pub const NOTIFY_SEVERITY_INFO: i64 = 0;
pub const NOTIFY_SEVERITY_ERROR: i64 = 2;

/// php-src's `php_stream_notification_notify()` with its user-space
/// notifier: calls the context's `notification` callable with the code,
/// the severity, the message (or null), the message code and the byte
/// counts.
#[allow(clippy::too_many_arguments)]
pub fn notify_stream_context(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    notification_code: i64,
    notification_severity: i64,
    message_bytes: Option<&[u8]>,
    message_code: i64,
    transferred_count: i64,
    maximum_count: i64,
) {
    let Some(callable_value) = stream_context
        .and_then(|context_handle| context_handle.get_payload::<StreamContext>())
        .and_then(|context_payload| context_payload.notification_value.borrow().clone())
    else {
        return;
    };
    let argument_items = vec![
        PhpValue::Int(notification_code),
        PhpValue::Int(notification_severity),
        message_bytes.map_or(PhpValue::Null, |message_bytes| {
            PhpValue::String(PhpString::from(message_bytes))
        }),
        PhpValue::Int(message_code),
        PhpValue::Int(transferred_count),
        PhpValue::Int(maximum_count),
    ];
    if let Err(native_error) = native_context.call_value(&callable_value, argument_items) {
        native_context.keep_pending_error(native_error);
    }
}

/// php-src's `php_stream_notify_progress_init()`: starts counting the
/// bytes a stream reads (only a context with a notifier counts).
pub fn notify_progress_start(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    maximum_count: i64,
) {
    let Some(context_payload) = find_notifying_context(stream_context) else {
        return;
    };
    context_payload
        .notifier_progress
        .set((0, maximum_count, true));
    notify_stream_context(
        native_context,
        stream_context,
        NOTIFY_PROGRESS,
        NOTIFY_SEVERITY_INFO,
        None,
        0,
        0,
        maximum_count,
    );
}

/// php-src's `php_stream_notify_progress_increment()`: counts bytes read
/// once counting started.
pub fn notify_progress_step(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    added_count: i64,
) {
    let Some(context_payload) = find_notifying_context(stream_context) else {
        return;
    };
    let (progress_count, maximum_count, is_counting) = context_payload.notifier_progress.get();
    if !is_counting {
        return;
    }
    let progress_count = progress_count + added_count;
    context_payload
        .notifier_progress
        .set((progress_count, maximum_count, true));
    notify_stream_context(
        native_context,
        stream_context,
        NOTIFY_PROGRESS,
        NOTIFY_SEVERITY_INFO,
        None,
        0,
        progress_count,
        maximum_count,
    );
}

/// php-src's `php_stream_notify_completed()`.
pub fn notify_progress_end(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
) {
    let Some(context_payload) = find_notifying_context(stream_context) else {
        return;
    };
    let (progress_count, maximum_count, is_counting) = context_payload.notifier_progress.get();
    if !is_counting {
        return;
    }
    notify_stream_context(
        native_context,
        stream_context,
        NOTIFY_COMPLETED,
        NOTIFY_SEVERITY_INFO,
        None,
        0,
        progress_count,
        maximum_count,
    );
}

/// A context with a `notification` callable.
fn find_notifying_context(stream_context: Option<&ResourceHandle>) -> Option<Rc<StreamContext>> {
    let context_payload = stream_context?.get_payload::<StreamContext>()?;
    context_payload
        .notification_value
        .borrow()
        .is_some()
        .then_some(context_payload.clone())
}

fn ensure_default_context_handle(native_context: &mut dyn NativeContext) -> ResourceHandle {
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

/// The local path a `file://` URL names, as the plain files wrapper's
/// `url_stat()` reads it (`file:///x` and `file://localhost/x` name `/x`);
/// `None` for anything else.
pub fn strip_file_scheme(path_bytes: &[u8]) -> Option<&[u8]> {
    if path_bytes.len() < 8 || !path_bytes[..7].eq_ignore_ascii_case(b"file://") {
        return None;
    }
    if path_bytes[7] == b'/' {
        Some(&path_bytes[7..])
    } else if path_bytes.len() >= 17 && path_bytes[7..17].eq_ignore_ascii_case(b"localhost/") {
        Some(&path_bytes[16..])
    } else {
        None
    }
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
pub fn close_stream_resource(
    native_context: &mut dyn NativeContext,
    resource_handle: &ResourceHandle,
) {
    if let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) {
        php_stream.close_stream(native_context);
    }
    resource_handle.close_resource();
}

/// php-src's `_php_stream_copy_to_stream_ex()`: copies chunk by chunk,
/// each read written before the next; how many bytes were read, `None`
/// when a read or a write failed. An empty regular file copies nothing.
pub fn copy_stream_bytes(
    native_context: &mut dyn NativeContext,
    source_stream: &PhpStream,
    target_stream: &PhpStream,
    max_length: Option<usize>,
) -> Option<usize> {
    if max_length == Some(0) {
        return Some(0);
    }
    if let Some(file_metadata) = source_stream.read_metadata(native_context)
        && file_metadata.file_size == 0
        && file_metadata.file_kind == crate::FileKind::PlainFile
    {
        return Some(0);
    }
    let mut copied_count = 0;
    loop {
        let wanted_length = match max_length {
            Some(max_length) => (max_length - copied_count).min(CHUNK_SIZE),
            None => CHUNK_SIZE,
        };
        let read_bytes = source_stream.read_bytes(native_context, wanted_length)?;
        if read_bytes.is_empty() {
            return Some(copied_count);
        }
        copied_count += read_bytes.len();
        let mut written_count = 0;
        while written_count < read_bytes.len() {
            match target_stream.write_bytes(native_context, &read_bytes[written_count..]) {
                Some(chunk_count) if chunk_count > 0 => written_count += chunk_count,
                _ => return None,
            }
        }
        if max_length == Some(copied_count) {
            return Some(copied_count);
        }
    }
}

/// The names `stream_get_wrappers()` lists.
pub fn collect_wrapper_names(native_context: &mut dyn NativeContext) -> Vec<Vec<u8>> {
    read_stream_registry(native_context)
        .read_wrapper_items()
        .iter()
        .map(|(wrapper_name, _)| wrapper_name.clone())
        .collect()
}

/// `stream_wrapper_register()` (php-src's `PHP_FUNCTION(stream_wrapper_register)`):
/// false after a warning when the protocol is taken or not a valid name.
pub fn register_user_wrapper(
    native_context: &mut dyn NativeContext,
    protocol_name: &[u8],
    class_name: PhpString,
    is_url_wrapper: bool,
) -> bool {
    // php-src registers a "stream factory" resource first.
    let factory_resource = ResourceHandle::create_resource("stream factory", Rc::new(()));
    let is_valid_name = protocol_name.iter().all(|byte_value| {
        byte_value.is_ascii_alphanumeric() || matches!(byte_value, b'+' | b'-' | b'.')
    });
    let wrapper_items = read_stream_registry(native_context).read_wrapper_items();
    let is_taken = wrapper_items
        .iter()
        .any(|(wrapper_name, _)| wrapper_name.as_slice() == protocol_name);
    if is_valid_name && !is_taken {
        wrapper_items.push((
            protocol_name.to_vec(),
            WrapperKind::UserWrapper(UserWrapperClass {
                class_name,
                is_url_wrapper,
                _factory_resource: factory_resource,
            }),
        ));
        return true;
    }
    let protocol_text = PhpString::from(protocol_name).convert_to_lossy_text();
    if is_taken {
        native_context.report_warning(&format!("Protocol {protocol_text}:// is already defined."));
    } else {
        native_context.report_warning(&format!(
            "Invalid protocol scheme specified. Unable to register wrapper class {} to {protocol_text}://",
            class_name.convert_to_lossy_text()
        ));
    }
    false
}

/// `stream_wrapper_unregister()`: false after a warning for a protocol
/// that isn't registered.
pub fn unregister_wrapper(native_context: &mut dyn NativeContext, protocol_name: &[u8]) -> bool {
    let wrapper_items = read_stream_registry(native_context).read_wrapper_items();
    let item_count = wrapper_items.len();
    wrapper_items.retain(|(wrapper_name, _)| wrapper_name.as_slice() != protocol_name);
    if wrapper_items.len() == item_count {
        native_context.report_warning(&format!(
            "Unable to unregister protocol {}://",
            PhpString::from(protocol_name).convert_to_lossy_text()
        ));
        return false;
    }
    true
}

/// `stream_wrapper_restore()`: puts a built-in wrapper back.
pub fn restore_wrapper(native_context: &mut dyn NativeContext, protocol_name: &[u8]) -> bool {
    let protocol_text = PhpString::from(protocol_name).convert_to_lossy_text();
    let native_wrapper_items = read_stream_registry(native_context)
        .native_wrapper_items
        .clone();
    let Some((_, builtin_kind)) = native_wrapper_items
        .into_iter()
        .chain(create_builtin_wrapper_items())
        .find(|(wrapper_name, _)| wrapper_name.as_slice() == protocol_name)
    else {
        native_context.report_warning(&format!(
            "{protocol_text}:// never existed, nothing to restore"
        ));
        return false;
    };
    let stream_registry = read_stream_registry(native_context);
    let is_unchanged = match &stream_registry.wrapper_items {
        None => true,
        Some(wrapper_items) => wrapper_items.iter().any(|(wrapper_name, wrapper_kind)| {
            wrapper_name.as_slice() == protocol_name
                && std::mem::discriminant(wrapper_kind) == std::mem::discriminant(&builtin_kind)
        }),
    };
    if is_unchanged {
        native_context.report_notice(&format!(
            "{protocol_text}:// was never changed, nothing to restore"
        ));
        return true;
    }
    let wrapper_items = stream_registry.read_wrapper_items();
    wrapper_items.retain(|(wrapper_name, _)| wrapper_name.as_slice() != protocol_name);
    wrapper_items.push((protocol_name.to_vec(), builtin_kind));
    true
}

/// The user wrapper class a path goes to (its protocol's, or `file`'s
/// for a plain path when a class took that protocol over), and the path
/// the class gets. No warnings.
pub fn find_user_wrapper(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<(UserWrapperClass, Vec<u8>)> {
    if !read_stream_registry(native_context)
        .wrapper_items
        .as_ref()
        .is_some_and(|wrapper_items| {
            wrapper_items
                .iter()
                .any(|(_, wrapper_kind)| matches!(wrapper_kind, WrapperKind::UserWrapper(_)))
        })
    {
        return None;
    }
    match locate_wrapper_quietly(native_context, path_bytes) {
        (WrapperKind::UserWrapper(wrapper_class), open_path) => Some((wrapper_class, open_path)),
        _ => None,
    }
}

/// The label (`ZLIB`) of the extension's wrapper a path goes to
/// (`compress.zlib://x.gz`), if any. php-src's extension wrappers have no
/// path operations (`unlink()`, `rename()`, `url_stat()`, ...), so the
/// file functions refuse them by this label. No warnings.
pub fn find_native_wrapper_label(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<&'static str> {
    if !has_wrapper_scheme(path_bytes)
        || read_stream_registry(native_context)
            .native_wrapper_items
            .is_empty()
    {
        return None;
    }
    match locate_wrapper_quietly(native_context, path_bytes) {
        (WrapperKind::NativeWrapper(wrapper_entry), _) => Some(wrapper_entry.wrapper_label),
        _ => None,
    }
}

/// The path operations of the extension's wrapper a path goes to, when
/// it has them (`phar://`). No warnings.
pub fn find_native_path_operations(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<&'static NativePathOperations> {
    if !has_wrapper_scheme(path_bytes)
        || read_stream_registry(native_context)
            .native_wrapper_items
            .is_empty()
    {
        return None;
    }
    match locate_wrapper_quietly(native_context, path_bytes) {
        (WrapperKind::NativeWrapper(wrapper_entry), _) => wrapper_entry.path_operations,
        _ => None,
    }
}

/// The status of a path a wrapper serves (php-src's
/// `php_stream_stat_path_ex()` with `PHP_STREAM_URL_STAT_QUIET`), for code
/// that otherwise stats files on disk (SPL's file classes): `None` when
/// the path is a plain file's, `Some(None)` when the wrapper's `url_stat`
/// failed.
pub fn stat_wrapper_path(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    is_link_stat: bool,
) -> Option<Option<FileMetadata>> {
    if !has_wrapper_scheme(path_bytes) {
        return None;
    }
    // `PHP_STREAM_URL_STAT_QUIET`, and `PHP_STREAM_URL_STAT_LINK`.
    let stat_flags = 2 | i64::from(is_link_stat);
    if let Some(path_operations) = find_native_path_operations(native_context, path_bytes) {
        return Some((path_operations.stat_url)(
            native_context,
            path_bytes,
            stat_flags,
        ));
    }
    if let Some((wrapper_class, open_path)) = find_user_wrapper(native_context, path_bytes) {
        return Some(stat_user_path(
            native_context,
            &wrapper_class,
            [path_bytes, &open_path],
            stat_flags,
        ));
    }
    None
}

/// php-src's `php_stat()` access test on a wrapper's status: the owner's,
/// the group's or the others' permission bit, as the process's ids say.
pub fn check_status_access(
    file_metadata: &FileMetadata,
    access_mode: crate::file_access::AccessMode,
) -> bool {
    // SAFETY: getuid and getgid can't fail.
    let (user_id, group_id) = unsafe { (libc::getuid(), libc::getgid()) };
    if user_id == 0 {
        return access_mode != crate::file_access::AccessMode::ExecuteAccess
            || file_metadata.file_mode & 0o111 != 0;
    }
    let shift_bits = if file_metadata.user_id == user_id {
        6
    } else if file_metadata.group_id == group_id {
        3
    } else {
        0
    };
    let permission_bit = match access_mode {
        crate::file_access::AccessMode::ReadAccess => 0o4,
        crate::file_access::AccessMode::WriteAccess => 0o2,
        _ => 0o1,
    };
    file_metadata.file_mode & (permission_bit << shift_bits) != 0
}

/// The names of a directory a wrapper serves (`opendir()` and `readdir()`
/// to the end), for code that otherwise lists folders on disk (SPL's
/// directory iterators): `None` when the path is a plain folder's,
/// `Some(Err(..))` when the open failed: why ("Failed to open directory:
/// ..." is left to the caller), `None` when it failed silently.
pub fn read_wrapper_directory(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<Result<Vec<Vec<u8>>, Option<String>>> {
    if !has_wrapper_scheme(path_bytes)
        || (find_native_path_operations(native_context, path_bytes).is_none()
            && find_user_wrapper(native_context, path_bytes).is_none())
    {
        return None;
    }
    let resource_handle = match open_directory_quietly(native_context, path_bytes, None) {
        Ok(resource_handle) => resource_handle,
        Err(failure_reason) => return Some(Err(failure_reason)),
    };
    let mut name_items = Vec::new();
    if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) {
        while let Some(entry_name) = php_stream.read_directory_entry(native_context) {
            name_items.push(entry_name);
        }
    }
    close_stream_resource(native_context, &resource_handle);
    Some(Ok(name_items))
}

/// php-src's `php_stream_wrapper_log_error()` without `REPORT_ERRORS`:
/// keeps an error of the wrapper that is opening a stream or directory,
/// shown in the warning of the open that fails ("Failed to open stream:
/// ..."), several joined by new lines.
pub fn log_wrapper_error(native_context: &mut dyn NativeContext, error_message: String) {
    read_stream_registry(native_context)
        .logged_error_items
        .push(error_message);
}

/// The errors logged since the last call, joined as php-src shows them.
fn take_logged_errors(native_context: &mut dyn NativeContext) -> Option<String> {
    let logged_error_items =
        std::mem::take(&mut read_stream_registry(native_context).logged_error_items);
    (!logged_error_items.is_empty()).then(|| logged_error_items.join("\n"))
}

/// Whether an `include` of the path reads a stream: a user wrapper's, or
/// `php://filter/...`.
pub fn needs_include_stream(native_context: &mut dyn NativeContext, path_bytes: &[u8]) -> bool {
    (path_bytes.len() >= 13 && path_bytes[..13].eq_ignore_ascii_case(b"php://filter/"))
        || find_user_wrapper(native_context, path_bytes).is_some()
        // An extension's wrapper (`zip://archive.zip#file.php`).
        || find_native_wrapper_label(native_context, path_bytes).is_some()
}

/// Whether a path must be opened as a stream rather than read through
/// `FileAccess`: it names a wrapper, or the `file` wrapper was replaced
/// (by a user class, or unregistered).
pub fn needs_stream_open(native_context: &mut dyn NativeContext, path_bytes: &[u8]) -> bool {
    has_wrapper_scheme(path_bytes)
        || !matches!(
            read_stream_registry(native_context).find_wrapper_kind(b"file"),
            Some(WrapperKind::PlainFiles)
        )
}

/// `clearstatcache()` (php-src's `php_clear_stat_cache()`), which the
/// plain-file operations also do.
pub fn clear_stat_cache(native_context: &mut dyn NativeContext) {
    let stream_registry = read_stream_registry(native_context);
    stream_registry.stat_cache = None;
    stream_registry.link_stat_cache = None;
}

/// A user wrapper's `url_stat($path, $flags)` (php-src's
/// `user_wrapper_stat_url()`); `flags` holds `STREAM_URL_STAT_LINK` (1)
/// and `STREAM_URL_STAT_QUIET` (2).
/// The last answer per path is reused until the stat cache is cleared
/// (php-src's `_php_stream_stat_path()`).
pub fn stat_user_path(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    [original_path, open_path]: [&[u8]; 2],
    stat_flags: i64,
) -> Option<FileMetadata> {
    stat_user_path_cached(
        native_context,
        wrapper_class,
        [original_path, open_path],
        stat_flags,
        true,
    )
}

/// [`stat_user_path`] without the stat cache (php-src's
/// `_php_stream_stat_path()`, which `copy()` uses).
pub fn stat_user_path_directly(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    open_path: &[u8],
    stat_flags: i64,
) -> Option<FileMetadata> {
    stat_user_path_cached(
        native_context,
        wrapper_class,
        [open_path, open_path],
        stat_flags,
        false,
    )
}

fn stat_user_path_cached(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    [original_path, open_path]: [&[u8]; 2],
    stat_flags: i64,
    is_cached: bool,
) -> Option<FileMetadata> {
    let is_link_stat = stat_flags & 1 != 0;
    let stream_registry = read_stream_registry(native_context);
    let cached_entry = if is_link_stat {
        &stream_registry.link_stat_cache
    } else {
        &stream_registry.stat_cache
    };
    if is_cached
        && let Some((cached_path, file_metadata)) = cached_entry
        && cached_path.as_slice() == original_path
    {
        return Some(file_metadata.clone());
    }
    let file_metadata = match user_wrapper::call_path_method(
        native_context,
        wrapper_class,
        "url_stat",
        vec![
            PhpValue::String(PhpString::from(open_path)),
            PhpValue::Int(stat_flags),
        ],
        None,
    )? {
        PhpValue::Array(stat_array) => {
            user_wrapper::convert_stat_array(native_context, &stat_array)
        }
        _ => return None,
    };
    if !is_cached {
        return Some(file_metadata);
    }
    let stream_registry = read_stream_registry(native_context);
    if is_link_stat {
        stream_registry.link_stat_cache = Some((original_path.to_vec(), file_metadata.clone()));
    }
    if !is_link_stat || file_metadata.file_kind != crate::FileKind::SymbolicLink {
        stream_registry.stat_cache = Some((original_path.to_vec(), file_metadata.clone()));
    }
    Some(file_metadata)
}

/// A user wrapper's path method (`unlink()`, `rename()`, `mkdir()`,
/// `rmdir()`, `stream_metadata()`): true only when it returns true.
pub fn run_user_path_method(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    method_name: &str,
    argument_items: Vec<PhpValue>,
    stream_context: Option<ResourceHandle>,
) -> bool {
    matches!(
        user_wrapper::call_path_method(
            native_context,
            wrapper_class,
            method_name,
            argument_items,
            stream_context,
        ),
        Some(PhpValue::Bool(true))
    )
}

/// [`locate_stream_wrapper`] without its warnings.
fn locate_wrapper_quietly(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> (WrapperKind, Vec<u8>) {
    let scheme_length = path_bytes
        .iter()
        .take_while(|byte_value| {
            byte_value.is_ascii_alphanumeric() || matches!(byte_value, b'+' | b'-' | b'.')
        })
        .count();
    let has_scheme = scheme_length > 1
        && path_bytes.get(scheme_length) == Some(&b':')
        && path_bytes[scheme_length + 1..].starts_with(b"//");
    let protocol_name = &path_bytes[..scheme_length];
    let is_file_protocol = has_scheme
        && protocol_name.len() <= 4
        && b"file"[..protocol_name.len()].eq_ignore_ascii_case(protocol_name);
    if has_scheme && !is_file_protocol {
        let found_kind = read_stream_registry(native_context).find_wrapper_kind(protocol_name);
        if let Some(found_kind) = found_kind {
            return (found_kind, path_bytes.to_vec());
        }
    }
    let mut open_path = path_bytes.to_vec();
    if is_file_protocol {
        let mut open_start = scheme_length + 2;
        while path_bytes.get(open_start + 1) == Some(&b'/') {
            open_start += 1;
        }
        open_path = path_bytes[open_start..].to_vec();
    }
    let file_kind = read_stream_registry(native_context)
        .find_wrapper_kind(b"file")
        .unwrap_or(WrapperKind::NoWrapper);
    (file_kind, open_path)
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
/// php-src's `php_stream_display_wrapper_errors()`: the open's warning,
/// with the password of a URL hidden (`php_strip_url_passwd()`).
fn report_open_warning(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    warning_text: &str,
) {
    report_path_warning(
        native_context,
        &strip_url_password(path_bytes),
        warning_text,
    );
}

/// php-src's `php_strip_url_passwd()`: `scheme://user:pass@host` shown as
/// `scheme://...@host`.
pub fn strip_url_password(path_bytes: &[u8]) -> Vec<u8> {
    let Some(scheme_end) = path_bytes
        .windows(3)
        .position(|window_bytes| window_bytes == b"://")
    else {
        return path_bytes.to_vec();
    };
    let user_start = scheme_end + 3;
    let Some(at_offset) = path_bytes[user_start..]
        .iter()
        .position(|path_byte| *path_byte == b'@')
    else {
        return path_bytes.to_vec();
    };
    let mut stripped_bytes = path_bytes[..user_start].to_vec();
    stripped_bytes.extend(std::iter::repeat_n(b'.', at_offset.min(3)));
    stripped_bytes.extend_from_slice(&path_bytes[user_start + at_offset..]);
    stripped_bytes
}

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
    /// `PHP_STREAM_FLAG_WAS_WRITTEN`: closing flushes first.
    was_written: bool,
    /// The path a user wrapper's `stream_open()` gave back.
    opened_path: Option<Vec<u8>>,
    /// The stream's own resource, for a user filter's `$this->stream`.
    own_resource: WeakResourceHandle,
    /// The read and write filter chains, first filter first.
    read_filter_items: Vec<Rc<StreamFilter>>,
    write_filter_items: Vec<Rc<StreamFilter>>,
    /// A read filter broke the stream (php-src's `fatal_error`).
    has_fatal_error: bool,
    /// php-src's `wrapperdata` of a stream that isn't a user stream (the
    /// `http://` wrapper's response headers).
    wrapper_value: Option<PhpValue>,
    /// php-src's `has_buffered_data`: the read running now already has
    /// bytes, so a socket only tops it up without waiting.
    has_buffered_data: bool,
    /// What runs once the stream is closed ([`PhpStream::set_close_hook`]).
    close_hook: Option<CloseHook>,
}

/// A wrapper's `stream_closer` (see [`PhpStream::set_close_hook`]).
pub type CloseHook = Box<dyn FnOnce(&mut dyn NativeContext)>;

/// A user stream freed without `fclose()` still flushes (when written)
/// and closes, as php-src's resource destructor does: the calls are
/// queued for the engine, which can run PHP code (see
/// [`take_pending_user_closes`]).
impl Drop for StreamState {
    fn drop(&mut self) {
        // A stream with filters is finished by the engine, which can run
        // the filters' code (see [`take_dropped_stream_items`]).
        if self.has_filter_items() {
            let mut busy_state = StreamState::create_busy_state(self);
            std::mem::swap(self, &mut busy_state);
            let dropped_stream = DroppedStream {
                dropped_state: Some(busy_state),
                release_task: None,
            };
            let _ = PENDING_DROPPED_STREAMS.try_with(|pending_streams| {
                if let Ok(mut pending_streams) = pending_streams.try_borrow_mut() {
                    pending_streams.push(dropped_stream);
                }
            });
            note_stream_work();
            return;
        }
        let close_calls: &[&'static str] = match &self.stream_backend {
            StreamBackend::UserStream(_) if self.was_written => &["stream_flush", "stream_close"],
            StreamBackend::UserStream(_) => &["stream_close"],
            StreamBackend::UserDirectory(_) => &["dir_closedir"],
            _ => return,
        };
        let (StreamBackend::UserStream(user_stream) | StreamBackend::UserDirectory(user_stream)) =
            &self.stream_backend
        else {
            return;
        };
        let _ = PENDING_USER_CLOSES.try_with(|pending_closes| {
            if let Ok(mut pending_closes) = pending_closes.try_borrow_mut() {
                for method_name in close_calls {
                    pending_closes.push((user_stream.wrapper_object.clone(), *method_name));
                }
            }
        });
        note_stream_work();
    }
}

thread_local! {
    static PENDING_USER_CLOSES: RefCell<Vec<(ObjectHandle, &'static str)>> =
        const { RefCell::new(Vec::new()) };
    static PENDING_DROPPED_STREAMS: RefCell<Vec<DroppedStream>> =
        const { RefCell::new(Vec::new()) };
    /// Whether either list above may hold something: the engine reads it
    /// after every instruction, so it is a plain flag (no destructor to
    /// check for), set by every push and updated by every take.
    static HAS_STREAM_WORK: Cell<bool> = const { Cell::new(false) };
}

/// Notes that a list of [`has_pending_user_closes`] got an entry.
fn note_stream_work() {
    HAS_STREAM_WORK.set(true);
}

/// Updates the flag of [`has_pending_user_closes`] after a list was
/// taken.
fn refresh_stream_work() {
    let has_close_items = PENDING_USER_CLOSES
        .try_with(|pending_closes| {
            pending_closes
                .try_borrow()
                .map(|pending_closes| !pending_closes.is_empty())
                .unwrap_or(true)
        })
        .unwrap_or(false);
    let has_dropped_items = PENDING_DROPPED_STREAMS
        .try_with(|pending_streams| {
            pending_streams
                .try_borrow()
                .map(|pending_streams| !pending_streams.is_empty())
                .unwrap_or(true)
        })
        .unwrap_or(false);
    HAS_STREAM_WORK.set(has_close_items || has_dropped_items);
}

/// A stream with filters freed without `fclose()`, waiting for the engine
/// to flush its filters and close it ([`DroppedStream::finish_stream`]).
pub struct DroppedStream {
    dropped_state: Option<StreamState>,
    /// Work an extension left for when code can run again
    /// ([`defer_release_task`]).
    release_task: Option<ReleaseTask>,
}

/// What an object freed while no code ran still has to do with the
/// engine's help (an `XMLWriter` flushing to its stream).
pub type ReleaseTask = Box<dyn FnOnce(&mut dyn NativeContext)>;

/// Runs `release_task` once code can run again, with the freed streams:
/// for an object whose payload is dropped outside any handler and must
/// still write to a stream (php-src frees such objects with the engine at
/// hand).
pub fn defer_release_task(release_task: ReleaseTask) {
    let dropped_stream = DroppedStream {
        dropped_state: None,
        release_task: Some(release_task),
    };
    let _ = PENDING_DROPPED_STREAMS.try_with(|pending_streams| {
        if let Ok(mut pending_streams) = pending_streams.try_borrow_mut() {
            pending_streams.push(dropped_stream);
        }
    });
    note_stream_work();
}

impl DroppedStream {
    /// What php-src's resource destructor does: flush, close, and take the
    /// filters off (a user filter's `filter()` and `onClose()` run).
    pub fn finish_stream(mut self, native_context: &mut dyn NativeContext) {
        if let Some(release_task) = self.release_task.take() {
            release_task(native_context);
        }
        if let Some(dropped_state) = self.dropped_state.take() {
            let php_stream = PhpStream {
                stream_state: RefCell::new(dropped_state),
            };
            php_stream.close_stream(native_context);
        }
    }
}

impl Drop for DroppedStream {
    /// Never finished (no code can run any more): the filters go without
    /// running.
    fn drop(&mut self) {
        if let Some(mut dropped_state) = self.dropped_state.take() {
            for stream_filter in std::mem::take(&mut dropped_state.read_filter_items)
                .into_iter()
                .chain(std::mem::take(&mut dropped_state.write_filter_items))
            {
                stream_filter.abandon_filter();
            }
        }
    }
}

/// The streams with filters freed without `fclose()`, for the engine to
/// finish.
pub fn take_dropped_stream_items() -> Vec<DroppedStream> {
    let taken_items = PENDING_DROPPED_STREAMS
        .try_with(|pending_streams| {
            pending_streams
                .try_borrow_mut()
                .map(|mut pending_streams| std::mem::take(&mut *pending_streams))
                .unwrap_or_default()
        })
        .unwrap_or_default();
    refresh_stream_work();
    taken_items
}

/// Queues a native backend for the engine to close with a context, as it
/// finishes a dropped stream: for an extension's data freed while its
/// closing still has to run PHP code or report warnings (a `ZipArchive`
/// freed while open writes its archive, calling its progress callbacks).
/// A backend the engine never gets to is dropped without
/// [`NativeStreamBackend::close_native`].
pub fn defer_native_close(stream_backend: Box<dyn NativeStreamBackend>) {
    let php_stream = PhpStream::create_stream(
        StreamBackend::NativeStream(stream_backend),
        StreamShape {
            mode_text: Vec::new(),
            wrapper_type: None,
            stream_type: "",
            uri_text: None,
        },
    );
    let dropped_stream = DroppedStream {
        dropped_state: Some(php_stream.stream_state.into_inner()),
        release_task: None,
    };
    let _ = PENDING_DROPPED_STREAMS.try_with(|pending_streams| {
        if let Ok(mut pending_streams) = pending_streams.try_borrow_mut() {
            pending_streams.push(dropped_stream);
        }
    });
    note_stream_work();
}

/// At the end of the request (php-src's `zend_close_rsrc_list()`): the
/// streams still open that have filters, or that an extension's wrapper
/// opened, close, newest first, so they flush.
pub fn close_filtered_streams(native_context: &mut dyn NativeContext) {
    let mut resource_items = nphp_runtime::php_resource::collect_live_resource_items();
    resource_items
        .sort_by_key(|resource_handle| std::cmp::Reverse(resource_handle.get_resource_id()));
    for resource_handle in resource_items {
        if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle)
            && (php_stream.has_stream_filters() || php_stream.is_native_stream())
            && !php_stream.is_stream_busy()
        {
            close_stream_resource(native_context, &resource_handle);
        }
    }
}

/// Whether a user stream freed without `fclose()` is waiting for its
/// wrapper method to be called.
#[inline]
pub fn has_pending_user_closes() -> bool {
    HAS_STREAM_WORK.get()
}

/// The wrapper methods of user streams freed without `fclose()`, for the
/// engine to call (with pending destructors).
pub fn take_pending_user_closes() -> Vec<(ObjectHandle, &'static str)> {
    let taken_items = PENDING_USER_CLOSES
        .try_with(|pending_closes| {
            pending_closes
                .try_borrow_mut()
                .map(|mut pending_closes| std::mem::take(&mut *pending_closes))
                .unwrap_or_default()
        })
        .unwrap_or_default();
    refresh_stream_work();
    taken_items
}

impl StreamState {
    /// What the stream holds while an operation has taken its state out:
    /// what `stream_get_meta_data()` and `ftell()` read stays.
    fn create_busy_state(source_state: &StreamState) -> StreamState {
        StreamState {
            stream_backend: StreamBackend::BusyStream,
            mode_text: source_state.mode_text.clone(),
            wrapper_type: source_state.wrapper_type,
            stream_type: source_state.stream_type,
            uri_text: source_state.uri_text.clone(),
            stream_context: source_state.stream_context.clone(),
            enclosed_resource: None,
            own_meta: source_state.own_meta.clone(),
            is_eof: source_state.is_eof,
            stream_position: source_state.stream_position,
            read_buffer: Vec::new(),
            read_offset: 0,
            is_unbuffered: source_state.is_unbuffered,
            is_unseekable: true,
            is_blocking: source_state.is_blocking,
            chunk_size: source_state.chunk_size,
            was_written: false,
            opened_path: None,
            own_resource: source_state.own_resource.clone(),
            read_filter_items: Vec::new(),
            write_filter_items: Vec::new(),
            has_fatal_error: source_state.has_fatal_error,
            wrapper_value: source_state.wrapper_value.clone(),
            has_buffered_data: false,
            close_hook: None,
        }
    }

    fn has_filter_items(&self) -> bool {
        !self.read_filter_items.is_empty() || !self.write_filter_items.is_empty()
    }

    fn get_buffered_count(&self) -> usize {
        self.read_buffer.len() - self.read_offset
    }

    fn is_seekable(&self) -> bool {
        self.has_seek_operation() && !self.is_unseekable
    }

    fn has_seek_operation(&self) -> bool {
        if let StreamBackend::NativeStream(native_backend) = &self.stream_backend {
            return native_backend.can_seek_native();
        }
        matches!(
            self.stream_backend,
            StreamBackend::PlainFile(_)
                | StreamBackend::MemoryBuffer(_)
                | StreamBackend::StandardInput(_)
                | StreamBackend::StandardOutput
                | StreamBackend::StandardError
                | StreamBackend::RequestInput(_)
                | StreamBackend::DirectoryListing(_)
                | StreamBackend::UserStream(_)
                | StreamBackend::UserDirectory(_)
                | StreamBackend::DescriptorPipe(_)
                | StreamBackend::NativeStream(_)
        )
    }

    /// After opening for appending: the position is the end.
    fn refresh_append_position(&mut self, native_context: &mut dyn NativeContext) {
        if !self.is_seekable() {
            return;
        }
        if let Some(new_position) = self.seek_backend(native_context, 0, SEEK_CUR) {
            self.stream_position = new_position;
        }
    }

    /// php-src's `_php_stream_read()`.
    fn read_buffered(
        &mut self,
        native_context: &mut dyn NativeContext,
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
            self.has_buffered_data = !read_bytes.is_empty();
            let taken_count = if self.read_filter_items.is_empty()
                && (self.is_unbuffered || self.chunk_size == 1)
            {
                let mut chunk_bytes = vec![0; wanted_length];
                match self.read_backend(native_context, &mut chunk_bytes, notice_items) {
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
                if !self.fill_read_buffer(native_context, wanted_length, notice_items) {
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
        self.has_buffered_data = false;
        if !read_bytes.is_empty() {
            self.stream_position += read_bytes.len() as i64;
        }
        Some(read_bytes)
    }

    /// php-src's `_php_stream_fill_read_buffer()`: without filters, reads
    /// one chunk when fewer than `wanted_length` bytes are buffered. False
    /// when the read failed.
    fn fill_read_buffer(
        &mut self,
        native_context: &mut dyn NativeContext,
        wanted_length: usize,
        notice_items: &mut Vec<StreamNotice>,
    ) -> bool {
        if !self.read_filter_items.is_empty() {
            return self.fill_filtered_buffer(native_context, wanted_length, notice_items);
        }
        if self.get_buffered_count() >= wanted_length {
            return true;
        }
        if self.read_offset > 0 {
            self.read_buffer.drain(..self.read_offset);
            self.read_offset = 0;
        }
        let mut chunk_bytes = vec![0; self.chunk_size.max(1)];
        match self.read_backend(native_context, &mut chunk_bytes, notice_items) {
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
        native_context: &mut dyn NativeContext,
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
                if !self.fill_read_buffer(native_context, wanted_length, notice_items) {
                    if self.has_fatal_error {
                        return None;
                    }
                    if self.is_eof {
                        break;
                    }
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
        native_context: &mut dyn NativeContext,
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
            if !self.fill_read_buffer(native_context, before_count + 1, notice_items)
                && self.has_fatal_error
            {
                return None;
            }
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

    /// php-src's `_php_stream_write()`: through the write filters, if
    /// any. What a filtered write gives back is what the first filter
    /// consumed.
    fn write_buffered(
        &mut self,
        native_context: &mut dyn NativeContext,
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
        if self.write_filter_items.is_empty() {
            let write_result = self.write_buffer_bytes(native_context, written_bytes, notice_items);
            if write_result.is_some_and(|written_count| written_count > 0) {
                self.was_written = true;
            }
            return write_result;
        }
        let consumed_count = self.write_filtered(
            native_context,
            Some(written_bytes),
            stream_filter::FILTER_FLAG_NORMAL,
            notice_items,
        );
        if consumed_count != Some(0) {
            self.was_written = true;
        }
        // php-src gives the count back as a size; a negative one is -1.
        consumed_count.and_then(|consumed_count| usize::try_from(consumed_count).ok())
    }

    /// php-src's `_php_stream_write_buffer()`.
    fn write_buffer_bytes(
        &mut self,
        native_context: &mut dyn NativeContext,
        written_bytes: &[u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        // Write where the script is, not where the read-ahead got to.
        if self.is_seekable() && self.get_buffered_count() > 0 {
            self.read_buffer.clear();
            self.read_offset = 0;
            if let Some(new_position) =
                self.seek_backend(native_context, self.stream_position, SEEK_SET)
            {
                self.stream_position = new_position;
            }
        }
        let mut written_count = 0;
        while written_count < written_bytes.len() {
            match self.write_backend(
                native_context,
                &written_bytes[written_count..],
                notice_items,
            ) {
                Some(chunk_count) if chunk_count > 0 => {
                    written_count += chunk_count;
                    self.stream_position += chunk_count as i64;
                }
                // php-src gives a first write's 0 or -1 back as it is.
                Some(_) => break,
                None => {
                    if written_count == 0 {
                        return None;
                    }
                    break;
                }
            }
        }
        Some(written_count)
    }

    /// php-src's `_php_stream_flush()`: what the write filters hold goes
    /// out ("closing" when the stream closes), then the backend flushes.
    fn flush_state(
        &mut self,
        native_context: &mut dyn NativeContext,
        is_closing: bool,
        notice_items: &mut Vec<StreamNotice>,
    ) -> bool {
        if !self.write_filter_items.is_empty() && self.can_write_backend() {
            let filter_flags = if is_closing {
                stream_filter::FILTER_FLAG_FLUSH_CLOSE
            } else {
                stream_filter::FILTER_FLAG_FLUSH_INC
            };
            self.write_filtered(native_context, None, filter_flags, notice_items);
        }
        self.was_written = false;
        match &mut self.stream_backend {
            StreamBackend::RequestInput(_) => false,
            StreamBackend::UserStream(user_stream) => {
                user_wrapper::flush_user_stream(native_context, user_stream)
            }
            StreamBackend::NativeStream(native_backend) => {
                native_backend.flush_native(native_context)
            }
            _ => true,
        }
    }

    /// php-src's `_php_stream_seek()`.
    fn seek_stream(
        &mut self,
        native_context: &mut dyn NativeContext,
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
                    self.has_fatal_error = false;
                    return true;
                }
                SEEK_SET
                    if seek_offset > self.stream_position
                        && seek_offset <= self.stream_position + buffered_count =>
                {
                    self.read_offset += (seek_offset - self.stream_position) as usize;
                    self.stream_position = seek_offset;
                    self.is_eof = false;
                    self.has_fatal_error = false;
                    return true;
                }
                _ => {}
            }
        }
        if self.is_seekable() {
            if !self.write_filter_items.is_empty() {
                self.flush_state(native_context, false, notice_items);
            }
            match seek_whence {
                SEEK_CUR => {
                    seek_offset = self.stream_position.saturating_add(seek_offset);
                    seek_whence = SEEK_SET;
                }
                SEEK_SET if seek_offset < 0 => return false,
                _ => {}
            }
            let seek_result = self.seek_backend(native_context, seek_offset, seek_whence);
            if let Some(new_position) = seek_result {
                self.stream_position = new_position;
                self.is_eof = false;
                self.has_fatal_error = false;
            }
            // A user stream without `stream_seek()` turns out not to seek:
            // it goes on to the emulation below, with the offset already
            // made absolute, as in php-src.
            if !self.is_unseekable || seek_result.is_some() {
                self.read_buffer.clear();
                self.read_offset = 0;
                return seek_result.is_some();
            }
        }
        // Emulate a forward seek with reads.
        if seek_whence == SEEK_CUR && seek_offset >= 0 {
            let mut remaining_count = seek_offset as usize;
            while remaining_count > 0 {
                match self.read_buffered(native_context, remaining_count.min(1024), notice_items) {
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
        native_context: &mut dyn NativeContext,
        read_buffer: &mut [u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        let requested_count = read_buffer.len();
        let has_buffered_data = self.has_buffered_data || self.get_buffered_count() > 0;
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
            StreamBackend::DescriptorPipe(descriptor_pipe)
                if descriptor_pipe.socket_timeout.is_some() =>
            {
                let was_eof = self.is_eof;
                let mut read_result = descriptor_pipe.read_socket(
                    read_buffer,
                    &mut self.is_blocking,
                    has_buffered_data,
                    &mut self.is_eof,
                    notice_items,
                );
                if let Some(crypto_layer) = descriptor_pipe.crypto_layer.as_mut()
                    && crypto_layer.take_reneg_callback_due()
                {
                    // php-src's `php_openssl_limit_handshake_reneg()`: the
                    // callback gets the stream; unless it returns true,
                    // the connection is shut down.
                    let callback_value = find_context_option(
                        self.stream_context.as_ref(),
                        b"ssl",
                        b"reneg_limit_callback",
                    );
                    let stream_value = self
                        .own_resource
                        .upgrade_handle()
                        .map_or(PhpValue::Null, PhpValue::Resource);
                    let keeps_connection = match callback_value {
                        Some(callback_value) => {
                            match native_context.call_value(&callback_value, vec![stream_value]) {
                                Ok(callback_result) => {
                                    matches!(callback_result, PhpValue::Bool(true))
                                }
                                Err(native_error) => {
                                    native_context.keep_pending_error(native_error);
                                    false
                                }
                            }
                        }
                        None => false,
                    };
                    crypto_layer.finish_reneg_callback(keeps_connection);
                    if !keeps_connection {
                        // SAFETY: shuts the stream's own socket down.
                        unsafe { libc::shutdown(descriptor_pipe.file_descriptor, libc::SHUT_RDWR) };
                        self.is_eof = true;
                        read_result = Some(0);
                    }
                }
                // php-src's socket reads count the progress of a URL
                // wrapper's context, and its end.
                match read_result {
                    Some(0) if self.is_eof && !was_eof => {
                        notify_progress_end(native_context, self.stream_context.as_ref())
                    }
                    Some(read_count) if read_count > 0 => notify_progress_step(
                        native_context,
                        self.stream_context.as_ref(),
                        read_count as i64,
                    ),
                    _ => {}
                }
                read_result
            }
            StreamBackend::DescriptorPipe(descriptor_pipe) => {
                descriptor_pipe.read_descriptor(read_buffer, &mut self.is_eof, notice_items)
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
            StreamBackend::UserStream(user_stream) => {
                let (read_bytes, is_eof) =
                    user_wrapper::read_user_stream(native_context, user_stream, requested_count);
                if is_eof {
                    self.is_eof = true;
                }
                let read_bytes = read_bytes?;
                read_buffer[..read_bytes.len()].copy_from_slice(&read_bytes);
                Some(read_bytes.len())
            }
            StreamBackend::NativeStream(native_backend) => {
                let (read_result, is_eof) = native_backend.read_native(native_context, read_buffer);
                if is_eof {
                    self.is_eof = true;
                }
                read_result
            }
            // php-src would run the user method again; nphp's stream is
            // busy and reads as empty.
            StreamBackend::BusyStream => Some(0),
            StreamBackend::DirectoryListing(_)
            | StreamBackend::UserDirectory(_)
            | StreamBackend::ClosedStream => None,
        }
    }

    fn can_write_backend(&self) -> bool {
        !matches!(
            self.stream_backend,
            StreamBackend::DirectoryListing(_)
                | StreamBackend::UserDirectory(_)
                | StreamBackend::BusyStream
                | StreamBackend::ClosedStream
        )
    }

    /// The backend's write: bytes written, `None` for -1.
    fn write_backend(
        &mut self,
        native_context: &mut dyn NativeContext,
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
            StreamBackend::DescriptorPipe(descriptor_pipe)
                if descriptor_pipe.socket_timeout.is_some() =>
            {
                descriptor_pipe.write_socket(written_bytes, &mut self.is_blocking, notice_items)
            }
            StreamBackend::DescriptorPipe(descriptor_pipe) => {
                descriptor_pipe.write_descriptor(written_bytes, notice_items)
            }
            StreamBackend::RequestInput(_) => None,
            StreamBackend::ScriptOutput => native_context
                .write_output(written_bytes)
                .then_some(written_bytes.len()),
            StreamBackend::StandardOutput => native_context
                .write_standard_output(written_bytes)
                .then_some(written_bytes.len()),
            StreamBackend::StandardError => native_context
                .write_standard_error(written_bytes)
                .then_some(written_bytes.len()),
            StreamBackend::UserStream(user_stream) => {
                user_wrapper::write_user_stream(native_context, user_stream, written_bytes)
            }
            StreamBackend::NativeStream(native_backend) => {
                native_backend.write_native(native_context, written_bytes)
            }
            StreamBackend::DirectoryListing(_)
            | StreamBackend::UserDirectory(_)
            | StreamBackend::BusyStream
            | StreamBackend::ClosedStream => None,
        }
    }

    /// The backend's seek: the new position, `None` for -1.
    fn seek_backend(
        &mut self,
        native_context: &mut dyn NativeContext,
        seek_offset: i64,
        seek_whence: i64,
    ) -> Option<i64> {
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
            StreamBackend::UserStream(user_stream) => {
                match user_wrapper::seek_user_stream(
                    native_context,
                    user_stream,
                    seek_offset,
                    seek_whence,
                ) {
                    Ok(new_position) => new_position,
                    Err(()) => {
                        self.is_unseekable = true;
                        None
                    }
                }
            }
            StreamBackend::UserDirectory(user_stream) => {
                user_wrapper::call_user_method(
                    native_context,
                    user_stream,
                    "dir_rewinddir",
                    Vec::new(),
                );
                Some(0)
            }
            StreamBackend::NativeStream(native_backend) => {
                native_backend.seek_native(native_context, seek_offset, seek_whence)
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
    /// A user wrapper's stream (php-src's `php_stream_userspace_ops`).
    UserStream(user_wrapper::UserStream),
    /// A user wrapper's directory (`php_stream_userspace_dir_ops`).
    UserDirectory(user_wrapper::UserStream),
    /// A pipe of `proc_open()` or `popen()` (php-src's stdio ops on a
    /// descriptor).
    DescriptorPipe(pipe_stream::DescriptorPipe),
    /// An extension's stream.
    NativeStream(Box<dyn NativeStreamBackend>),
    /// While an operation has taken the state out.
    BusyStream,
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
#[derive(Clone)]
enum WrapperKind {
    PlainFiles,
    PhpWrapper,
    DataWrapper,
    NativeWrapper(&'static NativeWrapperEntry),
    UserWrapper(UserWrapperClass),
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
    /// A user wrapper's method threw: no warning (php-src shows none while
    /// an exception is pending).
    SilentFailure,
}

/// php-src's `php_stream_locate_url_wrapper()`: the wrapper and the path
/// it opens (`file:///x` opens `/x`). A protocol nobody registered warns
/// and falls back to the `file` wrapper, which a user class may have
/// taken over.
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
    let mut protocol_name = has_scheme.then(|| &path_bytes[..scheme_length]);
    let mut found_kind = None;
    if let Some(wanted_name) = protocol_name {
        found_kind = read_stream_registry(native_context).find_wrapper_kind(wanted_name);
        if found_kind.is_none() {
            let wrapper_name = &wanted_name[..wanted_name.len().min(31)];
            native_context.report_warning(&format!(
                "Unable to find the wrapper \"{}\" - did you forget to enable it when you configured PHP?",
                PhpString::from(wrapper_name).convert_to_lossy_text()
            ));
            protocol_name = None;
        }
    }
    let is_file_protocol = protocol_name.is_some_and(|protocol_name| {
        protocol_name.len() <= 4
            && b"file"[..protocol_name.len()].eq_ignore_ascii_case(protocol_name)
    });
    if protocol_name.is_some() && !is_file_protocol {
        return (
            found_kind.unwrap_or(WrapperKind::NoWrapper),
            path_bytes.to_vec(),
        );
    }
    let mut open_path = path_bytes.to_vec();
    if is_file_protocol {
        let is_localhost =
            path_bytes.len() >= 17 && path_bytes[..17].eq_ignore_ascii_case(b"file://localhost/");
        let after_slashes = scheme_length + 3;
        if !is_localhost && after_slashes < path_bytes.len() && path_bytes[after_slashes] != b'/' {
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
        open_path = path_bytes[open_start..].to_vec();
    }
    match found_kind
        .filter(|_| is_file_protocol)
        .or_else(|| read_stream_registry(native_context).find_wrapper_kind(b"file"))
    {
        Some(wrapper_kind) => (wrapper_kind, open_path),
        None => {
            if report_errors {
                native_context
                    .report_warning("file:// wrapper is disabled in the server configuration");
            }
            (WrapperKind::NoWrapper, open_path)
        }
    }
}

/// The request's stream registry.
fn read_stream_registry(native_context: &mut dyn NativeContext) -> &mut StreamRegistry {
    native_context
        .get_extension_state()
        .get_state::<StreamRegistry>()
}

/// Opens through an extension's wrapper, which doesn't warn itself (php-src's
/// `php_stream_open_wrapper_ex()` takes `REPORT_ERRORS` off): a failure is
/// "operation failed".
fn open_native_url(
    native_context: &mut dyn NativeContext,
    wrapper_entry: &'static NativeWrapperEntry,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<PhpStream, WrapperFailure> {
    let quiet_flag = StreamOpenFlag {
        report_errors: false,
        ..open_flag
    };
    read_stream_registry(native_context)
        .logged_error_items
        .clear();
    let open_result = (wrapper_entry.open_stream)(
        native_context,
        path_bytes,
        mode_bytes,
        quiet_flag,
        stream_context,
    );
    let logged_errors = take_logged_errors(native_context);
    match open_result {
        Ok(Some(mut stream_opening)) => {
            let opened_path = stream_opening.opened_path.take();
            let php_stream = create_native_stream(
                stream_opening,
                mode_bytes,
                Some(wrapper_entry.wrapper_label),
                None,
            );
            php_stream.stream_state.borrow_mut().opened_path = opened_path;
            Ok(php_stream)
        }
        Ok(None) => Err(match logged_errors {
            Some(logged_errors) => WrapperFailure::DisplayedMessage(logged_errors),
            None => WrapperFailure::OperationFailure,
        }),
        Err(native_error) => Err(WrapperFailure::ThrownError(native_error)),
    }
}

/// A "stream" resource of a stream an extension opened itself, not through
/// `fopen()` (`gzopen()`: php-src's stream then has no wrapper and no
/// `uri`).
pub fn register_native_stream(
    stream_opening: NativeStreamOpening,
    mode_bytes: &[u8],
) -> ResourceHandle {
    register_stream_resource(create_native_stream(stream_opening, mode_bytes, None, None))
}

/// [`register_native_stream`] for a stream that has a `uri` of its own
/// (php-src's `orig_path` set by the extension: `ZipArchive::getStream()`
/// gives the entry's name).
pub fn register_named_native_stream(
    stream_opening: NativeStreamOpening,
    mode_bytes: &[u8],
    uri_bytes: &[u8],
) -> ResourceHandle {
    register_stream_resource(create_native_stream(
        stream_opening,
        mode_bytes,
        None,
        Some(uri_bytes.to_vec()),
    ))
}

fn create_native_stream(
    stream_opening: NativeStreamOpening,
    mode_bytes: &[u8],
    wrapper_type: Option<&'static str>,
    uri_text: Option<Vec<u8>>,
) -> PhpStream {
    let php_stream = PhpStream::create_stream(
        StreamBackend::NativeStream(stream_opening.stream_backend),
        StreamShape {
            mode_text: mode_bytes.to_vec(),
            wrapper_type,
            stream_type: stream_opening.stream_type,
            uri_text,
        },
    );
    php_stream.stream_state.borrow_mut().is_unbuffered = stream_opening.is_unbuffered;
    php_stream
}

/// Opens through a user wrapper class (php-src's `user_wrapper_opener()`):
/// `stream_open()` gets the options php-src passes (`STREAM_USE_PATH`,
/// and `STREAM_OPEN_FOR_INCLUDE` for `include`).
fn open_user_url(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    open_path: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<PhpStream, WrapperFailure> {
    // `STREAM_OPEN_FOR_INCLUDE` and `STREAM_OPEN_FOR_ZEND_STREAM`.
    let open_options =
        i64::from(open_flag.use_include_path) | if open_flag.is_for_include { 0x10080 } else { 0 };
    let (user_stream, opened_path) = run_user_open(native_context, open_path, |native_context| {
        user_wrapper::open_user_stream(
            native_context,
            wrapper_class,
            open_path,
            mode_bytes,
            open_options,
            stream_context,
        )
    })?;
    let php_stream = PhpStream::create_stream(
        StreamBackend::UserStream(user_stream),
        StreamShape {
            mode_text: mode_bytes.to_vec(),
            wrapper_type: Some("user-space"),
            stream_type: "user-space",
            uri_text: None,
        },
    );
    php_stream.stream_state.borrow_mut().opened_path =
        opened_path.map(|opened_path| opened_path.get_byte_slice().to_vec());
    Ok(php_stream)
}

/// Opens an `include` through a user wrapper (php-src's
/// `php_stream_open_for_zend_ex()`): the stream and the path it is known
/// by (`stream_open()`'s opened path, or the path). `None` after the
/// open's warning. A URL wrapper is refused (`allow_url_include` is off).
pub fn open_include_stream(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Result<Option<(ResourceHandle, Vec<u8>)>, NativeError> {
    if let Some((wrapper_class, _)) = find_user_wrapper(native_context, path_bytes)
        && wrapper_class.is_url_wrapper
    {
        let scheme_length = path_bytes
            .iter()
            .position(|byte_value| *byte_value == b':')
            .unwrap_or(0);
        native_context.report_warning(&format!(
            "{}:// wrapper is disabled in the server configuration by allow_url_include=0",
            PhpString::from(&path_bytes[..scheme_length]).convert_to_lossy_text()
        ));
        return Ok(None);
    }
    let open_flag = StreamOpenFlag {
        use_include_path: true,
        report_errors: true,
        is_for_include: true,
        is_header_only: false,
    };
    let Some(resource_handle) = open_stream(native_context, path_bytes, b"rb", open_flag, None)?
    else {
        return Ok(None);
    };
    let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) else {
        return Ok(None);
    };
    // php-src turns the read buffer off at once.
    php_stream.set_user_buffering(native_context, true, 0);
    let known_path = php_stream
        .stream_state
        .borrow()
        .opened_path
        .clone()
        .unwrap_or_else(|| path_bytes.to_vec());
    Ok(Some((resource_handle, known_path)))
}

/// Reads an `include`'s stream and closes it: `zend_stream_fixup()` reads
/// the size `fstat()` gives, or reads until the end when it gives none.
pub fn read_include_source(
    native_context: &mut dyn NativeContext,
    resource_handle: &ResourceHandle,
) -> Vec<u8> {
    let mut source_bytes = Vec::new();
    if let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) {
        let file_size = php_stream
            .read_metadata(native_context)
            .map_or(0, |file_metadata| file_metadata.file_size as usize);
        loop {
            let wanted_length = if file_size > 0 {
                if source_bytes.len() >= file_size {
                    break;
                }
                file_size - source_bytes.len()
            } else {
                4096
            };
            match php_stream.read_bytes(native_context, wanted_length) {
                Some(read_bytes) if !read_bytes.is_empty() => {
                    source_bytes.extend_from_slice(&read_bytes)
                }
                _ => break,
            }
        }
    }
    close_stream_resource(native_context, resource_handle);
    source_bytes
}

/// Runs a user wrapper's open, guarded against opening the same path
/// again from inside it ("infinite recursion prevented").
fn run_user_open<OpenedType>(
    native_context: &mut dyn NativeContext,
    open_path: &[u8],
    run_open: impl FnOnce(&mut dyn NativeContext) -> Result<OpenedType, user_wrapper::UserOpenFailure>,
) -> Result<OpenedType, WrapperFailure> {
    let stream_registry = read_stream_registry(native_context);
    if stream_registry.user_open_path.as_deref() == Some(open_path) {
        return Err(WrapperFailure::DisplayedMessage(
            "infinite recursion prevented".to_string(),
        ));
    }
    stream_registry.user_open_path = Some(open_path.to_vec());
    let open_result = run_open(native_context);
    read_stream_registry(native_context).user_open_path = None;
    open_result.map_err(|open_failure| match open_failure {
        user_wrapper::UserOpenFailure::LoggedMessage(message_text) => {
            WrapperFailure::DisplayedMessage(message_text)
        }
        user_wrapper::UserOpenFailure::OperationFailure => WrapperFailure::OperationFailure,
        user_wrapper::UserOpenFailure::ThrownError => WrapperFailure::SilentFailure,
    })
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
    clear_stat_cache(native_context);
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
/// The request body for `php://input` (none from the command line, and
/// none for a `multipart/form-data` body, which PHP reads into `$_POST`
/// and `$_FILES` instead).
fn read_request_body(native_context: &mut dyn NativeContext) -> Vec<u8> {
    let sapi_state = native_context
        .get_extension_state()
        .get_state::<crate::sapi_request::SapiState>()
        .clone();
    let sapi_request = &sapi_state.sapi_request;
    if sapi_request
        .content_type
        .to_ascii_lowercase()
        .starts_with(b"multipart/form-data")
    {
        return Vec::new();
    }
    sapi_request.request_body.clone()
}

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
                content_bytes: read_request_body(native_context),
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
        _ => {
            native_context.report_warning("Invalid php:// URL specified");
            Err(WrapperFailure::OperationFailure)
        }
    }
}

/// `php://filter/read=a|b/write=c/d/resource=<url>` (php-src's filter
/// branch of `php_stream_url_wrap_php()`): the stream of `<url>`, with
/// the filters on its read chain, write chain, or (with no `read=` or
/// `write=`) the chains its mode uses. `filter_spec` is what follows
/// `php://filter/`.
fn open_filter_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    filter_spec: &[u8],
    mode_bytes: &[u8],
    open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<ResourceHandle>, NativeError> {
    let spec_bytes = [b"/".as_slice(), filter_spec].concat();
    let Some(resource_index) = find_subslice(&spec_bytes, b"/resource=") else {
        return Err(NativeError::create_throw(
            "Error",
            "No URL resource specified",
        ));
    };
    let inner_flag = StreamOpenFlag {
        report_errors: false,
        ..open_flag
    };
    let inner_result = open_stream(
        native_context,
        &spec_bytes[resource_index + 10..],
        mode_bytes,
        inner_flag,
        stream_context,
    );
    let resource_handle = match inner_result {
        Ok(Some(resource_handle)) => resource_handle,
        Ok(None) => {
            if open_flag.report_errors {
                report_path_warning(
                    native_context,
                    path_bytes,
                    "Failed to open stream: operation failed",
                );
            }
            return Ok(None);
        }
        Err(native_error) => return Err(native_error),
    };
    let php_stream =
        PhpStream::find_resource_stream(&resource_handle).expect("the stream was just opened");
    {
        let mut state_guard = php_stream.stream_state.borrow_mut();
        state_guard.uri_text = Some(path_bytes.to_vec());
        state_guard.wrapper_type = Some("PHP");
    }
    let has_mode = |mode_letters: &[u8]| {
        mode_bytes
            .iter()
            .any(|mode_byte| mode_letters.contains(mode_byte))
    };
    let (mode_reads, mode_writes) = (has_mode(b"r+"), has_mode(b"w+a"));
    // php-src ends the filter list by writing a NUL over the "/" of
    // "/resource=" and reads the list from the byte after the leading
    // "/". In `php://filter/resource=x` that NUL is the leading "/"
    // itself, so PHP reads the whole rest of the URL as filters.
    let filter_spec_bytes = match resource_index {
        0 => spec_bytes.get(1..).unwrap_or_default(),
        _ => &spec_bytes[1..resource_index],
    };
    for spec_part in filter_spec_bytes
        .split(|spec_byte| *spec_byte == b'/')
        .filter(|spec_part| !spec_part.is_empty())
    {
        let (filter_list, is_read, is_write) =
            if spec_part.len() >= 5 && spec_part[..5].eq_ignore_ascii_case(b"read=") {
                (&spec_part[5..], true, false)
            } else if spec_part.len() >= 6 && spec_part[..6].eq_ignore_ascii_case(b"write=") {
                (&spec_part[6..], false, true)
            } else {
                (spec_part, mode_reads, mode_writes)
            };
        for filter_name in filter_list
            .split(|list_byte| *list_byte == b'|')
            .filter(|filter_name| !filter_name.is_empty())
        {
            let filter_name = decode_form_bytes(filter_name);
            for (is_wanted, is_read_chain) in [(is_read, true), (is_write, false)] {
                if !is_wanted {
                    continue;
                }
                match create_stream_filter(native_context, &filter_name, None) {
                    Some(stream_filter) => {
                        php_stream.attach_stream_filter(
                            native_context,
                            &stream_filter,
                            is_read_chain,
                            true,
                        );
                    }
                    None => native_context.report_warning(&format!(
                        "Unable to create filter ({})",
                        String::from_utf8_lossy(&filter_name)
                    )),
                }
            }
        }
    }
    Ok(Some(resource_handle))
}

/// php-src's `php_url_decode()`: `%XX` escapes, and `+` for a space.
fn decode_form_bytes(encoded_bytes: &[u8]) -> Vec<u8> {
    let spaced_bytes: Vec<u8> = encoded_bytes
        .iter()
        .map(|encoded_byte| {
            if *encoded_byte == b'+' {
                b' '
            } else {
                *encoded_byte
            }
        })
        .collect();
    decode_url_bytes(&spaced_bytes)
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

/// A socket's timeout from seconds and microseconds (php-src's
/// `struct timeval`): `None` (forever) for -1 seconds, and for any time
/// below zero, which php-src's `poll()` also waits on forever.
pub fn make_socket_duration(
    timeout_seconds: i64,
    timeout_microseconds: i64,
) -> Option<std::time::Duration> {
    let total_micros = i128::from(timeout_seconds) * 1_000_000 + i128::from(timeout_microseconds);
    if timeout_seconds == -1 || total_micros < 0 {
        return None;
    }
    Some(std::time::Duration::from_micros(
        u64::try_from(total_micros).unwrap_or(u64::MAX),
    ))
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
