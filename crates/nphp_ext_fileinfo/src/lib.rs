//! PHP's `fileinfo` extension, ported from php-src's `ext/fileinfo`
//! (PHP 8.5.13, `fileinfo.c`) on the libmagic it bundles
//! (`nphp_libmagic_sys`): the `finfo` class, `finfo_open()`,
//! `finfo_file()`, `finfo_buffer()`, `finfo_set_flags()`,
//! `finfo_close()` and `mime_content_type()`.
//!
//! libmagic reads files through nphp's streams (`finfo_file()` opens the
//! path as php-src does, wrappers included) and a magic database file
//! through them too; the host callbacks below give libmagic's PHP shim
//! the context of the function that is running.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Once;

use nphp_ext_api::php_stream::{self, PhpStream, StreamOpenFlag};
use nphp_ext_api::{
    DiagnosticLevel, ExtensionModule, FileMetadata, NativeClass, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload,
    PhpString, PhpValue, ResourceHandle,
};
use nphp_libmagic_sys as magic;

/// The `fileinfo` extension.
pub static FILEINFO_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "fileinfo",
    extension_version: PHP_FILEINFO_VERSION,
    stub_source: include_str!("fileinfo.stub.php"),
    function_items: FILEINFO_FUNCTION_ITEMS,
    method_items: FILEINFO_METHOD_ITEMS,
    class_items: FILEINFO_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// `PHP_FILEINFO_VERSION`: the PHP version.
const PHP_FILEINFO_VERSION: &str = "8.5.13";

/// libmagic's `MAGIC_MIME_TYPE` (`FILEINFO_MIME_TYPE`).
const MAGIC_MIME_TYPE: c_int = 0x0000010;

const FILEINFO_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("finfo_open", run_finfo_open),
    ("finfo_close", run_finfo_close),
    ("finfo_set_flags", run_finfo_set_flags),
    ("finfo_file", run_finfo_file),
    ("finfo_buffer", run_finfo_buffer),
    ("mime_content_type", run_mime_content_type),
];

const FILEINFO_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("finfo", "__construct", run_finfo_construct),
    ("finfo", "file", run_finfo_file),
    ("finfo", "buffer", run_finfo_buffer),
    ("finfo", "set_flags", run_finfo_set_flags),
];

const FILEINFO_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "finfo",
    create_payload: Some(create_finfo_payload),
}];

/// The data of a `finfo` object: its libmagic handle (none before the
/// constructor ran, or after it failed).
struct FinfoPayload {
    magic_pointer: Cell<*mut magic::magic_set>,
}

impl FinfoPayload {
    fn replace_magic(&self, new_pointer: *mut magic::magic_set) {
        let old_pointer = self.magic_pointer.replace(new_pointer);
        if !old_pointer.is_null() {
            // SAFETY: the object owned the handle.
            unsafe { magic::magic_close(old_pointer) }
        }
    }
}

impl Drop for FinfoPayload {
    fn drop(&mut self) {
        self.replace_magic(std::ptr::null_mut());
    }
}

impl ObjectPayload for FinfoPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

fn create_finfo_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(FinfoPayload {
        magic_pointer: Cell::new(std::ptr::null_mut()),
    })
}

thread_local! {
    /// The function that is running a libmagic call, for the host
    /// callbacks.
    static RUNNING_CONTEXT: Cell<Option<NonNull<dyn NativeContext>>> = const { Cell::new(None) };
}

/// Makes the context available to the host callbacks during a libmagic
/// call, and gives the previous one back after.
struct ContextGuard {
    previous_context: Option<NonNull<dyn NativeContext>>,
}

impl ContextGuard {
    fn enter(native_context: &mut dyn NativeContext) -> Self {
        // SAFETY: only the lifetime is erased; the pointer is used while
        // the guard (in the same call) lives.
        let erased_context: NonNull<dyn NativeContext> = unsafe {
            std::mem::transmute::<NonNull<dyn NativeContext + '_>, NonNull<dyn NativeContext>>(
                NonNull::from(native_context),
            )
        };
        ensure_host_callbacks();
        Self {
            previous_context: RUNNING_CONTEXT
                .with(|running_context| running_context.replace(Some(erased_context))),
        }
    }
}

impl Drop for ContextGuard {
    fn drop(&mut self) {
        RUNNING_CONTEXT.with(|running_context| running_context.set(self.previous_context));
    }
}

/// Runs code with the context of the running libmagic call, if any.
fn with_running_context<ResultType>(
    default_result: ResultType,
    context_use: impl FnOnce(&mut dyn NativeContext) -> ResultType,
) -> ResultType {
    match RUNNING_CONTEXT.with(Cell::get) {
        // SAFETY: the guard keeps the context alive and unborrowed while
        // libmagic runs (the caller waits for libmagic).
        Some(mut context_pointer) => context_use(unsafe { context_pointer.as_mut() }),
        None => default_result,
    }
}

/// A stream libmagic reads, with whether the callbacks close it.
struct HostStream {
    resource_handle: ResourceHandle,
    php_stream: Rc<PhpStream>,
    is_owned: bool,
}

fn read_c_bytes(text_pointer: *const c_char) -> Vec<u8> {
    if text_pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: libmagic passes NUL-terminated strings.
    unsafe { CStr::from_ptr(text_pointer) }.to_bytes().to_vec()
}

unsafe extern "C" fn open_host_stream(path_pointer: *const c_char) -> *mut c_void {
    let path_bytes = read_c_bytes(path_pointer);
    with_running_context(std::ptr::null_mut(), |native_context| {
        let open_flag = StreamOpenFlag {
            report_errors: true,
            ..StreamOpenFlag::default()
        };
        match php_stream::open_stream(native_context, &path_bytes, b"rb", open_flag, None) {
            Ok(Some(resource_handle)) => match PhpStream::find_resource_stream(&resource_handle) {
                Some(php_stream) => Box::into_raw(Box::new(HostStream {
                    resource_handle,
                    php_stream,
                    is_owned: true,
                }))
                .cast(),
                None => std::ptr::null_mut(),
            },
            Ok(None) => std::ptr::null_mut(),
            Err(native_error) => {
                native_context.keep_pending_error(native_error);
                std::ptr::null_mut()
            }
        }
    })
}

unsafe extern "C" fn read_host_stream(
    host_pointer: *mut c_void,
    buffer_pointer: *mut c_char,
    byte_count: usize,
) -> isize {
    // SAFETY: a HostStream the callbacks made or the extension passed.
    let host_stream = unsafe { &*host_pointer.cast::<HostStream>() };
    with_running_context(-1, |native_context| {
        match host_stream
            .php_stream
            .read_bytes(native_context, byte_count)
        {
            Some(read_bytes) => {
                let copy_length = read_bytes.len().min(byte_count);
                // SAFETY: the buffer holds byte_count bytes.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        read_bytes.as_ptr(),
                        buffer_pointer.cast::<u8>(),
                        copy_length,
                    );
                }
                copy_length as isize
            }
            None => -1,
        }
    })
}

/// Fills a `stat` structure as `php_stream_stat()` does.
fn fill_stat_buffer(file_metadata: &FileMetadata, stat_pointer: *mut libc::stat) {
    // SAFETY: the caller's buffer is a zeroed `struct stat`.
    let stat_buffer = unsafe { &mut *stat_pointer };
    stat_buffer.st_mode = file_metadata.file_mode as libc::mode_t;
    stat_buffer.st_size = file_metadata.file_size as libc::off_t;
    stat_buffer.st_dev = file_metadata.device_id as libc::dev_t;
    stat_buffer.st_ino = file_metadata.inode_number as libc::ino_t;
    stat_buffer.st_nlink = file_metadata.link_count as libc::nlink_t;
    stat_buffer.st_uid = file_metadata.user_id;
    stat_buffer.st_gid = file_metadata.group_id;
    stat_buffer.st_rdev = file_metadata.special_device_id as libc::dev_t;
    stat_buffer.st_atime = file_metadata.access_time as libc::time_t;
    stat_buffer.st_mtime = file_metadata.modify_time as libc::time_t;
    stat_buffer.st_ctime = file_metadata.change_time as libc::time_t;
    stat_buffer.st_blksize = file_metadata.block_size as libc::blksize_t;
    stat_buffer.st_blocks = file_metadata.block_count as libc::blkcnt_t;
}

unsafe extern "C" fn stat_host_stream(
    host_pointer: *mut c_void,
    stat_pointer: *mut libc::stat,
) -> c_int {
    // SAFETY: a HostStream the callbacks made or the extension passed.
    let host_stream = unsafe { &*host_pointer.cast::<HostStream>() };
    with_running_context(-1, |native_context| {
        match host_stream.php_stream.read_metadata(native_context) {
            Some(file_metadata) => {
                fill_stat_buffer(&file_metadata, stat_pointer);
                0
            }
            None => -1,
        }
    })
}

unsafe extern "C" fn seek_host_stream(
    host_pointer: *mut c_void,
    seek_offset: i64,
    seek_whence: c_int,
) -> i64 {
    // SAFETY: a HostStream the callbacks made or the extension passed.
    let host_stream = unsafe { &*host_pointer.cast::<HostStream>() };
    with_running_context(-1, |native_context| {
        if host_stream
            .php_stream
            .seek_position(native_context, seek_offset, i64::from(seek_whence))
        {
            host_stream.php_stream.get_position()
        } else {
            -1
        }
    })
}

unsafe extern "C" fn check_host_descriptor(host_pointer: *mut c_void) -> c_int {
    // SAFETY: a HostStream the callbacks made or the extension passed.
    let host_stream = unsafe { &*host_pointer.cast::<HostStream>() };
    let meta_data = host_stream.php_stream.describe_meta_data();
    c_int::from(meta_data.wrapper_type == Some("plainfile") && meta_data.stream_type == "STDIO")
}

unsafe extern "C" fn close_host_stream(host_pointer: *mut c_void) {
    // SAFETY: the callbacks made it with Box::into_raw().
    let host_stream = unsafe { Box::from_raw(host_pointer.cast::<HostStream>()) };
    if host_stream.is_owned {
        with_running_context((), |native_context| {
            php_stream::close_stream_resource(native_context, &host_stream.resource_handle);
        });
    }
}

unsafe extern "C" fn stat_host_path(
    path_pointer: *const c_char,
    stat_pointer: *mut libc::stat,
) -> c_int {
    use std::os::unix::ffi::OsStrExt;
    let path_bytes = read_c_bytes(path_pointer);
    with_running_context(-1, |native_context| {
        let file_access = native_context.get_file_access();
        match file_access
            .read_file_metadata(Path::new(std::ffi::OsStr::from_bytes(&path_bytes)), true)
        {
            Ok(file_metadata) => {
                fill_stat_buffer(&file_metadata, stat_pointer);
                0
            }
            Err(_) => -1,
        }
    })
}

/// A directory libmagic lists (a folder of magic files).
struct HostDirectory {
    name_items: Vec<Vec<u8>>,
    next_index: usize,
}

unsafe extern "C" fn open_host_directory(path_pointer: *const c_char) -> *mut c_void {
    use std::os::unix::ffi::OsStrExt;
    let path_bytes = read_c_bytes(path_pointer);
    with_running_context(std::ptr::null_mut(), |native_context| {
        let file_access = native_context.get_file_access();
        match file_access
            .read_directory_listing(Path::new(std::ffi::OsStr::from_bytes(&path_bytes)))
        {
            Ok(name_items) => Box::into_raw(Box::new(HostDirectory {
                name_items,
                next_index: 0,
            }))
            .cast(),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

unsafe extern "C" fn read_host_directory(
    directory_pointer: *mut c_void,
    name_buffer: *mut c_char,
    buffer_size: usize,
) -> c_int {
    // SAFETY: a HostDirectory the callbacks made.
    let host_directory = unsafe { &mut *directory_pointer.cast::<HostDirectory>() };
    let Some(entry_name) = host_directory.name_items.get(host_directory.next_index) else {
        return 0;
    };
    host_directory.next_index += 1;
    let copy_length = entry_name.len().min(buffer_size.saturating_sub(1));
    // SAFETY: the buffer holds buffer_size bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(entry_name.as_ptr(), name_buffer.cast::<u8>(), copy_length);
        *name_buffer.add(copy_length) = 0;
    }
    1
}

unsafe extern "C" fn close_host_directory(directory_pointer: *mut c_void) {
    // SAFETY: the callbacks made it with Box::into_raw().
    drop(unsafe { Box::from_raw(directory_pointer.cast::<HostDirectory>()) });
}

unsafe extern "C" fn report_host_warning(message_pointer: *const c_char, message_length: usize) {
    // SAFETY: the shim passes message_length bytes.
    let message_bytes =
        unsafe { std::slice::from_raw_parts(message_pointer.cast::<u8>(), message_length) };
    let message_text = String::from_utf8_lossy(message_bytes).into_owned();
    with_running_context((), |native_context| {
        native_context.report_warning(&message_text)
    });
}

static HOST_CALLBACKS: magic::MagicHostCallbacks = magic::MagicHostCallbacks {
    open_stream: open_host_stream,
    read_stream: read_host_stream,
    stat_stream: stat_host_stream,
    seek_stream: seek_host_stream,
    has_descriptor: check_host_descriptor,
    close_stream: close_host_stream,
    stat_path: stat_host_path,
    open_directory: open_host_directory,
    read_directory: read_host_directory,
    close_directory: close_host_directory,
    report_warning: report_host_warning,
};

fn ensure_host_callbacks() {
    static CALLBACK_SETUP: Once = Once::new();
    // SAFETY: the callbacks are static.
    CALLBACK_SETUP.call_once(|| unsafe { magic::nphp_magic_set_host_callbacks(&HOST_CALLBACKS) });
}

/// The `finfo` object of a value.
fn find_finfo_payload(php_value: &PhpValue) -> Option<Rc<dyn ObjectPayload>> {
    let PhpValue::Object(finfo_object) = php_value.resolve_reference() else {
        return None;
    };
    let object_payload = finfo_object.get_native_payload()?;
    object_payload.as_any().downcast_ref::<FinfoPayload>()?;
    Some(object_payload)
}

fn read_magic_pointer(object_payload: &Rc<dyn ObjectPayload>) -> *mut magic::magic_set {
    object_payload
        .as_any()
        .downcast_ref::<FinfoPayload>()
        .map_or(std::ptr::null_mut(), |finfo_payload| {
            finfo_payload.magic_pointer.get()
        })
}

/// The object a function (its first argument) or a method (`$this`)
/// works on, and the index of the first argument after it.
fn find_finfo_target(
    native_context: &mut dyn NativeContext,
) -> (Option<Rc<dyn ObjectPayload>>, usize) {
    match native_context.get_this_object() {
        Some(this_object) => (find_finfo_payload(&PhpValue::Object(this_object)), 0),
        None => (find_finfo_payload(&native_context.read_argument(0)), 1),
    }
}

fn create_invalid_object_error() -> NativeError {
    NativeError::create_throw("Error", "Invalid finfo object")
}

/// A `ValueError` "must not contain any null bytes".
fn create_null_byte_error(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> NativeError {
    native_context.create_argument_error(
        "ValueError",
        parameter_index + 1,
        parameter_name,
        "must not contain any null bytes",
    )
}

/// `finfo_open()` and `finfo::__construct()`: `Ok(Some(handle))`, or
/// `Ok(None)` after the warning php-src gives.
fn open_magic(
    native_context: &mut dyn NativeContext,
    is_constructor: bool,
) -> Result<Option<*mut magic::magic_set>, NativeError> {
    let option_bits = native_context.read_int_argument(0);
    let database_path = native_context.read_optional_string_argument(1);
    if let Some(database_path) = &database_path
        && database_path.get_byte_slice().contains(&0)
    {
        return Err(create_null_byte_error(native_context, 1, "magic_database"));
    }
    if is_constructor
        && let Some(this_object) = native_context.get_this_object()
        && let Some(object_payload) = find_finfo_payload(&PhpValue::Object(this_object))
        && let Some(finfo_payload) = object_payload.as_any().downcast_ref::<FinfoPayload>()
    {
        finfo_payload.replace_magic(std::ptr::null_mut());
    }
    let database_text = match &database_path {
        Some(database_path) if !database_path.is_empty() => {
            let path_bytes = database_path.get_byte_slice();
            let mut absolute_bytes = Vec::new();
            if path_bytes[0] != b'/' {
                use std::os::unix::ffi::OsStrExt;
                if let Ok(current_path) = std::env::current_dir() {
                    absolute_bytes.extend_from_slice(current_path.as_os_str().as_bytes());
                    absolute_bytes.push(b'/');
                }
            }
            absolute_bytes.extend_from_slice(path_bytes);
            let Some(expanded_bytes) =
                nphp_ext_api::virtual_path::expand_virtual_path(&absolute_bytes)
            else {
                return Ok(None);
            };
            Some(CString::new(expanded_bytes).unwrap_or_default())
        }
        _ => None,
    };
    let _context_guard = ContextGuard::enter(native_context);
    // SAFETY: plain libmagic calls.
    let magic_pointer = unsafe { magic::nphp_magic_open(option_bits as c_int) };
    if magic_pointer.is_null() {
        native_context.report_warning(&format!("Invalid mode '{option_bits}'."));
        return Ok(None);
    }
    // SAFETY: plain libmagic call.
    let load_result = unsafe {
        magic::nphp_magic_load(
            magic_pointer,
            database_text
                .as_ref()
                .map_or(std::ptr::null(), |database_text| database_text.as_ptr()),
        )
    };
    if load_result == -1 {
        native_context.report_warning(&format!(
            "Failed to load magic database at \"{}\"",
            database_text
                .as_ref()
                .map_or("(null)".into(), |database_text| String::from_utf8_lossy(
                    database_text.as_bytes()
                ))
        ));
        // SAFETY: the handle isn't used after.
        unsafe { magic::magic_close(magic_pointer) };
        return Ok(None);
    }
    Ok(Some(magic_pointer))
}

/// `finfo_open()`.
fn run_finfo_open(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(magic_pointer) = open_magic(native_context, false)? else {
        return Ok(PhpValue::Bool(false));
    };
    let finfo_object = native_context.create_bare_object("finfo")?;
    attach_magic(&finfo_object, magic_pointer);
    Ok(PhpValue::Object(finfo_object))
}

fn attach_magic(finfo_object: &ObjectHandle, magic_pointer: *mut magic::magic_set) {
    if let Some(object_payload) = find_finfo_payload(&PhpValue::Object(finfo_object.clone()))
        && let Some(finfo_payload) = object_payload.as_any().downcast_ref::<FinfoPayload>()
    {
        finfo_payload.replace_magic(magic_pointer);
    } else {
        finfo_object.set_native_payload(Rc::new(FinfoPayload {
            magic_pointer: Cell::new(magic_pointer),
        }));
    }
}

/// `finfo::__construct()`: warnings become exceptions (php-src's
/// `EH_THROW`), and a failure without one throws "Constructor failed".
fn run_finfo_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let previous_class = native_context.replace_error_handling(Some("Exception"));
    let open_result = open_magic(native_context, true);
    native_context.replace_error_handling(previous_class.as_deref());
    match open_result? {
        Some(magic_pointer) => {
            if let Some(this_object) = native_context.get_this_object() {
                attach_magic(&this_object, magic_pointer);
            }
            Ok(PhpValue::Null)
        }
        None => Err(NativeError::create_throw("Exception", "Constructor failed")),
    }
}

/// `finfo_close()`: nothing since PHP 8.1.
fn run_finfo_close(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

/// `finfo_set_flags()` and `finfo::set_flags()`.
fn run_finfo_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (object_payload, first_index) = find_finfo_target(native_context);
    let option_bits = native_context.read_int_argument(first_index);
    let magic_pointer = object_payload
        .as_ref()
        .map_or(std::ptr::null_mut(), read_magic_pointer);
    if magic_pointer.is_null() {
        return Err(create_invalid_object_error());
    }
    // SAFETY: plain libmagic call.
    unsafe { magic::magic_setflags(magic_pointer, option_bits as c_int) };
    Ok(PhpValue::Bool(true))
}

/// Runs a libmagic call with the flags of the call set, as php-src does.
fn run_with_flags(
    magic_pointer: *mut magic::magic_set,
    option_bits: i64,
    magic_call: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    // SAFETY: plain libmagic calls.
    let old_flags = unsafe { magic::magic_getflags(magic_pointer) };
    if option_bits != 0 {
        // SAFETY: plain libmagic call.
        unsafe { magic::magic_setflags(magic_pointer, option_bits as c_int) };
    }
    let call_result = magic_call();
    if option_bits != 0 {
        // SAFETY: plain libmagic call.
        unsafe { magic::magic_setflags(magic_pointer, old_flags) };
    }
    call_result
}

fn report_identify_failure(
    native_context: &mut dyn NativeContext,
    magic_pointer: *mut magic::magic_set,
) {
    // SAFETY: plain libmagic calls.
    let (error_number, error_text) = unsafe {
        (
            magic::magic_errno(magic_pointer),
            read_c_bytes(magic::magic_error(magic_pointer)),
        )
    };
    native_context.report_warning(&format!(
        "Failed identify data {error_number}:{}",
        String::from_utf8_lossy(&error_text)
    ));
}

/// `magic_stream()` on a stream nphp opened.
fn identify_stream(
    native_context: &mut dyn NativeContext,
    magic_pointer: *mut magic::magic_set,
    resource_handle: &ResourceHandle,
    php_stream: &Rc<PhpStream>,
) -> Option<Vec<u8>> {
    let host_stream = Box::into_raw(Box::new(HostStream {
        resource_handle: resource_handle.clone(),
        php_stream: php_stream.clone(),
        is_owned: false,
    }));
    let identify_result = {
        let _context_guard = ContextGuard::enter(native_context);
        // SAFETY: the shim stream wraps the host stream for the call.
        unsafe {
            let shim_stream = magic::nphp_magic_wrap_stream(host_stream.cast());
            let type_pointer = magic::nphp_magic_stream(magic_pointer, shim_stream);
            magic::nphp_magic_release_stream(shim_stream);
            (!type_pointer.is_null()).then(|| read_c_bytes(type_pointer))
        }
    };
    // SAFETY: made above with Box::into_raw().
    drop(unsafe { Box::from_raw(host_stream) });
    if identify_result.is_none() {
        report_identify_failure(native_context, magic_pointer);
    }
    identify_result
}

/// php-src's `php_fileinfo_from_path()`.
fn identify_path(
    native_context: &mut dyn NativeContext,
    magic_pointer: *mut magic::magic_set,
    path_bytes: &[u8],
    stream_context: Option<ResourceHandle>,
) -> Result<Option<Vec<u8>>, NativeError> {
    let open_flag = StreamOpenFlag {
        report_errors: true,
        ..StreamOpenFlag::default()
    };
    let Some(resource_handle) =
        php_stream::open_stream(native_context, path_bytes, b"rb", open_flag, stream_context)?
    else {
        return Ok(None);
    };
    let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) else {
        return Ok(None);
    };
    let mut type_bytes = None;
    if let Some(file_metadata) = php_stream.read_metadata(native_context) {
        if file_metadata.file_mode & 0o170000 == 0o040000 {
            type_bytes = Some(b"directory".to_vec());
        } else {
            type_bytes =
                identify_stream(native_context, magic_pointer, &resource_handle, &php_stream);
        }
    }
    php_stream::close_stream_resource(native_context, &resource_handle);
    Ok(type_bytes)
}

/// `finfo_file()` and `finfo::file()`.
fn run_finfo_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let (object_payload, first_index) = find_finfo_target(native_context);
    let path_text = native_context.read_string_argument(first_index);
    let option_bits = native_context.read_int_argument(first_index + 1);
    if path_text.get_byte_slice().contains(&0) {
        return Err(create_null_byte_error(
            native_context,
            first_index,
            "filename",
        ));
    }
    let magic_pointer = object_payload
        .as_ref()
        .map_or(std::ptr::null_mut(), read_magic_pointer);
    if magic_pointer.is_null() {
        return Err(create_invalid_object_error());
    }
    if path_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            first_index + 1,
            "filename",
            "must not be empty",
        ));
    }
    let stream_context = php_stream::read_context_argument(native_context, first_index + 2, true)?;
    let mut path_error = None;
    let type_bytes = run_with_flags(magic_pointer, option_bits, || {
        match identify_path(
            native_context,
            magic_pointer,
            path_text.get_byte_slice(),
            stream_context,
        ) {
            Ok(type_bytes) => type_bytes,
            Err(native_error) => {
                path_error = Some(native_error);
                None
            }
        }
    });
    if let Some(native_error) = path_error {
        return Err(native_error);
    }
    Ok(match type_bytes {
        Some(type_bytes) => PhpValue::String(PhpString::from(type_bytes)),
        None => PhpValue::Bool(false),
    })
}

/// `finfo_buffer()` and `finfo::buffer()`.
fn run_finfo_buffer(native_context: &mut dyn NativeContext) -> NativeResult {
    let (object_payload, first_index) = find_finfo_target(native_context);
    let buffer_text = native_context.read_string_argument(first_index);
    let option_bits = native_context.read_int_argument(first_index + 1);
    if native_context.get_argument_count() == first_index + 3 {
        native_context.report_diagnostic(
            DiagnosticLevel::Deprecated,
            format!(
                "{}(): The $context parameter has no effect for finfo_buffer()",
                native_context.get_function_name()
            ),
        );
    }
    let magic_pointer = object_payload
        .as_ref()
        .map_or(std::ptr::null_mut(), read_magic_pointer);
    if magic_pointer.is_null() {
        return Err(create_invalid_object_error());
    }
    let buffer_bytes = buffer_text.get_byte_slice();
    let type_bytes = run_with_flags(magic_pointer, option_bits, || {
        let _context_guard = ContextGuard::enter(native_context);
        // SAFETY: plain libmagic call on the bytes.
        let type_pointer = unsafe {
            magic::nphp_magic_buffer(
                magic_pointer,
                buffer_bytes.as_ptr().cast(),
                buffer_bytes.len(),
            )
        };
        (!type_pointer.is_null()).then(|| read_c_bytes(type_pointer))
    });
    match type_bytes {
        Some(type_bytes) => Ok(PhpValue::String(PhpString::from(type_bytes))),
        None => {
            report_identify_failure(native_context, magic_pointer);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `mime_content_type()`.
fn run_mime_content_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_value = native_context.read_argument(0).resolve_reference();
    let mut stream_items = None;
    let mut path_bytes = None;
    match &argument_value {
        PhpValue::String(path_text) => {
            if path_text.is_empty() {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "filename",
                    "must not be empty",
                ));
            }
            if path_text.get_byte_slice().contains(&0) {
                return Err(native_context.create_argument_error(
                    "TypeError",
                    1,
                    "filename",
                    "must not contain any null bytes",
                ));
            }
            path_bytes = Some(path_text.get_byte_slice().to_vec());
        }
        PhpValue::Resource(_) => {
            stream_items = Some(php_stream::read_stream_argument(
                native_context,
                0,
                "filename",
            )?);
        }
        other_value => {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "filename",
                &format!(
                    "must be of type resource|string, {} given",
                    php_stream::describe_value_name(other_value)
                ),
            ));
        }
    }
    let magic_pointer = {
        let _context_guard = ContextGuard::enter(native_context);
        // SAFETY: plain libmagic call.
        unsafe { magic::nphp_magic_open(MAGIC_MIME_TYPE) }
    };
    if magic_pointer.is_null() {
        native_context.report_warning("Failed to load magic database");
        return Ok(PhpValue::Bool(false));
    }
    let load_result = {
        let _context_guard = ContextGuard::enter(native_context);
        // SAFETY: plain libmagic call.
        unsafe { magic::nphp_magic_load(magic_pointer, std::ptr::null()) }
    };
    struct MagicGuard(*mut magic::magic_set);
    impl Drop for MagicGuard {
        fn drop(&mut self) {
            // SAFETY: closed once.
            unsafe { magic::magic_close(self.0) }
        }
    }
    let _magic_guard = MagicGuard(magic_pointer);
    if load_result == -1 {
        report_identify_failure(native_context, magic_pointer);
        return Ok(PhpValue::Bool(false));
    }
    let type_bytes = if let Some(path_bytes) = path_bytes {
        let default_context = php_stream::ensure_default_context(native_context);
        identify_path(
            native_context,
            magic_pointer,
            &path_bytes,
            Some(default_context),
        )?
    } else if let Some((resource_handle, php_stream)) = stream_items {
        let saved_position = php_stream.get_position();
        php_stream.seek_position(native_context, 0, php_stream::SEEK_SET);
        let type_bytes =
            identify_stream(native_context, magic_pointer, &resource_handle, &php_stream);
        php_stream.seek_position(native_context, saved_position, php_stream::SEEK_SET);
        type_bytes
    } else {
        None
    };
    Ok(match type_bytes {
        Some(type_bytes) => PhpValue::String(PhpString::from(type_bytes)),
        None => PhpValue::Bool(false),
    })
}
