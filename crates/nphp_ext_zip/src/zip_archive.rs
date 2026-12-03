//! `ZipArchive`, ported from php-src's `php_zip.c`.
//!
//! An object owns a [`SharedArchive`] while an archive is open: php-src's
//! refcounted `php_zip_archive`, which streams from `getStream()` share,
//! so the libzip archive lives until the last of them is gone. The
//! properties (`numFiles`, `status`, ...) aren't stored: php-src's
//! property handlers compute them at each read, as the payload does here.

use std::cell::{Cell, RefCell};
use std::ffi::{c_double, c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::php_stream::{self, NativeStreamBackend, NativeStreamOpening};
use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, ObjectPayload, PhpArray, PhpString, PhpValue, make_string_value,
};
use nphp_libzip_sys as libzip;

use crate::zip_stream::ZipEntryStream;
use crate::{check_path_argument, create_empty_argument_error, make_c_text, read_c_text};
use nphp_ext_api::virtual_path::{MAX_PATH_LENGTH, expand_file_path, expand_virtual_path};

pub(crate) const ZIP_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("ZipArchive", "open", run_open),
    ("ZipArchive", "setPassword", run_set_password),
    ("ZipArchive", "close", run_close),
    ("ZipArchive", "count", run_count),
    ("ZipArchive", "getStatusString", run_get_status_string),
    ("ZipArchive", "clearError", run_clear_error),
    ("ZipArchive", "addEmptyDir", run_add_empty_dir),
    ("ZipArchive", "addFromString", run_add_from_string),
    ("ZipArchive", "addFile", run_add_file),
    ("ZipArchive", "replaceFile", run_replace_file),
    ("ZipArchive", "addGlob", run_add_glob),
    ("ZipArchive", "addPattern", run_add_pattern),
    ("ZipArchive", "renameIndex", run_rename_index),
    ("ZipArchive", "renameName", run_rename_name),
    ("ZipArchive", "setArchiveComment", run_set_archive_comment),
    ("ZipArchive", "getArchiveComment", run_get_archive_comment),
    ("ZipArchive", "setArchiveFlag", run_set_archive_flag),
    ("ZipArchive", "getArchiveFlag", run_get_archive_flag),
    ("ZipArchive", "setCommentIndex", run_set_comment_index),
    ("ZipArchive", "setCommentName", run_set_comment_name),
    ("ZipArchive", "setMtimeIndex", run_set_mtime_index),
    ("ZipArchive", "setMtimeName", run_set_mtime_name),
    ("ZipArchive", "getCommentIndex", run_get_comment_index),
    ("ZipArchive", "getCommentName", run_get_comment_name),
    ("ZipArchive", "deleteIndex", run_delete_index),
    ("ZipArchive", "deleteName", run_delete_name),
    ("ZipArchive", "statName", run_stat_name),
    ("ZipArchive", "statIndex", run_stat_index),
    ("ZipArchive", "locateName", run_locate_name),
    ("ZipArchive", "getNameIndex", run_get_name_index),
    ("ZipArchive", "unchangeArchive", run_unchange_archive),
    ("ZipArchive", "unchangeAll", run_unchange_all),
    ("ZipArchive", "unchangeIndex", run_unchange_index),
    ("ZipArchive", "unchangeName", run_unchange_name),
    ("ZipArchive", "extractTo", run_extract_to),
    ("ZipArchive", "getFromName", run_get_from_name),
    ("ZipArchive", "getFromIndex", run_get_from_index),
    ("ZipArchive", "getStreamIndex", run_get_stream_index),
    ("ZipArchive", "getStreamName", run_get_stream_name),
    ("ZipArchive", "getStream", run_get_stream),
    (
        "ZipArchive",
        "setExternalAttributesName",
        run_set_external_attributes_name,
    ),
    (
        "ZipArchive",
        "setExternalAttributesIndex",
        run_set_external_attributes_index,
    ),
    (
        "ZipArchive",
        "getExternalAttributesName",
        run_get_external_attributes_name,
    ),
    (
        "ZipArchive",
        "getExternalAttributesIndex",
        run_get_external_attributes_index,
    ),
    ("ZipArchive", "setCompressionName", run_set_compression_name),
    (
        "ZipArchive",
        "setCompressionIndex",
        run_set_compression_index,
    ),
    ("ZipArchive", "setEncryptionName", run_set_encryption_name),
    ("ZipArchive", "setEncryptionIndex", run_set_encryption_index),
    (
        "ZipArchive",
        "registerProgressCallback",
        run_register_progress_callback,
    ),
    (
        "ZipArchive",
        "registerCancelCallback",
        run_register_cancel_callback,
    ),
    (
        "ZipArchive",
        "isCompressionMethodSupported",
        run_is_compression_method_supported,
    ),
    (
        "ZipArchive",
        "isEncryptionMethodSupported",
        run_is_encryption_method_supported,
    ),
];

/// The properties php-src's handlers compute, in its order.
const HANDLER_PROPERTY_ITEMS: &[&str] = &[
    "lastId",
    "status",
    "statusSys",
    "numFiles",
    "filename",
    "comment",
];

/// `ZIP_FL_OPEN_FILE_NOW`: php-src's own flag for `addFile()`, which opens
/// the file at once.
const OPEN_FILE_NOW_FLAG: i64 = 1 << 30;

/// How much of an entry is read at a time.
const READ_CHUNK_SIZE: usize = 8192;

/// php-src's `php_zip_archive`: a libzip archive shared by the object and
/// the streams it opened, with what libzip reads until it closes the
/// archive (the `addFromString()` buffers) and the callbacks.
pub(crate) struct SharedArchive {
    /// The archive, null once closed.
    archive_pointer: Cell<*mut libzip::zip_t>,
    /// The `addFromString()` contents, which libzip reads when it writes.
    buffer_items: RefCell<Vec<Box<[u8]>>>,
    /// php-src's `archive->close`: `zip_close()` is running.
    is_closing: Cell<bool>,
    /// What libzip's callbacks get (their state pointer), which stays
    /// where it is while the archive is closed after its holders are gone.
    callback_hub: Rc<CallbackHub>,
}

/// The progress and cancel callbacks of an archive, and the context they
/// run in.
struct CallbackHub {
    progress_callback: RefCell<Option<PhpValue>>,
    cancel_callback: RefCell<Option<PhpValue>>,
    /// The context of the call that runs `zip_close()`; `None` outside it.
    callback_context: Cell<Option<*mut (dyn NativeContext + 'static)>>,
}

impl CallbackHub {
    /// Runs `zip_close()` (which calls the callbacks) with the context
    /// the callbacks need.
    fn close_with_context(
        &self,
        archive_pointer: *mut libzip::zip_t,
        native_context: &mut dyn NativeContext,
    ) -> c_int {
        let context_pointer: *mut (dyn NativeContext + '_) = native_context;
        // SAFETY: the pointer is only used while this call runs (the
        // callbacks run inside zip_close below), then taken back.
        let static_pointer: *mut (dyn NativeContext + 'static) =
            unsafe { std::mem::transmute(context_pointer) };
        let saved_context = self.callback_context.replace(Some(static_pointer));
        // SAFETY: the archive is open; libzip writes and frees it, or keeps
        // it open on failure.
        let close_result = unsafe { libzip::zip_close(archive_pointer) };
        self.callback_context.set(saved_context);
        close_result
    }

    fn get_state_pointer(self: &Rc<Self>) -> *mut c_void {
        Rc::as_ptr(self).cast_mut().cast()
    }
}

impl SharedArchive {
    pub(crate) fn get_archive_pointer(&self) -> *mut libzip::zip_t {
        self.archive_pointer.get()
    }

    fn create_shared(archive_pointer: *mut libzip::zip_t) -> Rc<Self> {
        Rc::new(SharedArchive {
            archive_pointer: Cell::new(archive_pointer),
            buffer_items: RefCell::new(Vec::new()),
            is_closing: Cell::new(false),
            callback_hub: Rc::new(CallbackHub {
                progress_callback: RefCell::new(None),
                cancel_callback: RefCell::new(None),
                callback_context: Cell::new(None),
            }),
        })
    }

    /// `zip_close()` of the open archive, with the callbacks' context.
    fn close_with_context(&self, native_context: &mut dyn NativeContext) -> c_int {
        let archive_pointer = self.archive_pointer.get();
        if archive_pointer.is_null() {
            return 0;
        }
        self.callback_hub
            .close_with_context(archive_pointer, native_context)
    }
}

impl Drop for SharedArchive {
    /// php-src's `php_zip_archive_release()` when the last holder goes
    /// away: the archive is written (`zip_close()`, which may call the
    /// callbacks and warn), so the engine does it, with a context.
    fn drop(&mut self) {
        let archive_pointer = self.archive_pointer.replace(std::ptr::null_mut());
        if archive_pointer.is_null() {
            return;
        }
        php_stream::defer_native_close(Box::new(ArchiveCloser {
            archive_pointer,
            buffer_items: std::mem::take(&mut *self.buffer_items.borrow_mut()),
            callback_hub: self.callback_hub.clone(),
        }));
    }
}

/// An archive whose holders are gone, waiting for the engine to close it
/// (see [`php_stream::defer_native_close`]).
struct ArchiveCloser {
    archive_pointer: *mut libzip::zip_t,
    /// Read by libzip until the archive is closed (only held).
    #[allow(dead_code)]
    buffer_items: Vec<Box<[u8]>>,
    callback_hub: Rc<CallbackHub>,
}

impl NativeStreamBackend for ArchiveCloser {
    fn read_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        _read_buffer: &mut [u8],
    ) -> (Option<usize>, bool) {
        (Some(0), true)
    }

    fn write_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        _written_bytes: &[u8],
    ) -> Option<usize> {
        None
    }

    fn seek_native(
        &mut self,
        _native_context: &mut dyn NativeContext,
        _seek_offset: i64,
        _seek_whence: i64,
    ) -> Option<i64> {
        None
    }

    fn flush_native(&mut self, _native_context: &mut dyn NativeContext) -> bool {
        true
    }

    /// php-src's `php_zip_archive_release()`: `zip_close()`, then a warning
    /// and `zip_discard()` when it failed.
    fn close_native(&mut self, native_context: &mut dyn NativeContext) {
        let archive_pointer = std::mem::replace(&mut self.archive_pointer, std::ptr::null_mut());
        if archive_pointer.is_null() {
            return;
        }
        if self
            .callback_hub
            .close_with_context(archive_pointer, native_context)
            != 0
        {
            // php_error_docref() names the function running then: `main`
            // at the top level.
            let mut function_name = native_context.get_function_name();
            if function_name.is_empty() {
                function_name = "main".to_string();
            }
            native_context.report_diagnostic(
                DiagnosticLevel::Warning,
                format!(
                    "{function_name}(): Cannot destroy the zip context: {}",
                    describe_archive_error(archive_pointer)
                ),
            );
            // SAFETY: the archive stayed open because zip_close failed.
            unsafe { libzip::zip_discard(archive_pointer) };
        }
    }
}

impl Drop for ArchiveCloser {
    /// Never closed by the engine: written without the callbacks.
    fn drop(&mut self) {
        if self.archive_pointer.is_null() {
            return;
        }
        // SAFETY: the archive is open and nothing else uses it any more.
        unsafe {
            if libzip::zip_close(self.archive_pointer) != 0 {
                libzip::zip_discard(self.archive_pointer);
            }
        }
    }
}

/// php-src's `ze_zip_object`.
struct ZipObjectState {
    shared_archive: Option<Rc<SharedArchive>>,
    file_name: Option<Vec<u8>>,
    last_id: i64,
    /// The archive's error codes, kept when `close()` failed.
    zip_error_code: c_int,
    system_error_code: c_int,
}

/// The data of a `ZipArchive` object.
pub(crate) struct ZipObjectPayload {
    object_cell: RefCell<ZipObjectState>,
}

pub(crate) fn create_zip_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(ZipObjectPayload {
        object_cell: RefCell::new(ZipObjectState {
            shared_archive: None,
            file_name: None,
            last_id: -1,
            zip_error_code: 0,
            system_error_code: 0,
        }),
    })
}

impl ZipObjectPayload {
    fn get_shared_archive(&self) -> Option<Rc<SharedArchive>> {
        self.object_cell.borrow().shared_archive.clone()
    }

    /// `php_zip_object_za()`: the open archive, or null.
    fn get_archive_pointer(&self) -> *mut libzip::zip_t {
        self.object_cell
            .borrow()
            .shared_archive
            .as_ref()
            .map_or(std::ptr::null_mut(), |shared_archive| {
                shared_archive.get_archive_pointer()
            })
    }

    fn set_last_id(&self, last_id: i64) {
        self.object_cell.borrow_mut().last_id = last_id;
    }

    /// `php_zip_object_detach_archive()`: the archive was closed or
    /// discarded.
    fn detach_archive(&self) {
        let shared_archive = self.object_cell.borrow_mut().shared_archive.take();
        if let Some(shared_archive) = shared_archive {
            shared_archive.archive_pointer.set(std::ptr::null_mut());
            shared_archive.is_closing.set(false);
        }
    }

    /// The value of one of the handler properties, `None` for another
    /// name (php-src's `php_zip_property_reader()`).
    fn read_handler_property(&self, property_name: &[u8]) -> Option<PhpValue> {
        let object_state = self.object_cell.try_borrow().ok()?;
        let archive_pointer = object_state
            .shared_archive
            .as_ref()
            .map_or(std::ptr::null_mut(), |shared_archive| {
                shared_archive.get_archive_pointer()
            });
        Some(match property_name {
            b"lastId" => PhpValue::Int(object_state.last_id),
            b"status" => PhpValue::Int(i64::from(if archive_pointer.is_null() {
                object_state.zip_error_code
            } else {
                read_archive_error(archive_pointer).0
            })),
            b"statusSys" => PhpValue::Int(i64::from(if archive_pointer.is_null() {
                object_state.system_error_code
            } else {
                read_archive_error(archive_pointer).1
            })),
            b"numFiles" => PhpValue::Int(if archive_pointer.is_null() {
                0
            } else {
                // SAFETY: the archive is open.
                unsafe { libzip::zip_get_num_entries(archive_pointer, 0) }
            }),
            b"filename" => make_string_value(object_state.file_name.as_deref().unwrap_or(b"")),
            b"comment" => {
                make_string_value(&read_archive_comment(archive_pointer, 0).unwrap_or_default())
            }
            _ => return None,
        })
    }
}

impl ObjectPayload for ZipObjectPayload {
    /// The callbacks stay with the archive: they run when it is closed
    /// after the object is gone, and go with it. A cycle through a
    /// callback is broken anyway, since the object's data (and with it
    /// the archive) is freed after this.
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// php-src sets `clone_obj` to `NULL`.
    fn is_uncloneable(&self) -> bool {
        true
    }

    /// php-src's `php_zip_get_properties()`: the handler properties come
    /// first, as declared properties do.
    fn collect_shown_element_items(&self) -> Vec<(ArrayKey, PhpValue)> {
        HANDLER_PROPERTY_ITEMS
            .iter()
            .filter_map(|property_name| {
                let property_value = self.read_handler_property(property_name.as_bytes())?;
                Some((
                    ArrayKey::String(PhpString::from(*property_name)),
                    property_value,
                ))
            })
            .collect()
    }

    fn read_missing_property(&self, property_name: &PhpString) -> Option<PhpValue> {
        self.read_handler_property(property_name.get_byte_slice())
    }

    /// php-src's `php_zip_write_property()`.
    fn describe_property_write_error(
        &self,
        property_name: &PhpString,
        is_unset: bool,
        class_name: &str,
    ) -> Option<String> {
        let name_text = property_name.convert_to_lossy_text();
        if is_unset || !HANDLER_PROPERTY_ITEMS.contains(&name_text.as_str()) {
            return None;
        }
        Some(format!(
            "Cannot write read-only property {class_name}::${name_text}"
        ))
    }
}

/// The archive's error codes (`zip_get_error()`).
fn read_archive_error(archive_pointer: *mut libzip::zip_t) -> (c_int, c_int) {
    // SAFETY: the archive is open; its error lives in it.
    unsafe {
        let archive_error = libzip::zip_get_error(archive_pointer);
        let error_pair = (
            libzip::zip_error_code_zip(archive_error),
            libzip::zip_error_code_system(archive_error),
        );
        libzip::zip_error_fini(archive_error);
        error_pair
    }
}

/// `zip_get_archive_comment()`: `None` for no comment.
fn read_archive_comment(
    archive_pointer: *mut libzip::zip_t,
    comment_flags: u32,
) -> Option<Vec<u8>> {
    if archive_pointer.is_null() {
        return None;
    }
    let mut comment_length: c_int = 0;
    // SAFETY: the archive is open; the comment stays valid until the next
    // change, and is copied at once.
    unsafe {
        let comment_pointer =
            libzip::zip_get_archive_comment(archive_pointer, &mut comment_length, comment_flags);
        if comment_pointer.is_null() {
            return None;
        }
        Some(
            std::slice::from_raw_parts(
                comment_pointer.cast::<u8>(),
                comment_length.max(0) as usize,
            )
            .to_vec(),
        )
    }
}

/// The payload of `$this`.
fn read_this_payload(native_context: &mut dyn NativeContext) -> Rc<dyn ObjectPayload> {
    native_context
        .get_this_object()
        .and_then(|this_object| this_object.get_native_payload())
        .unwrap_or_else(create_zip_payload)
}

fn cast_zip_payload(object_payload: &Rc<dyn ObjectPayload>) -> &ZipObjectPayload {
    object_payload
        .as_any()
        .downcast_ref::<ZipObjectPayload>()
        .expect("ZipArchive objects carry a ZipObjectPayload")
}

/// What a method works on: the object's data and its open archive
/// (php-src's `ZIP_FROM_OBJECT`).
struct OpenArchive {
    object_payload: Rc<dyn ObjectPayload>,
    shared_archive: Rc<SharedArchive>,
    archive_pointer: *mut libzip::zip_t,
}

impl OpenArchive {
    fn get_zip_payload(&self) -> &ZipObjectPayload {
        cast_zip_payload(&self.object_payload)
    }

    /// php-src's `php_zipobj_closing()`.
    fn check_not_closing(&self) -> Result<(), NativeError> {
        if self.shared_archive.is_closing.get() {
            return Err(NativeError::create_throw("Error", "Already being closed"));
        }
        Ok(())
    }
}

/// php-src's `ZIP_FROM_OBJECT`: a `ValueError` when no archive is open.
fn read_open_archive(native_context: &mut dyn NativeContext) -> Result<OpenArchive, NativeError> {
    let object_payload = read_this_payload(native_context);
    let shared_archive = cast_zip_payload(&object_payload).get_shared_archive();
    match shared_archive {
        Some(shared_archive) if !shared_archive.get_archive_pointer().is_null() => {
            let archive_pointer = shared_archive.get_archive_pointer();
            Ok(OpenArchive {
                object_payload,
                shared_archive,
                archive_pointer,
            })
        }
        _ => Err(NativeError::create_value_error(
            "Invalid or uninitialized Zip object",
        )),
    }
}

/// `php_zipobj_closing()` for an object that may have no archive.
fn check_object_not_closing(object_payload: &Rc<dyn ObjectPayload>) -> Result<(), NativeError> {
    if let Some(shared_archive) = cast_zip_payload(object_payload).get_shared_archive()
        && shared_archive.is_closing.get()
    {
        return Err(NativeError::create_throw("Error", "Already being closed"));
    }
    Ok(())
}

/// What `zip_stat()` reports of an entry.
pub(crate) struct EntryStat {
    pub(crate) entry_name: Vec<u8>,
    pub(crate) entry_index: u64,
    pub(crate) crc_value: u32,
    pub(crate) entry_size: u64,
    pub(crate) modify_time: i64,
    pub(crate) compressed_size: u64,
    pub(crate) compression_method: u16,
    pub(crate) encryption_method: u16,
}

impl EntryStat {
    fn create_from_stat(stat_result: &libzip::zip_stat_t) -> Self {
        EntryStat {
            entry_name: read_c_text(stat_result.name),
            entry_index: stat_result.index,
            crc_value: stat_result.crc,
            entry_size: stat_result.size,
            // `time_t` is 32 bits on some systems.
            #[allow(clippy::unnecessary_cast)]
            modify_time: stat_result.mtime as i64,
            compressed_size: stat_result.comp_size,
            compression_method: stat_result.comp_method,
            encryption_method: stat_result.encryption_method,
        }
    }

    /// php-src's `RETURN_SB()`.
    fn make_stat_array(&self) -> PhpValue {
        let mut stat_array = PhpArray::create_empty();
        let field_items: [(&str, PhpValue); 8] = [
            ("name", make_string_value(&self.entry_name)),
            ("index", PhpValue::Int(self.entry_index as i64)),
            ("crc", PhpValue::Int(i64::from(self.crc_value))),
            ("size", PhpValue::Int(self.entry_size as i64)),
            ("mtime", PhpValue::Int(self.modify_time)),
            ("comp_size", PhpValue::Int(self.compressed_size as i64)),
            (
                "comp_method",
                PhpValue::Int(i64::from(self.compression_method)),
            ),
            (
                "encryption_method",
                PhpValue::Int(i64::from(self.encryption_method)),
            ),
        ];
        for (field_name, field_value) in field_items {
            stat_array.set_value(ArrayKey::String(PhpString::from(field_name)), field_value);
        }
        PhpValue::Array(stat_array)
    }
}

/// `zip_stat_index()`: `None` when it fails.
pub(crate) fn stat_entry_index(
    archive_pointer: *mut libzip::zip_t,
    entry_index: i64,
    stat_flags: i64,
) -> Option<EntryStat> {
    let mut stat_result = libzip::zip_stat_t::create_empty();
    // SAFETY: the archive is open; libzip fills the struct.
    let stat_status = unsafe {
        libzip::zip_stat_index(
            archive_pointer,
            entry_index as u64,
            stat_flags as u32,
            &mut stat_result,
        )
    };
    (stat_status == 0).then(|| EntryStat::create_from_stat(&stat_result))
}

/// `zip_stat()` by name: `None` when it fails.
fn stat_entry_name(
    archive_pointer: *mut libzip::zip_t,
    entry_name: &[u8],
    stat_flags: i64,
) -> Option<EntryStat> {
    let name_text = make_c_text(entry_name);
    let mut stat_result = libzip::zip_stat_t::create_empty();
    // SAFETY: the archive is open; libzip fills the struct.
    let stat_status = unsafe {
        libzip::zip_stat(
            archive_pointer,
            name_text.as_ptr(),
            stat_flags as u32,
            &mut stat_result,
        )
    };
    (stat_status == 0).then(|| EntryStat::create_from_stat(&stat_result))
}

/// php-src's `PHP_ZIP_STAT_PATH`: a `ValueError` for an empty name,
/// `Ok(None)` when there is no such entry.
fn stat_path_argument(
    native_context: &mut dyn NativeContext,
    archive_pointer: *mut libzip::zip_t,
    entry_name: &PhpString,
    stat_flags: i64,
    parameter_name: &str,
) -> Result<Option<EntryStat>, NativeError> {
    if entry_name.is_empty() {
        return Err(create_empty_argument_error(
            native_context,
            1,
            parameter_name,
        ));
    }
    Ok(stat_entry_name(
        archive_pointer,
        entry_name.get_byte_slice(),
        stat_flags,
    ))
}

/// `zip_name_locate()`.
fn locate_entry_name(
    archive_pointer: *mut libzip::zip_t,
    entry_name: &[u8],
    locate_flags: u32,
) -> i64 {
    let name_text = make_c_text(entry_name);
    // SAFETY: the archive is open.
    unsafe { libzip::zip_name_locate(archive_pointer, name_text.as_ptr(), locate_flags) }
}

/// The message libzip gives for an error code pair (`zip_error_strerror()`).
fn describe_error_pair(zip_error_code: c_int, system_error_code: c_int) -> Vec<u8> {
    let mut zip_error = libzip::zip_error_t {
        zip_err: 0,
        sys_err: 0,
        error_text: std::ptr::null_mut(),
    };
    // SAFETY: the error is initialized, used and finished here.
    unsafe {
        libzip::zip_error_init(&mut zip_error);
        libzip::zip_error_set(&mut zip_error, zip_error_code, system_error_code);
        let message_bytes = read_c_text(libzip::zip_error_strerror(&mut zip_error));
        libzip::zip_error_fini(&mut zip_error);
        message_bytes
    }
}

/// `zip_strerror()`: the archive's error message.
fn describe_archive_error(archive_pointer: *mut libzip::zip_t) -> String {
    // SAFETY: the archive is open.
    let message_bytes = read_c_text(unsafe { libzip::zip_strerror(archive_pointer) });
    String::from_utf8_lossy(&message_bytes).into_owned()
}

/// The message of an entry's error (`zip_file_get_error()`).
pub(crate) fn describe_entry_error(entry_file: *mut libzip::zip_file_t) -> (c_int, String) {
    // SAFETY: the entry is open; its error lives in it.
    unsafe {
        let entry_error = libzip::zip_file_get_error(entry_file);
        let error_code = libzip::zip_error_code_zip(entry_error);
        let message_bytes = read_c_text(libzip::zip_error_strerror(entry_error));
        (
            error_code,
            String::from_utf8_lossy(&message_bytes).into_owned(),
        )
    }
}

/// `ZipArchive::open(string $filename, int $flags = 0): bool|int`
fn run_open(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = check_path_argument(native_context, 0, "filename")?;
    let mut open_flags = native_context.read_int_argument(1);
    let object_payload = read_this_payload(native_context);
    if file_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "filename"));
    }
    let file_access = native_context.get_file_access();
    let Some(resolved_path) = expand_file_path(file_access.as_ref(), file_name.get_byte_slice())
    else {
        native_context.report_warning("No such file or directory");
        return Ok(PhpValue::Bool(false));
    };
    let zip_payload = cast_zip_payload(&object_payload);
    if let Some(shared_archive) = zip_payload.get_shared_archive() {
        check_object_not_closing(&object_payload)?;
        shared_archive.is_closing.set(true);
        let close_result = shared_archive.close_with_context(native_context);
        shared_archive.is_closing.set(false);
        if close_result != 0 {
            native_context.report_warning("Empty string as source");
            return Ok(PhpValue::Bool(false));
        }
        zip_payload.detach_archive();
    }
    zip_payload.object_cell.borrow_mut().file_name = None;
    if open_flags & i64::from(libzip::ZIP_TRUNCATE | libzip::ZIP_RDONLY) == 0 {
        let resolved_os_path = php_stream::make_os_path(&resolved_path);
        if let Ok(file_metadata) = file_access.read_file_metadata(&resolved_os_path, true)
            && file_metadata.file_size == 0
        {
            native_context.report_deprecation("Using empty file as ZipArchive is deprecated");
            open_flags |= i64::from(libzip::ZIP_TRUNCATE);
        }
    }
    let path_text = make_c_text(&resolved_path);
    let mut error_code: c_int = 0;
    // SAFETY: libzip opens the archive by path.
    let archive_pointer =
        unsafe { libzip::zip_open(path_text.as_ptr(), open_flags as c_int, &mut error_code) };
    if archive_pointer.is_null() || error_code != 0 {
        return Ok(PhpValue::Int(i64::from(error_code)));
    }
    let mut object_state = zip_payload.object_cell.borrow_mut();
    object_state.file_name = Some(resolved_path);
    object_state.shared_archive = Some(SharedArchive::create_shared(archive_pointer));
    Ok(PhpValue::Bool(true))
}

/// `ZipArchive::setPassword(string $password): bool`
fn run_set_password(native_context: &mut dyn NativeContext) -> NativeResult {
    let password_text = native_context.read_string_argument(0);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if password_text.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let password_c_text = make_c_text(password_text.get_byte_slice());
    // SAFETY: the archive is open; libzip copies the password.
    let set_result = unsafe {
        libzip::zip_set_default_password(open_archive.archive_pointer, password_c_text.as_ptr())
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::close(): bool`
fn run_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let shared_archive = &open_archive.shared_archive;
    shared_archive.is_closing.set(true);
    let close_result = shared_archive.close_with_context(native_context);
    let zip_payload = open_archive.get_zip_payload();
    if close_result != 0 {
        native_context.report_warning(&describe_archive_error(open_archive.archive_pointer));
        let (zip_error_code, system_error_code) = read_archive_error(open_archive.archive_pointer);
        {
            let mut object_state = zip_payload.object_cell.borrow_mut();
            object_state.zip_error_code = zip_error_code;
            object_state.system_error_code = system_error_code;
        }
        // SAFETY: the archive stayed open because zip_close failed.
        unsafe { libzip::zip_discard(open_archive.archive_pointer) };
    } else {
        let mut object_state = zip_payload.object_cell.borrow_mut();
        object_state.zip_error_code = 0;
        object_state.system_error_code = 0;
    }
    php_stream::clear_stat_cache(native_context);
    zip_payload.object_cell.borrow_mut().file_name = None;
    zip_payload.detach_archive();
    Ok(PhpValue::Bool(close_result == 0))
}

/// `ZipArchive::count(): int`
fn run_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let open_archive = read_open_archive(native_context)?;
    // SAFETY: the archive is open.
    let entry_count = unsafe { libzip::zip_get_num_entries(open_archive.archive_pointer, 0) };
    Ok(PhpValue::Int(entry_count))
}

/// `ZipArchive::clearError(): void`
fn run_clear_error(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_payload = read_this_payload(native_context);
    let zip_payload = cast_zip_payload(&object_payload);
    let archive_pointer = zip_payload.get_archive_pointer();
    if archive_pointer.is_null() {
        let mut object_state = zip_payload.object_cell.borrow_mut();
        object_state.zip_error_code = 0;
        object_state.system_error_code = 0;
    } else {
        // SAFETY: the archive is open.
        unsafe { libzip::zip_error_clear(archive_pointer) };
    }
    Ok(PhpValue::Null)
}

/// `ZipArchive::getStatusString(): string`
fn run_get_status_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_payload = read_this_payload(native_context);
    let zip_payload = cast_zip_payload(&object_payload);
    let archive_pointer = zip_payload.get_archive_pointer();
    let message_bytes = if archive_pointer.is_null() {
        let object_state = zip_payload.object_cell.borrow();
        describe_error_pair(object_state.zip_error_code, object_state.system_error_code)
    } else {
        // SAFETY: the archive is open; its error lives in it.
        unsafe {
            let archive_error = libzip::zip_get_error(archive_pointer);
            let message_bytes = read_c_text(libzip::zip_error_strerror(archive_error));
            libzip::zip_error_fini(archive_error);
            message_bytes
        }
    };
    Ok(make_string_value(&message_bytes))
}

/// `ZipArchive::addEmptyDir(string $dirname, int $flags = 0): bool`
fn run_add_empty_dir(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_name = native_context.read_string_argument(0);
    let add_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let mut name_bytes = directory_name.get_byte_slice().to_vec();
    if name_bytes.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    if name_bytes.last() != Some(&b'/') {
        name_bytes.push(b'/');
    }
    let name_text = make_c_text(&name_bytes);
    // SAFETY: the archive is open; libzip copies the name.
    let entry_index = unsafe {
        libzip::zip_dir_add(
            open_archive.archive_pointer,
            name_text.as_ptr(),
            add_flags as u32,
        )
    };
    open_archive.get_zip_payload().set_last_id(entry_index);
    if entry_index == -1 {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: the archive is open.
    unsafe { libzip::zip_error_clear(open_archive.archive_pointer) };
    Ok(PhpValue::Bool(true))
}

/// `ZipArchive::addFromString(string $name, string $content, int $flags = ZipArchive::FL_OVERWRITE): bool`
fn run_add_from_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let content_text = native_context.read_string_argument(1);
    let add_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let content_length = content_text.get_length();
    let mut buffer_bytes = Vec::with_capacity(content_length + 1);
    buffer_bytes.extend_from_slice(content_text.get_byte_slice());
    buffer_bytes.push(0);
    let buffer_box = buffer_bytes.into_boxed_slice();
    let buffer_pointer = buffer_box.as_ptr();
    open_archive
        .shared_archive
        .buffer_items
        .borrow_mut()
        .push(buffer_box);
    // SAFETY: the buffer lives in the shared archive until libzip is done
    // with the archive.
    let data_source = unsafe {
        libzip::zip_source_buffer(
            open_archive.archive_pointer,
            buffer_pointer.cast::<c_void>(),
            content_length as u64,
            0,
        )
    };
    if data_source.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let name_text = make_c_text(entry_name.get_byte_slice());
    // SAFETY: the archive is open; the source belongs to libzip on success.
    let entry_index = unsafe {
        libzip::zip_file_add(
            open_archive.archive_pointer,
            name_text.as_ptr(),
            data_source,
            add_flags as u32,
        )
    };
    open_archive.get_zip_payload().set_last_id(entry_index);
    if entry_index == -1 {
        // SAFETY: the source wasn't taken.
        unsafe { libzip::zip_source_free(data_source) };
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: the archive is open.
    unsafe { libzip::zip_error_clear(open_archive.archive_pointer) };
    Ok(PhpValue::Bool(true))
}

/// php-src's `php_zip_add_file()`: adds (or, with `replace_index`,
/// replaces) an entry with a file's contents. False after a warning or
/// when libzip refused.
fn add_file_entry(
    native_context: &mut dyn NativeContext,
    object_payload: &Rc<dyn ObjectPayload>,
    file_path: &[u8],
    entry_name: &[u8],
    [offset_start, offset_length]: [i64; 2],
    replace_index: Option<i64>,
    mut add_flags: i64,
) -> bool {
    let zip_payload = cast_zip_payload(object_payload);
    let file_access = native_context.get_file_access();
    let Some(resolved_path) = expand_file_path(file_access.as_ref(), file_path) else {
        native_context.report_warning("No such file or directory");
        return false;
    };
    if file_access
        .read_file_metadata(&php_stream::make_os_path(&resolved_path), true)
        .is_err()
    {
        native_context.report_warning("No such file or directory");
        return false;
    }
    let archive_pointer = zip_payload.get_archive_pointer();
    if archive_pointer.is_null() {
        return false;
    }
    let path_text = make_c_text(&resolved_path);
    let data_source = if add_flags & OPEN_FILE_NOW_FLAG != 0 {
        // SAFETY: a plain fopen; the FILE belongs to the source on success.
        unsafe {
            let open_file = libc::fopen(path_text.as_ptr(), c"rb".as_ptr());
            if open_file.is_null() {
                return false;
            }
            add_flags ^= OPEN_FILE_NOW_FLAG;
            let data_source = libzip::zip_source_filep(
                archive_pointer,
                open_file,
                offset_start as u64,
                offset_length,
            );
            if data_source.is_null() {
                libc::fclose(open_file);
                return false;
            }
            data_source
        }
    } else {
        // SAFETY: the archive is open; libzip opens the file when it writes.
        let data_source = unsafe {
            libzip::zip_source_file(
                archive_pointer,
                path_text.as_ptr(),
                offset_start as u64,
                offset_length,
            )
        };
        if data_source.is_null() {
            return false;
        }
        data_source
    };
    if let Some(replace_index) = replace_index {
        // SAFETY: the archive is open; the source belongs to libzip on
        // success.
        unsafe {
            if libzip::zip_file_replace(
                archive_pointer,
                replace_index as u64,
                data_source,
                add_flags as u32,
            ) < 0
            {
                libzip::zip_source_free(data_source);
                return false;
            }
            libzip::zip_error_clear(archive_pointer);
        }
        return true;
    }
    let name_text = make_c_text(entry_name);
    // SAFETY: as above.
    let entry_index = unsafe {
        libzip::zip_file_add(
            archive_pointer,
            name_text.as_ptr(),
            data_source,
            add_flags as u32,
        )
    };
    zip_payload.set_last_id(entry_index);
    if entry_index < 0 {
        // SAFETY: the source wasn't taken.
        unsafe { libzip::zip_source_free(data_source) };
        return false;
    }
    // SAFETY: the archive is open.
    unsafe { libzip::zip_error_clear(archive_pointer) };
    true
}

/// `ZipArchive::addFile(string $filepath, string $entryname = "", int $start = 0, int $length = ZipArchive::LENGTH_TO_END, int $flags = ZipArchive::FL_OVERWRITE): bool`
fn run_add_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_path = check_path_argument(native_context, 0, "filepath")?;
    let mut entry_name = native_context.read_string_argument(1);
    let offset_start = native_context.read_int_argument(2);
    let offset_length = native_context.read_int_argument(3);
    let add_flags = native_context.read_int_argument(4);
    if file_path.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "filepath"));
    }
    if entry_name.is_empty() {
        entry_name = file_path.clone();
    }
    let object_payload = read_this_payload(native_context);
    check_object_not_closing(&object_payload)?;
    Ok(PhpValue::Bool(add_file_entry(
        native_context,
        &object_payload,
        file_path.get_byte_slice(),
        entry_name.get_byte_slice(),
        [offset_start, offset_length],
        None,
        add_flags,
    )))
}

/// `ZipArchive::replaceFile(string $filepath, int $index, int $start = 0, int $length = ZipArchive::LENGTH_TO_END, int $flags = 0): bool`
fn run_replace_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_path = check_path_argument(native_context, 0, "filepath")?;
    let replace_index = native_context.read_int_argument(1);
    let offset_start = native_context.read_int_argument(2);
    let offset_length = native_context.read_int_argument(3);
    let add_flags = native_context.read_int_argument(4);
    if file_path.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "filepath"));
    }
    if replace_index < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "index",
            "must be greater than or equal to 0",
        ));
    }
    let object_payload = read_this_payload(native_context);
    check_object_not_closing(&object_payload)?;
    Ok(PhpValue::Bool(add_file_entry(
        native_context,
        &object_payload,
        file_path.get_byte_slice(),
        b"",
        [offset_start, offset_length],
        Some(replace_index),
        add_flags,
    )))
}

/// php-src's `zip_options`, read by `php_zip_parse_options()`.
#[derive(Default)]
struct PatternOption {
    remove_all_path: bool,
    remove_path: Option<Vec<u8>>,
    add_path: Option<Vec<u8>>,
    add_flags: i64,
    compression_method: i64,
    compression_flags: i64,
    encryption_method: i64,
    encryption_password: Option<Vec<u8>>,
}

/// php-src's `php_zip_parse_options()`.
fn parse_pattern_option(
    native_context: &mut dyn NativeContext,
    option_array: &PhpArray,
) -> Result<PatternOption, NativeError> {
    let mut pattern_option = PatternOption {
        add_flags: i64::from(libzip::ZIP_FL_OVERWRITE),
        compression_method: -1,
        encryption_method: -1,
        ..PatternOption::default()
    };
    let read_option = |option_name: &str| {
        option_array
            .get_value(&ArrayKey::String(PhpString::from(option_name)))
            .map(|option_value| option_value.resolve_reference())
    };
    if let Some(option_value) = read_option("remove_all_path") {
        if !matches!(option_value, PhpValue::Bool(_)) {
            native_context.report_warning(&format!(
                "Option \"remove_all_path\" must be of type bool, {} given",
                php_stream::describe_value_name(&option_value)
            ));
        }
        pattern_option.remove_all_path = native_context.convert_to_int(&option_value) != 0;
    }
    if let Some(option_value) = read_option("comp_method") {
        if !matches!(option_value, PhpValue::Int(_)) {
            native_context.report_warning(&format!(
                "Option \"comp_method\" must be of type int, {} given",
                php_stream::describe_value_name(&option_value)
            ));
        }
        pattern_option.compression_method = native_context.convert_to_int(&option_value);
        if let Some(option_value) = read_option("comp_flags") {
            if !matches!(option_value, PhpValue::Int(_)) {
                native_context.report_warning(&format!(
                    "Option \"comp_flags\" must be of type int, {} given",
                    php_stream::describe_value_name(&option_value)
                ));
            }
            pattern_option.compression_flags = native_context.convert_to_int(&option_value);
        }
    }
    if let Some(option_value) = read_option("enc_method") {
        if !matches!(option_value, PhpValue::Int(_)) {
            native_context.report_warning(&format!(
                "Option \"enc_method\" must be of type int, {} given",
                php_stream::describe_value_name(&option_value)
            ));
        }
        pattern_option.encryption_method = native_context.convert_to_int(&option_value);
        if let Some(option_value) = read_option("enc_password") {
            let PhpValue::String(password_text) = &option_value else {
                return Err(NativeError::create_type_error(format!(
                    "Option \"enc_password\" must be of type string, {} given",
                    php_stream::describe_value_name(&option_value)
                )));
            };
            pattern_option.encryption_password = Some(password_text.get_byte_slice().to_vec());
        }
    }
    for (option_name, option_slot) in [
        ("remove_path", &mut pattern_option.remove_path),
        ("add_path", &mut pattern_option.add_path),
    ] {
        let Some(option_value) = read_option(option_name) else {
            continue;
        };
        let PhpValue::String(path_text) = &option_value else {
            return Err(NativeError::create_type_error(format!(
                "Option \"{option_name}\" must be of type string, {} given",
                php_stream::describe_value_name(&option_value)
            )));
        };
        if path_text.is_empty() {
            return Err(NativeError::create_value_error(format!(
                "Option \"{option_name}\" must not be empty"
            )));
        }
        if path_text.get_length() >= MAX_PATH_LENGTH {
            return Err(NativeError::create_value_error(format!(
                "Option \"{option_name}\" must be less than {} bytes",
                MAX_PATH_LENGTH - 1
            )));
        }
        *option_slot = Some(path_text.get_byte_slice().to_vec());
    }
    if let Some(option_value) = read_option("flags") {
        let PhpValue::Int(flag_value) = option_value else {
            return Err(NativeError::create_type_error(format!(
                "Option \"flags\" must be of type int, {} given",
                php_stream::describe_value_name(&option_value)
            )));
        };
        pattern_option.add_flags = flag_value;
    }
    Ok(pattern_option)
}

/// php-src's `php_basename()` without a suffix: the last part of a path.
fn find_base_name(path_bytes: &[u8]) -> &[u8] {
    let mut path_end = path_bytes.len();
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    let trimmed_bytes = &path_bytes[..path_end];
    let name_start = trimmed_bytes
        .iter()
        .rposition(|path_byte| *path_byte == b'/')
        .map_or(0, |slash_index| slash_index + 1);
    &trimmed_bytes[name_start..]
}

/// php-src's `php_zip_glob()`: the matching paths, `Ok(None)` for -1
/// (after a warning).
fn collect_glob_matches(
    native_context: &mut dyn NativeContext,
    pattern_text: &PhpString,
    glob_flags: i64,
) -> Result<Option<Vec<PhpString>>, NativeError> {
    if pattern_text.get_length() >= MAX_PATH_LENGTH {
        native_context.report_warning(&format!(
            "Pattern exceeds the maximum allowed length of {MAX_PATH_LENGTH} characters"
        ));
        return Ok(None);
    }
    let available_flags = match native_context.read_constant("GLOB_AVAILABLE_FLAGS") {
        Some(PhpValue::Int(available_flags)) => available_flags,
        _ => 0,
    };
    if available_flags & glob_flags != glob_flags {
        native_context.report_warning(
            "At least one of the passed flags is invalid or not supported on this platform",
        );
        return Ok(None);
    }
    let glob_result = native_context.call_value(
        &PhpValue::String(PhpString::from("glob")),
        vec![
            PhpValue::String(pattern_text.clone()),
            PhpValue::Int(glob_flags),
        ],
    )?;
    let PhpValue::Array(match_array) = glob_result else {
        return Ok(Some(Vec::new()));
    };
    Ok(Some(
        match_array
            .iterate_entry_items()
            .filter_map(|(_, match_value)| match match_value {
                PhpValue::String(match_text) => Some(match_text.clone()),
                _ => None,
            })
            .collect(),
    ))
}

/// php-src's `php_zip_pcre()`: the files of `folder_path` whose names
/// match, `Ok(None)` for -1 (after a warning).
fn collect_pattern_matches(
    native_context: &mut dyn NativeContext,
    regex_text: &PhpString,
    folder_path: &[u8],
) -> Result<Option<Vec<PhpString>>, NativeError> {
    // php-src's `php_stream_scandir()`, sorted with `alphasort`.
    let Some(directory_resource) =
        php_stream::open_directory_stream(native_context, folder_path, None)
    else {
        return Ok(None);
    };
    let mut name_items = Vec::new();
    if let Some(directory_stream) = php_stream::PhpStream::find_resource_stream(&directory_resource)
    {
        while let Some(name_bytes) = directory_stream.read_directory_entry(native_context) {
            name_items.push(name_bytes);
        }
    }
    php_stream::close_stream_resource(native_context, &directory_resource);
    name_items.sort();
    if name_items.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let file_access = native_context.get_file_access();
    if nphp_ext_pcre::compile_pattern(native_context, regex_text.get_byte_slice()).is_none() {
        native_context.report_warning("Invalid expression");
        return Ok(None);
    }
    let mut match_items = Vec::new();
    for name_bytes in name_items {
        if name_bytes == b"." || name_bytes == b".." {
            continue;
        }
        if folder_path.len() + name_bytes.len() + 1 >= MAX_PATH_LENGTH {
            native_context.report_warning(&format!(
                "add_path string too long (max: {}, {} given)",
                MAX_PATH_LENGTH - 1,
                folder_path.len() + name_bytes.len() + 1
            ));
            break;
        }
        let match_result = native_context.call_value(
            &PhpValue::String(PhpString::from("preg_match")),
            vec![
                PhpValue::String(regex_text.clone()),
                make_string_value(&name_bytes),
            ],
        )?;
        if !matches!(match_result, PhpValue::Int(match_count) if match_count > 0) {
            continue;
        }
        let mut full_path = folder_path.to_vec();
        full_path.push(b'/');
        full_path.extend_from_slice(&name_bytes);
        match file_access.read_file_metadata(&php_stream::make_os_path(&full_path), true) {
            Err(_) => {
                native_context.report_warning(&format!(
                    "Cannot read <{}>",
                    String::from_utf8_lossy(&full_path)
                ));
                continue;
            }
            Ok(file_metadata)
                if file_metadata.file_kind == nphp_ext_api::FileKind::DirectoryNode =>
            {
                continue;
            }
            Ok(_) => match_items.push(PhpString::from(full_path)),
        }
    }
    Ok(Some(match_items))
}

/// php-src's `php_zip_add_from_pattern()`: `addGlob()` (`is_glob`) and
/// `addPattern()`.
fn add_from_pattern(native_context: &mut dyn NativeContext, is_glob: bool) -> NativeResult {
    let pattern_text = check_path_argument(native_context, 0, "pattern")?;
    let option_array = native_context.read_array_argument(2);
    if pattern_text.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "pattern"));
    }
    let pattern_option = if option_array.is_empty() {
        PatternOption {
            add_flags: i64::from(libzip::ZIP_FL_OVERWRITE),
            compression_method: -1,
            encryption_method: -1,
            ..PatternOption::default()
        }
    } else {
        parse_pattern_option(native_context, &option_array)?
    };
    let object_payload = read_this_payload(native_context);
    check_object_not_closing(&object_payload)?;
    let match_items = if is_glob {
        let glob_flags = native_context.read_int_argument(1);
        collect_glob_matches(native_context, &pattern_text, glob_flags)?
    } else {
        let folder_path = native_context.read_string_argument(1);
        collect_pattern_matches(native_context, &pattern_text, folder_path.get_byte_slice())?
    };
    let Some(match_items) = match_items else {
        return Ok(PhpValue::Bool(false));
    };
    let zip_payload = cast_zip_payload(&object_payload);
    for match_text in &match_items {
        let match_bytes = match_text.get_byte_slice();
        let stripped_bytes: &[u8] = if pattern_option.remove_all_path {
            find_base_name(match_bytes)
        } else if let Some(remove_path) = &pattern_option.remove_path
            && match_bytes.len() > remove_path.len()
            && match_bytes.starts_with(remove_path)
        {
            if match_bytes[remove_path.len()] == b'/' {
                &match_bytes[remove_path.len() + 1..]
            } else {
                &match_bytes[remove_path.len()..]
            }
        } else {
            match_bytes
        };
        let mut entry_name = Vec::new();
        if let Some(add_path) = &pattern_option.add_path {
            if add_path.len() + stripped_bytes.len() > MAX_PATH_LENGTH {
                native_context.report_warning(&format!(
                    "Entry name too long (max: {}, {} given)",
                    MAX_PATH_LENGTH - 1,
                    add_path.len() + stripped_bytes.len()
                ));
                return Ok(PhpValue::Bool(false));
            }
            entry_name.extend_from_slice(add_path);
        }
        entry_name.extend_from_slice(stripped_bytes);
        // snprintf() into a MAXPATHLEN buffer.
        entry_name.truncate(MAX_PATH_LENGTH - 1);
        if !add_file_entry(
            native_context,
            &object_payload,
            match_bytes,
            &entry_name,
            [0, 0],
            None,
            pattern_option.add_flags,
        ) {
            return Ok(PhpValue::Bool(false));
        }
        let archive_pointer = zip_payload.get_archive_pointer();
        let last_id = zip_payload.object_cell.borrow().last_id;
        if pattern_option.compression_method >= 0 {
            // SAFETY: the archive is open (the entry was just added).
            let compression_result = unsafe {
                libzip::zip_set_file_compression(
                    archive_pointer,
                    last_id as u64,
                    pattern_option.compression_method as i32,
                    pattern_option.compression_flags as u32,
                )
            };
            if compression_result != 0 {
                return Ok(PhpValue::Bool(false));
            }
        }
        if pattern_option.encryption_method >= 0 {
            // SAFETY: as above.
            let reset_result = unsafe {
                libzip::zip_file_set_encryption(
                    archive_pointer,
                    last_id as u64,
                    libzip::ZIP_EM_NONE,
                    std::ptr::null(),
                )
            };
            if reset_result < 0 {
                native_context.report_warning("password reset failed");
                return Ok(PhpValue::Bool(false));
            }
            let password_text = pattern_option
                .encryption_password
                .as_deref()
                .map(make_c_text);
            // SAFETY: as above; libzip copies the password.
            let encryption_result = unsafe {
                libzip::zip_file_set_encryption(
                    archive_pointer,
                    last_id as u64,
                    pattern_option.encryption_method as u16,
                    password_text
                        .as_ref()
                        .map_or(std::ptr::null(), |password_text| password_text.as_ptr()),
                )
            };
            if encryption_result != 0 {
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        match_items.into_iter().map(PhpValue::String).collect(),
    )))
}

/// `ZipArchive::addGlob(string $pattern, int $flags = 0, array $options = []): array|false`
fn run_add_glob(native_context: &mut dyn NativeContext) -> NativeResult {
    add_from_pattern(native_context, true)
}

/// `ZipArchive::addPattern(string $pattern, string $path = ".", array $options = []): array|false`
fn run_add_pattern(native_context: &mut dyn NativeContext) -> NativeResult {
    add_from_pattern(native_context, false)
}

/// `ZipArchive::renameIndex(int $index, string $new_name): bool`
fn run_rename_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let new_name = native_context.read_string_argument(1);
    if entry_index < 0 {
        return Ok(PhpValue::Bool(false));
    }
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if new_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 2, "new_name"));
    }
    let name_text = make_c_text(new_name.get_byte_slice());
    // SAFETY: the archive is open; libzip copies the name.
    let rename_result = unsafe {
        libzip::zip_file_rename(
            open_archive.archive_pointer,
            entry_index as u64,
            name_text.as_ptr(),
            0,
        )
    };
    Ok(PhpValue::Bool(rename_result == 0))
}

/// `ZipArchive::renameName(string $name, string $new_name): bool`
fn run_rename_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let new_name = native_context.read_string_argument(1);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if new_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 2, "new_name"));
    }
    let Some(entry_stat) = stat_path_argument(
        native_context,
        open_archive.archive_pointer,
        &entry_name,
        0,
        "name",
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let name_text = make_c_text(new_name.get_byte_slice());
    // SAFETY: the archive is open; libzip copies the name.
    let rename_result = unsafe {
        libzip::zip_file_rename(
            open_archive.archive_pointer,
            entry_stat.entry_index,
            name_text.as_ptr(),
            0,
        )
    };
    Ok(PhpValue::Bool(rename_result == 0))
}

/// `ZipArchive::setArchiveComment(string $comment): bool`
fn run_set_archive_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    let comment_text = native_context.read_string_argument(0);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if comment_text.get_length() > 0xffff {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "comment",
            "must be less than 65535 bytes",
        ));
    }
    // SAFETY: the archive is open; libzip copies the comment.
    let set_result = unsafe {
        libzip::zip_set_archive_comment(
            open_archive.archive_pointer,
            comment_text.get_byte_slice().as_ptr().cast(),
            comment_text.get_length() as u16,
        )
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::getArchiveComment(int $flags = 0): string|false`
fn run_get_archive_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    let comment_flags = native_context.read_int_argument(0);
    let open_archive = read_open_archive(native_context)?;
    Ok(
        match read_archive_comment(open_archive.archive_pointer, comment_flags as c_int as u32) {
            Some(comment_bytes) => make_string_value(&comment_bytes),
            None => PhpValue::Bool(false),
        },
    )
}

/// `ZipArchive::setArchiveFlag(int $flag, int $value): bool`
fn run_set_archive_flag(native_context: &mut dyn NativeContext) -> NativeResult {
    let archive_flag = native_context.read_int_argument(0);
    let flag_value = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_set_archive_flag(
            open_archive.archive_pointer,
            archive_flag as u32,
            flag_value as c_int,
        )
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::getArchiveFlag(int $flag, int $flags = 0): int`
fn run_get_archive_flag(native_context: &mut dyn NativeContext) -> NativeResult {
    let archive_flag = native_context.read_int_argument(0);
    let lookup_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    // SAFETY: the archive is open.
    let flag_value = unsafe {
        libzip::zip_get_archive_flag(
            open_archive.archive_pointer,
            archive_flag as u32,
            lookup_flags as u32,
        )
    };
    Ok(PhpValue::Int(i64::from(flag_value)))
}

/// php-src's `php_zip_set_file_comment()`.
fn set_entry_comment(
    archive_pointer: *mut libzip::zip_t,
    entry_index: u64,
    comment_text: &[u8],
) -> bool {
    let mut current_length: u32 = 0;
    // SAFETY: the archive is open; the comment is compared at once.
    unsafe {
        let current_pointer = libzip::zip_file_get_comment(
            archive_pointer,
            entry_index,
            &mut current_length,
            libzip::ZIP_FL_ENC_RAW,
        );
        // Avoids a libzip use-after-free when resetting an unchanged
        // inherited comment.
        if !current_pointer.is_null()
            && current_length as usize == comment_text.len()
            && std::slice::from_raw_parts(current_pointer.cast::<u8>(), comment_text.len())
                == comment_text
        {
            return true;
        }
        if comment_text.is_empty() {
            return libzip::zip_file_set_comment(
                archive_pointer,
                entry_index,
                std::ptr::null(),
                0,
                0,
            ) == 0;
        }
        libzip::zip_file_set_comment(
            archive_pointer,
            entry_index,
            comment_text.as_ptr().cast(),
            comment_text.len() as u16,
            0,
        ) == 0
    }
}

/// `ZipArchive::setCommentName(string $name, string $comment): bool`
fn run_set_comment_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let comment_text = native_context.read_string_argument(1);
    if entry_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "name"));
    }
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if comment_text.get_length() > 0xffff {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "comment",
            "must be less than 65535 bytes",
        ));
    }
    let entry_index =
        locate_entry_name(open_archive.archive_pointer, entry_name.get_byte_slice(), 0);
    if entry_index < 0 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(set_entry_comment(
        open_archive.archive_pointer,
        entry_index as u64,
        comment_text.get_byte_slice(),
    )))
}

/// `ZipArchive::setCommentIndex(int $index, string $comment): bool`
fn run_set_comment_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let comment_text = native_context.read_string_argument(1);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if comment_text.get_length() > 0xffff {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "comment",
            "must be less than 65535 bytes",
        ));
    }
    if stat_entry_index(open_archive.archive_pointer, entry_index, 0).is_none() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(set_entry_comment(
        open_archive.archive_pointer,
        entry_index as u64,
        comment_text.get_byte_slice(),
    )))
}

/// `zip_file_get_comment()` as a PHP string (empty when there is none).
fn read_entry_comment(
    archive_pointer: *mut libzip::zip_t,
    entry_index: u64,
    comment_flags: i64,
) -> PhpValue {
    let mut comment_length: u32 = 0;
    // SAFETY: the archive is open; the comment is copied at once.
    unsafe {
        let comment_pointer = libzip::zip_file_get_comment(
            archive_pointer,
            entry_index,
            &mut comment_length,
            comment_flags as u32,
        );
        if comment_pointer.is_null() {
            return make_string_value(b"");
        }
        make_string_value(std::slice::from_raw_parts(
            comment_pointer.cast::<u8>(),
            comment_length as usize,
        ))
    }
}

/// `ZipArchive::getCommentName(string $name, int $flags = 0): string|false`
fn run_get_comment_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let comment_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    if entry_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "name"));
    }
    // php-src keeps the index in an `int`.
    let entry_index =
        locate_entry_name(open_archive.archive_pointer, entry_name.get_byte_slice(), 0) as c_int;
    if entry_index < 0 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(read_entry_comment(
        open_archive.archive_pointer,
        entry_index as u64,
        comment_flags,
    ))
}

/// `ZipArchive::getCommentIndex(int $index, int $flags = 0): string|false`
fn run_get_comment_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let comment_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    if stat_entry_index(open_archive.archive_pointer, entry_index, 0).is_none() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(read_entry_comment(
        open_archive.archive_pointer,
        entry_index as u64,
        comment_flags,
    ))
}

/// The index of a named entry for the `*Name()` setters: a `ValueError`
/// for an empty name, `Ok(None)` when there is no such entry.
fn locate_name_argument(
    native_context: &mut dyn NativeContext,
    archive_pointer: *mut libzip::zip_t,
    entry_name: &PhpString,
) -> Result<Option<u64>, NativeError> {
    if entry_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "name"));
    }
    let entry_index = locate_entry_name(archive_pointer, entry_name.get_byte_slice(), 0);
    Ok((entry_index >= 0).then_some(entry_index as u64))
}

/// `ZipArchive::setExternalAttributesName(string $name, int $opsys, int $attr, int $flags = 0): bool`
fn run_set_external_attributes_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let operating_system = native_context.read_int_argument(1);
    let external_attributes = native_context.read_int_argument(2);
    let attribute_flags = native_context.read_int_argument(3);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let Some(entry_index) =
        locate_name_argument(native_context, open_archive.archive_pointer, &entry_name)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_file_set_external_attributes(
            open_archive.archive_pointer,
            entry_index,
            attribute_flags as u32,
            (operating_system & 0xff) as u8,
            external_attributes as u32,
        )
    };
    Ok(PhpValue::Bool(set_result >= 0))
}

/// `ZipArchive::setExternalAttributesIndex(int $index, int $opsys, int $attr, int $flags = 0): bool`
fn run_set_external_attributes_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let operating_system = native_context.read_int_argument(1);
    let external_attributes = native_context.read_int_argument(2);
    let attribute_flags = native_context.read_int_argument(3);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if stat_entry_index(open_archive.archive_pointer, entry_index, 0).is_none() {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_file_set_external_attributes(
            open_archive.archive_pointer,
            entry_index as u64,
            attribute_flags as u32,
            (operating_system & 0xff) as u8,
            external_attributes as u32,
        )
    };
    Ok(PhpValue::Bool(set_result >= 0))
}

/// Reads an entry's external attributes into the by-reference
/// arguments 2 and 3.
fn read_external_attributes(
    native_context: &mut dyn NativeContext,
    archive_pointer: *mut libzip::zip_t,
    entry_index: u64,
    attribute_flags: i64,
) -> PhpValue {
    let mut operating_system: u8 = 0;
    let mut external_attributes: u32 = 0;
    // SAFETY: the archive is open; libzip fills the two values.
    let get_result = unsafe {
        libzip::zip_file_get_external_attributes(
            archive_pointer,
            entry_index,
            attribute_flags as u32,
            &mut operating_system,
            &mut external_attributes,
        )
    };
    if get_result < 0 {
        return PhpValue::Bool(false);
    }
    native_context.write_reference_argument(1, PhpValue::Int(i64::from(operating_system)));
    native_context.write_reference_argument(2, PhpValue::Int(i64::from(external_attributes)));
    PhpValue::Bool(true)
}

/// `ZipArchive::getExternalAttributesName(string $name, &$opsys, &$attr, int $flags = 0): bool`
fn run_get_external_attributes_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let attribute_flags = native_context.read_int_argument(3);
    let open_archive = read_open_archive(native_context)?;
    let Some(entry_index) =
        locate_name_argument(native_context, open_archive.archive_pointer, &entry_name)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(read_external_attributes(
        native_context,
        open_archive.archive_pointer,
        entry_index,
        attribute_flags,
    ))
}

/// `ZipArchive::getExternalAttributesIndex(int $index, &$opsys, &$attr, int $flags = 0): bool`
fn run_get_external_attributes_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let attribute_flags = native_context.read_int_argument(3);
    let open_archive = read_open_archive(native_context)?;
    if stat_entry_index(open_archive.archive_pointer, entry_index, 0).is_none() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(read_external_attributes(
        native_context,
        open_archive.archive_pointer,
        entry_index as u64,
        attribute_flags,
    ))
}

/// php-src's encryption setters: the method reset first, then set.
fn set_entry_encryption(
    native_context: &mut dyn NativeContext,
    archive_pointer: *mut libzip::zip_t,
    entry_index: u64,
    encryption_method: i64,
    password_text: Option<PhpString>,
) -> PhpValue {
    // SAFETY: the archive is open.
    let reset_result = unsafe {
        libzip::zip_file_set_encryption(
            archive_pointer,
            entry_index,
            libzip::ZIP_EM_NONE,
            std::ptr::null(),
        )
    };
    if reset_result < 0 {
        native_context.report_warning("password reset failed");
        return PhpValue::Bool(false);
    }
    let password_c_text =
        password_text.map(|password_text| make_c_text(password_text.get_byte_slice()));
    // SAFETY: the archive is open; libzip copies the password.
    let set_result = unsafe {
        libzip::zip_file_set_encryption(
            archive_pointer,
            entry_index,
            encryption_method as u16,
            password_c_text
                .as_ref()
                .map_or(std::ptr::null(), |password_c_text| password_c_text.as_ptr()),
        )
    };
    PhpValue::Bool(set_result == 0)
}

/// `ZipArchive::setEncryptionName(string $name, int $method, ?string $password = null): bool`
fn run_set_encryption_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let encryption_method = native_context.read_int_argument(1);
    let password_text = native_context.read_optional_string_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let Some(entry_index) =
        locate_name_argument(native_context, open_archive.archive_pointer, &entry_name)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(set_entry_encryption(
        native_context,
        open_archive.archive_pointer,
        entry_index,
        encryption_method,
        password_text,
    ))
}

/// `ZipArchive::setEncryptionIndex(int $index, int $method, ?string $password = null): bool`
fn run_set_encryption_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let encryption_method = native_context.read_int_argument(1);
    let password_text = native_context.read_optional_string_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    Ok(set_entry_encryption(
        native_context,
        open_archive.archive_pointer,
        entry_index as u64,
        encryption_method,
        password_text,
    ))
}

/// `ZipArchive::setCompressionName(string $name, int $method, int $compflags = 0): bool`
fn run_set_compression_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let compression_method = native_context.read_int_argument(1);
    let compression_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let Some(entry_index) =
        locate_name_argument(native_context, open_archive.archive_pointer, &entry_name)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_set_file_compression(
            open_archive.archive_pointer,
            entry_index,
            compression_method as i32,
            compression_flags as u32,
        )
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::setCompressionIndex(int $index, int $method, int $compflags = 0): bool`
fn run_set_compression_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let compression_method = native_context.read_int_argument(1);
    let compression_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_set_file_compression(
            open_archive.archive_pointer,
            entry_index as u64,
            compression_method as i32,
            compression_flags as u32,
        )
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::setMtimeName(string $name, int $timestamp, int $flags = 0): bool`
fn run_set_mtime_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let modify_time = native_context.read_int_argument(1);
    let time_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let Some(entry_index) =
        locate_name_argument(native_context, open_archive.archive_pointer, &entry_name)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_file_set_mtime(
            open_archive.archive_pointer,
            entry_index,
            modify_time as libc::time_t,
            time_flags as u32,
        )
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::setMtimeIndex(int $index, int $timestamp, int $flags = 0): bool`
fn run_set_mtime_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let modify_time = native_context.read_int_argument(1);
    let time_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    // SAFETY: the archive is open.
    let set_result = unsafe {
        libzip::zip_file_set_mtime(
            open_archive.archive_pointer,
            entry_index as u64,
            modify_time as libc::time_t,
            time_flags as u32,
        )
    };
    Ok(PhpValue::Bool(set_result == 0))
}

/// `ZipArchive::deleteIndex(int $index): bool`
fn run_delete_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if entry_index < 0 {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: the archive is open.
    let delete_result =
        unsafe { libzip::zip_delete(open_archive.archive_pointer, entry_index as u64) };
    Ok(PhpValue::Bool(delete_result >= 0))
}

/// `ZipArchive::deleteName(string $name): bool`
fn run_delete_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    if entry_name.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let Some(entry_stat) = stat_path_argument(
        native_context,
        open_archive.archive_pointer,
        &entry_name,
        0,
        "name",
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the archive is open.
    let delete_result =
        unsafe { libzip::zip_delete(open_archive.archive_pointer, entry_stat.entry_index) };
    Ok(PhpValue::Bool(delete_result == 0))
}

/// `ZipArchive::statName(string $name, int $flags = 0): array|false`
fn run_stat_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = check_path_argument(native_context, 0, "name")?;
    let stat_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    Ok(
        match stat_path_argument(
            native_context,
            open_archive.archive_pointer,
            &entry_name,
            stat_flags,
            "name",
        )? {
            Some(entry_stat) => entry_stat.make_stat_array(),
            None => PhpValue::Bool(false),
        },
    )
}

/// `ZipArchive::statIndex(int $index, int $flags = 0): array|false`
fn run_stat_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let stat_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    Ok(
        match stat_entry_index(open_archive.archive_pointer, entry_index, stat_flags) {
            Some(entry_stat) => entry_stat.make_stat_array(),
            None => PhpValue::Bool(false),
        },
    )
}

/// `ZipArchive::locateName(string $name, int $flags = 0): int|false`
fn run_locate_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = check_path_argument(native_context, 0, "name")?;
    let locate_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    if entry_name.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let entry_index = locate_entry_name(
        open_archive.archive_pointer,
        entry_name.get_byte_slice(),
        locate_flags as u32,
    );
    Ok(if entry_index >= 0 {
        PhpValue::Int(entry_index)
    } else {
        PhpValue::Bool(false)
    })
}

/// `ZipArchive::getNameIndex(int $index, int $flags = 0): string|false`
fn run_get_name_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let name_flags = native_context.read_int_argument(1);
    let open_archive = read_open_archive(native_context)?;
    // SAFETY: the archive is open; the name is copied at once.
    let name_pointer = unsafe {
        libzip::zip_get_name(
            open_archive.archive_pointer,
            entry_index as u64,
            name_flags as u32,
        )
    };
    Ok(if name_pointer.is_null() {
        PhpValue::Bool(false)
    } else {
        make_string_value(&read_c_text(name_pointer))
    })
}

/// The `unchange*()` methods' common part: libzip's result as a bool.
fn run_unchange_operation(
    native_context: &mut dyn NativeContext,
    unchange_operation: impl FnOnce(
        &mut dyn NativeContext,
        *mut libzip::zip_t,
    ) -> Result<Option<c_int>, NativeError>,
) -> NativeResult {
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    Ok(PhpValue::Bool(
        unchange_operation(native_context, open_archive.archive_pointer)? == Some(0),
    ))
}

/// `ZipArchive::unchangeArchive(): bool`
fn run_unchange_archive(native_context: &mut dyn NativeContext) -> NativeResult {
    run_unchange_operation(native_context, |_, archive_pointer| {
        // SAFETY: the archive is open.
        Ok(Some(unsafe {
            libzip::zip_unchange_archive(archive_pointer)
        }))
    })
}

/// `ZipArchive::unchangeAll(): bool`
fn run_unchange_all(native_context: &mut dyn NativeContext) -> NativeResult {
    run_unchange_operation(native_context, |_, archive_pointer| {
        // SAFETY: the archive is open.
        Ok(Some(unsafe { libzip::zip_unchange_all(archive_pointer) }))
    })
}

/// `ZipArchive::unchangeIndex(int $index): bool`
fn run_unchange_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    run_unchange_operation(native_context, |_, archive_pointer| {
        if entry_index < 0 {
            return Ok(None);
        }
        // SAFETY: the archive is open.
        Ok(Some(unsafe {
            libzip::zip_unchange(archive_pointer, entry_index as u64)
        }))
    })
}

/// `ZipArchive::unchangeName(string $name): bool`
fn run_unchange_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = native_context.read_string_argument(0);
    run_unchange_operation(native_context, |native_context, archive_pointer| {
        if entry_name.is_empty() {
            return Ok(None);
        }
        let Some(entry_stat) =
            stat_path_argument(native_context, archive_pointer, &entry_name, 0, "name")?
        else {
            return Ok(None);
        };
        // SAFETY: the archive is open.
        Ok(Some(unsafe {
            libzip::zip_unchange(archive_pointer, entry_stat.entry_index)
        }))
    })
}

/// Where `extractTo()` writes: plain paths through the file access, any
/// other wrapper through the streams.
fn stat_target_path(native_context: &mut dyn NativeContext, target_path: &[u8]) -> bool {
    if php_stream::has_wrapper_scheme(target_path) {
        if let Some((wrapper_class, open_path)) =
            php_stream::find_user_wrapper(native_context, target_path)
        {
            // `PHP_STREAM_URL_STAT_QUIET`.
            return php_stream::stat_user_path(
                native_context,
                &wrapper_class,
                [target_path, &open_path],
                2,
            )
            .is_some();
        }
        if !target_path.starts_with(b"file://") {
            return false;
        }
    }
    let plain_path = target_path.strip_prefix(b"file://").unwrap_or(target_path);
    native_context
        .get_file_access()
        .read_file_metadata(&php_stream::make_os_path(plain_path), true)
        .is_ok()
}

/// `php_stream_mkdir()` with `PHP_STREAM_MKDIR_RECURSIVE`, warning when
/// `report_errors`.
fn make_target_folder(
    native_context: &mut dyn NativeContext,
    folder_path: &[u8],
    report_errors: bool,
) -> bool {
    if php_stream::has_wrapper_scheme(folder_path) && !folder_path.starts_with(b"file://") {
        if let Some((wrapper_class, _)) = php_stream::find_user_wrapper(native_context, folder_path)
        {
            let mkdir_options = 1 | if report_errors { 8 } else { 0 };
            return php_stream::run_user_path_method(
                native_context,
                &wrapper_class,
                "mkdir",
                vec![
                    make_string_value(folder_path),
                    PhpValue::Int(0o777),
                    PhpValue::Int(mkdir_options),
                ],
                None,
            );
        }
        return false;
    }
    let plain_path = folder_path.strip_prefix(b"file://").unwrap_or(folder_path);
    match native_context.get_file_access().create_directory(
        &php_stream::make_os_path(plain_path),
        0o777,
        true,
    ) {
        Ok(()) => true,
        Err(io_error) => {
            if report_errors {
                native_context.report_warning(&php_stream::describe_io_error(&io_error));
            }
            false
        }
    }
}

/// php-src's `php_zip_extract_file()`: extracts one entry under
/// `target_path`; false when it failed.
fn extract_entry_file(
    native_context: &mut dyn NativeContext,
    archive_pointer: *mut libzip::zip_t,
    target_path: &[u8],
    entry_name: &[u8],
    entry_index: Option<i64>,
) -> bool {
    let entry_index = match entry_index {
        Some(entry_index) => entry_index,
        None => {
            let located_index = locate_entry_name(archive_pointer, entry_name, 0);
            if located_index < 0 {
                return false;
            }
            located_index
        }
    };
    // `virtual_file_ex(CWD_EXPAND)` then `php_zip_make_relative_path()`.
    let entry_text = make_c_text(entry_name);
    let Some(cleaned_path) = expand_virtual_path(entry_text.as_bytes()) else {
        return false;
    };
    let relative_path = make_relative_path(&cleaned_path);
    if relative_path.len() >= MAX_PATH_LENGTH {
        return false;
    }
    let Some(entry_stat) = stat_entry_index(archive_pointer, entry_index, 0) else {
        return false;
    };
    let is_folder_only = relative_path.len() > 1 && relative_path.last() == Some(&b'/');
    let mut folder_path = target_path.to_vec();
    let mut base_name = Vec::new();
    if is_folder_only {
        folder_path.push(b'/');
        folder_path.extend_from_slice(relative_path);
    } else {
        let folder_part = find_folder_name(relative_path);
        if !folder_part.is_empty() && folder_part != b"." {
            folder_path.push(b'/');
            folder_path.extend_from_slice(folder_part);
        }
        base_name = find_base_name(relative_path).to_vec();
    }
    if !stat_target_path(native_context, &folder_path)
        && !make_target_folder(native_context, &folder_path, true)
    {
        return false;
    }
    if is_folder_only {
        return true;
    }
    let mut full_path = folder_path;
    full_path.push(b'/');
    full_path.extend_from_slice(&base_name);
    if full_path.len() > MAX_PATH_LENGTH {
        native_context.report_warning(&format!(
            "Full extraction path exceed MAXPATHLEN ({MAX_PATH_LENGTH})"
        ));
        return false;
    }
    // SAFETY: the archive is open; the entry is closed below.
    let entry_file = unsafe { libzip::zip_fopen_index(archive_pointer, entry_index as u64, 0) };
    if entry_file.is_null() {
        return false;
    }
    let open_flag = php_stream::StreamOpenFlag {
        report_errors: true,
        ..php_stream::StreamOpenFlag::default()
    };
    let output_resource =
        match php_stream::open_stream(native_context, &full_path, b"w+b", open_flag, None) {
            Ok(Some(output_resource)) => output_resource,
            _ => {
                // SAFETY: the entry is open.
                unsafe { libzip::zip_fclose(entry_file) };
                return false;
            }
        };
    let output_stream = php_stream::PhpStream::find_resource_stream(&output_resource);
    let mut read_buffer = vec![0u8; READ_CHUNK_SIZE];
    let mut read_failed = false;
    loop {
        // SAFETY: libzip writes at most the buffer's length.
        let read_count = unsafe {
            libzip::zip_fread(
                entry_file,
                read_buffer.as_mut_ptr().cast(),
                read_buffer.len() as u64,
            )
        };
        if read_count < 0 {
            read_failed = true;
            break;
        }
        if read_count == 0 {
            break;
        }
        let written_count = output_stream.as_ref().map_or(0, |output_stream| {
            output_stream
                .write_bytes(native_context, &read_buffer[..read_count as usize])
                .unwrap_or(0)
        });
        if written_count != read_count as usize {
            read_failed = true;
            break;
        }
    }
    if read_failed {
        let (error_code, error_message) = describe_entry_error(entry_file);
        if error_code != libzip::ZIP_ER_OK {
            native_context.report_warning(&format!(
                "Cannot extract \"{}\": \"{error_message}\"",
                String::from_utf8_lossy(entry_name)
            ));
        }
        php_stream::close_stream_resource(native_context, &output_resource);
        // SAFETY: the entry is open.
        unsafe { libzip::zip_fclose(entry_file) };
        return false;
    }
    php_stream::close_stream_resource(native_context, &output_resource);
    if !php_stream::has_wrapper_scheme(&full_path) || full_path.starts_with(b"file://") {
        let plain_path = full_path.strip_prefix(b"file://").unwrap_or(&full_path);
        let _ = native_context.get_file_access().set_file_time(
            &php_stream::make_os_path(plain_path),
            entry_stat.modify_time,
            entry_stat.modify_time,
        );
    }
    // SAFETY: the entry is open.
    unsafe { libzip::zip_fclose(entry_file) == 0 }
}

/// php-src's `php_zip_make_relative_path()`: a path made relative, without
/// its leading `/` or `../` parts.
fn make_relative_path(path_bytes: &[u8]) -> &[u8] {
    if path_bytes.first() == Some(&b'/') {
        return &path_bytes[1..];
    }
    let mut scan_index = path_bytes.len();
    loop {
        while scan_index > 0 && path_bytes.get(scan_index) != Some(&b'/') {
            scan_index -= 1;
        }
        if scan_index == 0 {
            return path_bytes;
        }
        if scan_index >= 2 && path_bytes[scan_index - 1] == b'.' {
            return &path_bytes[scan_index + 1..];
        }
        scan_index -= 1;
    }
}

/// php-src's `zend_dirname()`: the folder part of a path (`.` when it has
/// none).
fn find_folder_name(path_bytes: &[u8]) -> &[u8] {
    let mut path_end = path_bytes.len();
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return if path_bytes.is_empty() { b"." } else { b"/" };
    }
    while path_end > 0 && path_bytes[path_end - 1] != b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b".";
    }
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/";
    }
    &path_bytes[..path_end]
}

/// `ZipArchive::extractTo(string $pathto, array|string|null $files = null): bool`
fn run_extract_to(native_context: &mut dyn NativeContext) -> NativeResult {
    let target_path = check_path_argument(native_context, 0, "pathto")?;
    let files_value = native_context.read_argument(1).resolve_reference();
    let open_archive = read_open_archive(native_context)?;
    let target_bytes = target_path.get_byte_slice();
    if target_bytes.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    if !stat_target_path(native_context, target_bytes)
        && !make_target_folder(native_context, target_bytes, false)
    {
        return Ok(PhpValue::Bool(false));
    }
    let archive_pointer = open_archive.archive_pointer;
    match files_value {
        PhpValue::String(file_name) => {
            if !extract_entry_file(
                native_context,
                archive_pointer,
                target_bytes,
                file_name.get_byte_slice(),
                None,
            ) {
                return Ok(PhpValue::Bool(false));
            }
        }
        PhpValue::Array(file_array) => {
            if file_array.is_empty() {
                return Ok(PhpValue::Bool(false));
            }
            for (_, file_value) in file_array.iterate_entry_items() {
                if let PhpValue::String(file_name) = file_value.resolve_reference()
                    && !extract_entry_file(
                        native_context,
                        archive_pointer,
                        target_bytes,
                        file_name.get_byte_slice(),
                        None,
                    )
                {
                    return Ok(PhpValue::Bool(false));
                }
            }
        }
        _ => {
            // SAFETY: the archive is open.
            let entry_count = unsafe { libzip::zip_get_num_entries(archive_pointer, 0) };
            if entry_count == -1 {
                native_context.report_warning("Illegal archive");
                return Ok(PhpValue::Bool(false));
            }
            for entry_index in 0..entry_count {
                // SAFETY: the archive is open; the name is copied at once.
                let name_pointer = unsafe {
                    libzip::zip_get_name(
                        archive_pointer,
                        entry_index as u64,
                        libzip::ZIP_FL_UNCHANGED,
                    )
                };
                if name_pointer.is_null() {
                    return Ok(PhpValue::Bool(false));
                }
                let entry_name = read_c_text(name_pointer);
                if !extract_entry_file(
                    native_context,
                    archive_pointer,
                    target_bytes,
                    &entry_name,
                    Some(entry_index),
                ) {
                    return Ok(PhpValue::Bool(false));
                }
            }
        }
    }
    Ok(PhpValue::Bool(true))
}

/// Reads up to `wanted_length` bytes of an open entry (php-src reads into
/// a buffer of that size; here it grows as data comes, so a forged size
/// can't make it allocate). `None` for a read error.
pub(crate) fn read_entry_bytes(
    entry_file: *mut libzip::zip_file_t,
    wanted_length: u64,
) -> Option<Vec<u8>> {
    let mut entry_bytes = Vec::new();
    let mut read_buffer = vec![0u8; READ_CHUNK_SIZE];
    while (entry_bytes.len() as u64) < wanted_length {
        let chunk_length = (wanted_length - entry_bytes.len() as u64).min(READ_CHUNK_SIZE as u64);
        // SAFETY: libzip writes at most `chunk_length` bytes.
        let read_count =
            unsafe { libzip::zip_fread(entry_file, read_buffer.as_mut_ptr().cast(), chunk_length) };
        if read_count < 0 {
            return None;
        }
        if read_count == 0 {
            break;
        }
        entry_bytes.extend_from_slice(&read_buffer[..read_count as usize]);
    }
    Some(entry_bytes)
}

/// php-src's `php_zip_get_from()`: an entry's contents, by name or index.
fn read_entry_contents(
    native_context: &mut dyn NativeContext,
    open_archive: &OpenArchive,
    entry_stat: &EntryStat,
    entry_target: Result<i64, &PhpString>,
    mut wanted_length: i64,
    read_flags: i64,
) -> NativeResult {
    if wanted_length < 1 {
        wanted_length = entry_stat.entry_size as i64;
    }
    let entry_file = match entry_target {
        Ok(entry_index) => {
            if entry_index < 0 {
                return Ok(PhpValue::Bool(false));
            }
            // SAFETY: the archive is open.
            unsafe {
                libzip::zip_fopen_index(
                    open_archive.archive_pointer,
                    entry_index as u64,
                    read_flags as u32,
                )
            }
        }
        Err(entry_name) => {
            let name_text = make_c_text(entry_name.get_byte_slice());
            // SAFETY: the archive is open.
            unsafe {
                libzip::zip_fopen(
                    open_archive.archive_pointer,
                    name_text.as_ptr(),
                    read_flags as u32,
                )
            }
        }
    };
    if entry_file.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let mut entry_bytes = read_entry_bytes(entry_file, wanted_length.max(0) as u64);
    if let Some(read_bytes) = &entry_bytes
        && read_bytes.len() as u64 == entry_stat.entry_size
    {
        // Read past the last byte, so libzip checks the CRC.
        let mut extra_byte = 0u8;
        // SAFETY: libzip writes at most one byte.
        if unsafe { libzip::zip_fread(entry_file, (&mut extra_byte as *mut u8).cast(), 1) } < 0 {
            entry_bytes = None;
        }
    }
    let Some(entry_bytes) = entry_bytes else {
        let (_, error_message) = describe_entry_error(entry_file);
        native_context.report_warning(&format!("Cannot read entry: {error_message}"));
        // SAFETY: the entry is open.
        unsafe { libzip::zip_fclose(entry_file) };
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the entry is open.
    unsafe { libzip::zip_fclose(entry_file) };
    Ok(make_string_value(&entry_bytes))
}

/// `ZipArchive::getFromName(string $name, int $len = 0, int $flags = 0): string|false`
fn run_get_from_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = check_path_argument(native_context, 0, "name")?;
    let wanted_length = native_context.read_int_argument(1);
    let read_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    let Some(entry_stat) = stat_path_argument(
        native_context,
        open_archive.archive_pointer,
        &entry_name,
        read_flags,
        "name",
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    read_entry_contents(
        native_context,
        &open_archive,
        &entry_stat,
        Err(&entry_name),
        wanted_length,
        read_flags,
    )
}

/// `ZipArchive::getFromIndex(int $index, int $len = 0, int $flags = 0): string|false`
fn run_get_from_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let wanted_length = native_context.read_int_argument(1);
    let read_flags = native_context.read_int_argument(2);
    let open_archive = read_open_archive(native_context)?;
    let Some(entry_stat) = stat_entry_index(open_archive.archive_pointer, entry_index, read_flags)
    else {
        return Ok(PhpValue::Bool(false));
    };
    read_entry_contents(
        native_context,
        &open_archive,
        &entry_stat,
        Ok(entry_index),
        wanted_length,
        read_flags,
    )
}

/// php-src's `php_zip_get_stream()`: a read stream on an entry, found by
/// name (`entry_target` `Err`) or index.
fn open_entry_stream(
    native_context: &mut dyn NativeContext,
    entry_target: Result<i64, PhpString>,
    stream_flags: i64,
) -> NativeResult {
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let entry_stat = match &entry_target {
        Ok(entry_index) => {
            stat_entry_index(open_archive.archive_pointer, *entry_index, stream_flags)
        }
        Err(entry_name) => stat_path_argument(
            native_context,
            open_archive.archive_pointer,
            entry_name,
            stream_flags,
            "name",
        )?,
    };
    let Some(entry_stat) = entry_stat else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the archive is open; the stream closes the entry.
    let entry_file = unsafe {
        libzip::zip_fopen_index(
            open_archive.archive_pointer,
            entry_stat.entry_index,
            stream_flags as u32,
        )
    };
    if entry_file.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let stream_opening: NativeStreamOpening = ZipEntryStream::create_opening(
        entry_file,
        std::ptr::null_mut(),
        Some(open_archive.shared_archive.clone()),
        entry_stat.entry_name.clone(),
    );
    Ok(PhpValue::Resource(
        php_stream::register_named_native_stream(stream_opening, b"rb", &entry_stat.entry_name),
    ))
}

/// `ZipArchive::getStreamIndex(int $index, int $flags = 0)`
fn run_get_stream_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_index = native_context.read_int_argument(0);
    let stream_flags = native_context.read_int_argument(1);
    open_entry_stream(native_context, Ok(entry_index), stream_flags)
}

/// `ZipArchive::getStreamName(string $name, int $flags = 0)`
fn run_get_stream_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = check_path_argument(native_context, 0, "name")?;
    let stream_flags = native_context.read_int_argument(1);
    open_entry_stream(native_context, Err(entry_name), stream_flags)
}

/// `ZipArchive::getStream(string $name)`
fn run_get_stream(native_context: &mut dyn NativeContext) -> NativeResult {
    let entry_name = check_path_argument(native_context, 0, "name")?;
    open_entry_stream(native_context, Err(entry_name), 0)
}

/// The context `zip_close()`'s callbacks run in.
///
/// # Safety
///
/// `callback_state` is the [`CallbackHub`] the callback was registered
/// with, which outlives its archive.
unsafe fn read_callback_context(
    callback_state: *mut c_void,
) -> Option<(&'static CallbackHub, &'static mut dyn NativeContext)> {
    // SAFETY: as documented; the context pointer is set only while
    // close_with_context runs.
    unsafe {
        let callback_hub = &*callback_state.cast::<CallbackHub>();
        let context_pointer = callback_hub.callback_context.get()?;
        Some((callback_hub, &mut *context_pointer))
    }
}

/// php-src's `php_zip_progress_callback()`.
unsafe extern "C" fn run_progress_trampoline(
    _archive_pointer: *mut libzip::zip_t,
    progress_state: c_double,
    callback_state: *mut c_void,
) {
    // SAFETY: libzip passes back the state it was given.
    let Some((callback_hub, native_context)) = (unsafe { read_callback_context(callback_state) })
    else {
        return;
    };
    let Some(progress_callback) = callback_hub.progress_callback.borrow().clone() else {
        return;
    };
    if let Err(native_error) =
        native_context.call_value(&progress_callback, vec![PhpValue::Float(progress_state)])
    {
        native_context.keep_pending_error(native_error);
    }
}

/// php-src's `php_zip_cancel_callback()`: nonzero cancels.
unsafe extern "C" fn run_cancel_trampoline(
    _archive_pointer: *mut libzip::zip_t,
    callback_state: *mut c_void,
) -> c_int {
    // SAFETY: libzip passes back the state it was given.
    let Some((callback_hub, native_context)) = (unsafe { read_callback_context(callback_state) })
    else {
        return 0;
    };
    let Some(cancel_callback) = callback_hub.cancel_callback.borrow().clone() else {
        return 0;
    };
    let callback_result = match native_context.call_value(&cancel_callback, Vec::new()) {
        Ok(callback_result) => callback_result.resolve_reference(),
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            return -1;
        }
    };
    let cancel_value = match &callback_result {
        PhpValue::Null | PhpValue::Bool(false) => 0,
        PhpValue::Bool(true) => 1,
        PhpValue::Int(int_value) => *int_value,
        PhpValue::Float(_) => native_context.convert_to_int(&callback_result),
        PhpValue::String(string_value)
            if nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(
                string_value.get_byte_slice(),
                true,
            )
            .is_some() =>
        {
            native_context.convert_to_int(&callback_result)
        }
        _ => {
            native_context.keep_pending_error(NativeError::create_type_error(format!(
                "Return value of callback provided to ZipArchive::registerCancelCallback() must be of type int, {} returned",
                php_stream::describe_value_name(&callback_result)
            )));
            return -1;
        }
    };
    cancel_value as c_int
}

/// `ZipArchive::registerProgressCallback(float $rate, callable $callback): bool`
fn run_register_progress_callback(native_context: &mut dyn NativeContext) -> NativeResult {
    let progress_rate = native_context.read_float_argument(0);
    let progress_callback = native_context.read_argument(1);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let shared_archive = &open_archive.shared_archive;
    // SAFETY: the state is the callback hub, which outlives the archive.
    let register_result = unsafe {
        libzip::zip_register_progress_callback_with_state(
            open_archive.archive_pointer,
            progress_rate,
            Some(run_progress_trampoline),
            None,
            shared_archive.callback_hub.get_state_pointer(),
        )
    };
    if register_result != 0 {
        return Ok(PhpValue::Bool(false));
    }
    *shared_archive.callback_hub.progress_callback.borrow_mut() = Some(progress_callback);
    Ok(PhpValue::Bool(true))
}

/// `ZipArchive::registerCancelCallback(callable $callback): bool`
fn run_register_cancel_callback(native_context: &mut dyn NativeContext) -> NativeResult {
    let cancel_callback = native_context.read_argument(0);
    let open_archive = read_open_archive(native_context)?;
    open_archive.check_not_closing()?;
    let shared_archive = &open_archive.shared_archive;
    // SAFETY: as for the progress callback.
    let register_result = unsafe {
        libzip::zip_register_cancel_callback_with_state(
            open_archive.archive_pointer,
            Some(run_cancel_trampoline),
            None,
            shared_archive.callback_hub.get_state_pointer(),
        )
    };
    if register_result != 0 {
        return Ok(PhpValue::Bool(false));
    }
    *shared_archive.callback_hub.cancel_callback.borrow_mut() = Some(cancel_callback);
    Ok(PhpValue::Bool(true))
}

/// `ZipArchive::isCompressionMethodSupported(int $method, bool $enc = true): bool`
fn run_is_compression_method_supported(native_context: &mut dyn NativeContext) -> NativeResult {
    let compression_method = native_context.read_int_argument(0);
    let for_compress = native_context.read_bool_argument(1);
    // SAFETY: a pure lookup.
    let is_supported = unsafe {
        libzip::zip_compression_method_supported(
            compression_method as i32,
            c_int::from(for_compress),
        )
    };
    Ok(PhpValue::Bool(is_supported != 0))
}

/// `ZipArchive::isEncryptionMethodSupported(int $method, bool $enc = true): bool`
fn run_is_encryption_method_supported(native_context: &mut dyn NativeContext) -> NativeResult {
    let encryption_method = native_context.read_int_argument(0);
    let for_encode = native_context.read_bool_argument(1);
    // SAFETY: a pure lookup.
    let is_supported = unsafe {
        libzip::zip_encryption_method_supported(encryption_method as u16, c_int::from(for_encode))
    };
    Ok(PhpValue::Bool(is_supported != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_paths_relative_like_php() {
        assert_eq!(make_relative_path(b"/etc/passwd"), b"etc/passwd");
        assert_eq!(make_relative_path(b"../../evil.txt"), b"evil.txt");
        assert_eq!(make_relative_path(b"a/b.txt"), b"a/b.txt");
        assert_eq!(make_relative_path(b"../a/b.txt"), b"a/b.txt");
        assert_eq!(find_folder_name(b"a/b/c.txt"), b"a/b");
        assert_eq!(find_folder_name(b"c.txt"), b".");
        assert_eq!(find_base_name(b"a/b/c.txt"), b"c.txt");
    }
}
