//! User stream wrappers (`stream_wrapper_register()`), ported from
//! php-src's `main/streams/userspace.c`: a PHP class whose methods
//! (`stream_open()`, `stream_read()`, `url_stat()`, `dir_opendir()`, ...)
//! do what a wrapper's operations do.
//!
//! The stream's state is taken out of the stream while a method runs
//! (see `PhpStream::run_with_state`), so a method that uses the same
//! stream finds it busy rather than borrowed. Warnings are reported where
//! php-src reports them, between the method calls. An exception a method
//! throws is kept pending (`NativeContext::keep_pending_error`): the
//! operation fails and the exception is thrown when the built-in function
//! returns.

use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpReference, PhpString, PhpValue};

use crate::file_access::{FileKind, FileLockKind, FileMetadata};
use crate::{NativeContext, NativeContextShortcut};

use super::{ResourceHandle, describe_value_name};

/// `PHP_STREAM_OPTION_BLOCKING`.
pub(crate) const STREAM_OPTION_BLOCKING: i64 = 1;
/// `PHP_STREAM_OPTION_READ_BUFFER`.
pub(crate) const STREAM_OPTION_READ_BUFFER: i64 = 2;
/// `PHP_STREAM_OPTION_WRITE_BUFFER`.
pub(crate) const STREAM_OPTION_WRITE_BUFFER: i64 = 3;
/// `PHP_STREAM_OPTION_READ_TIMEOUT`.
pub(crate) const STREAM_OPTION_READ_TIMEOUT: i64 = 4;

/// A registered wrapper class (php-src's `php_user_stream_wrapper`).
#[derive(Clone)]
pub struct UserWrapperClass {
    pub(crate) class_name: PhpString,
    /// Registered with `STREAM_IS_URL`: a remote wrapper.
    pub(crate) is_url_wrapper: bool,
    /// The "stream factory" resource php-src registers with it, alive
    /// while the wrapper is.
    pub(crate) _factory_resource: ResourceHandle,
}

/// An open user stream or directory: the wrapper object its methods run
/// on.
pub(crate) struct UserStream {
    pub(crate) wrapper_object: ObjectHandle,
    pub(crate) class_name: PhpString,
    pub(crate) is_url_wrapper: bool,
}

/// Why opening through a user wrapper failed.
pub(crate) enum UserOpenFailure {
    /// The message the open's warning ends with.
    LoggedMessage(String),
    /// Nothing to say ("operation failed").
    OperationFailure,
    /// A method threw: no warning.
    ThrownError,
}

impl UserWrapperClass {
    /// Whether both are the same registered wrapper (`rename()` stays
    /// within one).
    pub fn is_same_class(&self, other_class: &UserWrapperClass) -> bool {
        self._factory_resource
            .is_same_resource(&other_class._factory_resource)
    }

    fn get_class_text(&self) -> String {
        self.class_name.convert_to_lossy_text()
    }
}

impl UserStream {
    fn get_class_text(&self) -> String {
        self.class_name.convert_to_lossy_text()
    }
}

/// php-src's `user_wrapper_opener()`: a new wrapper object, then its
/// `stream_open($path, $mode, $options, &$opened_path)`.
pub(crate) fn open_user_stream(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    open_options: i64,
    stream_context: Option<ResourceHandle>,
) -> Result<(UserStream, Option<PhpString>), UserOpenFailure> {
    let Some(wrapper_object) = create_wrapper_object(native_context, wrapper_class, stream_context)
    else {
        return Err(UserOpenFailure::OperationFailure);
    };
    let user_stream = UserStream {
        wrapper_object,
        class_name: wrapper_class.class_name.clone(),
        is_url_wrapper: wrapper_class.is_url_wrapper,
    };
    if !has_user_method(native_context, &user_stream, "stream_open") {
        return Err(UserOpenFailure::LoggedMessage(format!(
            "\"{}::stream_open\" is not implemented",
            wrapper_class.get_class_text()
        )));
    }
    let opened_path = PhpReference::create_reference(PhpValue::Null);
    let open_result = native_context.call_method(
        &user_stream.wrapper_object,
        "stream_open",
        vec![
            PhpValue::String(PhpString::from(path_bytes)),
            PhpValue::String(PhpString::from(mode_bytes)),
            PhpValue::Int(open_options),
            PhpValue::Reference(opened_path.clone()),
        ],
    );
    match open_result {
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            Err(UserOpenFailure::ThrownError)
        }
        Ok(return_value) if native_context.convert_to_bool(&return_value) => {
            let opened_path = match opened_path.get_value() {
                PhpValue::String(opened_path) => Some(opened_path),
                _ => None,
            };
            Ok((user_stream, opened_path))
        }
        Ok(_) => Err(UserOpenFailure::LoggedMessage(format!(
            "\"{}::stream_open\" call failed",
            wrapper_class.get_class_text()
        ))),
    }
}

/// php-src's `user_wrapper_opendir()`: `dir_opendir($path, $options)`.
pub(crate) fn open_user_directory(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    path_bytes: &[u8],
    open_options: i64,
    stream_context: Option<ResourceHandle>,
) -> Result<UserStream, UserOpenFailure> {
    let Some(wrapper_object) = create_wrapper_object(native_context, wrapper_class, stream_context)
    else {
        return Err(UserOpenFailure::OperationFailure);
    };
    let user_stream = UserStream {
        wrapper_object,
        class_name: wrapper_class.class_name.clone(),
        is_url_wrapper: wrapper_class.is_url_wrapper,
    };
    if !has_user_method(native_context, &user_stream, "dir_opendir") {
        return Err(UserOpenFailure::LoggedMessage(format!(
            "\"{}::dir_opendir\" is not implemented",
            wrapper_class.get_class_text()
        )));
    }
    match native_context.call_method(
        &user_stream.wrapper_object,
        "dir_opendir",
        vec![
            PhpValue::String(PhpString::from(path_bytes)),
            PhpValue::Int(open_options),
        ],
    ) {
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            Err(UserOpenFailure::ThrownError)
        }
        Ok(return_value) if native_context.convert_to_bool(&return_value) => Ok(user_stream),
        Ok(_) => Err(UserOpenFailure::LoggedMessage(format!(
            "\"{}::dir_opendir\" call failed",
            wrapper_class.get_class_text()
        ))),
    }
}

/// php-src's `php_userstreamop_read()`: `stream_read($count)`, then
/// `stream_eof()`. The bytes (`None` for php-src's -1) and whether the
/// stream is at its end.
pub(crate) fn read_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    requested_count: usize,
) -> (Option<Vec<u8>>, bool) {
    // php-src checks for an exception before the missing method, so a
    // missing `stream_read()` fails without its warning.
    if !has_user_method(native_context, user_stream, "stream_read") {
        return (None, false);
    }
    let Some(read_value) = call_user_method(
        native_context,
        user_stream,
        "stream_read",
        vec![PhpValue::Int(requested_count as i64)],
    ) else {
        return (None, false);
    };
    if matches!(read_value, PhpValue::Bool(false)) {
        return (None, false);
    }
    let read_text = match native_context.convert_to_string(&read_value) {
        Ok(read_text) => read_text,
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            return (None, false);
        }
    };
    let mut read_bytes = read_text.get_byte_slice().to_vec();
    if read_bytes.len() > requested_count {
        native_context.report_warning(&format!(
            "{}::stream_read - read {} bytes more data than requested ({} read, {} max) - excess data will be lost",
            user_stream.get_class_text(),
            read_bytes.len() - requested_count,
            read_bytes.len(),
            requested_count
        ));
        read_bytes.truncate(requested_count);
    }
    if !has_user_method(native_context, user_stream, "stream_eof") {
        native_context.report_warning(&format!(
            "{}::stream_eof is not implemented! Assuming EOF",
            user_stream.get_class_text()
        ));
        return (None, true);
    }
    match call_user_method(native_context, user_stream, "stream_eof", Vec::new()) {
        None => (None, true),
        Some(eof_value) => {
            let is_eof = native_context.convert_to_bool(&eof_value);
            (Some(read_bytes), is_eof)
        }
    }
}

/// php-src's `php_userstreamop_write()`: `stream_write($data)`; how many
/// bytes it wrote, `None` for -1.
pub(crate) fn write_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    written_bytes: &[u8],
) -> Option<usize> {
    if !has_user_method(native_context, user_stream, "stream_write") {
        native_context.report_warning(&format!(
            "{}::stream_write is not implemented!",
            user_stream.get_class_text()
        ));
        return None;
    }
    let written_value = call_user_method(
        native_context,
        user_stream,
        "stream_write",
        vec![PhpValue::String(PhpString::from(written_bytes))],
    )?;
    if matches!(written_value, PhpValue::Bool(false)) {
        return None;
    }
    let written_count = native_context.convert_to_int(&written_value);
    if written_count < 0 {
        return None;
    }
    let written_count = written_count as usize;
    if written_count > written_bytes.len() {
        native_context.report_warning(&format!(
            "{}::stream_write wrote {} bytes more data than requested ({} written, {} max)",
            user_stream.get_class_text(),
            written_count - written_bytes.len(),
            written_count,
            written_bytes.len()
        ));
        return Some(written_bytes.len());
    }
    Some(written_count)
}

/// php-src's `php_userstreamop_seek()`: `stream_seek($offset, $whence)`,
/// then `stream_tell()`. `Err(())` when there is no `stream_seek()` (the
/// stream can't seek), else the new position or `None`.
pub(crate) fn seek_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    seek_offset: i64,
    seek_whence: i64,
) -> Result<Option<i64>, ()> {
    if !has_user_method(native_context, user_stream, "stream_seek") {
        return Err(());
    }
    let Some(seek_value) = call_user_method(
        native_context,
        user_stream,
        "stream_seek",
        vec![PhpValue::Int(seek_offset), PhpValue::Int(seek_whence)],
    ) else {
        return Ok(None);
    };
    if !native_context.convert_to_bool(&seek_value) {
        return Ok(None);
    }
    if !has_user_method(native_context, user_stream, "stream_tell") {
        native_context.report_warning(&format!(
            "{}::stream_tell is not implemented!",
            user_stream.get_class_text()
        ));
        return Ok(None);
    }
    match call_user_method(native_context, user_stream, "stream_tell", Vec::new()) {
        Some(PhpValue::Int(new_position)) => Ok(Some(new_position)),
        _ => Ok(None),
    }
}

/// php-src's `php_userstreamop_flush()`: `stream_flush()`; false when it
/// is missing or says so.
pub(crate) fn flush_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
) -> bool {
    if !has_user_method(native_context, user_stream, "stream_flush") {
        return false;
    }
    call_user_method(native_context, user_stream, "stream_flush", Vec::new())
        .is_some_and(|flush_value| native_context.convert_to_bool(&flush_value))
}

/// php-src's `php_userstreamop_stat()`: `stream_stat()`.
pub(crate) fn stat_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
) -> Option<FileMetadata> {
    if !has_user_method(native_context, user_stream, "stream_stat") {
        native_context.report_warning(&format!(
            "{}::stream_stat is not implemented!",
            user_stream.get_class_text()
        ));
        return None;
    }
    match call_user_method(native_context, user_stream, "stream_stat", Vec::new())? {
        PhpValue::Array(stat_array) => Some(convert_stat_array(native_context, &stat_array)),
        _ => None,
    }
}

/// php-src's `user_stream_set_check_liveliness()` (`feof()`): whether the
/// stream goes on, from `stream_eof()`.
pub(crate) fn check_user_liveness(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
) -> bool {
    if !has_user_method(native_context, user_stream, "stream_eof") {
        native_context.report_warning(&format!(
            "{}::stream_eof is not implemented! Assuming EOF",
            user_stream.get_class_text()
        ));
        return false;
    }
    match call_user_method(native_context, user_stream, "stream_eof", Vec::new()) {
        None => false,
        Some(PhpValue::Bool(is_eof)) => !is_eof,
        Some(other_value) => {
            native_context.report_warning(&format!(
                "{}::stream_eof value must be of type bool, {} given",
                user_stream.get_class_text(),
                describe_value_name(&other_value)
            ));
            false
        }
    }
}

/// php-src's `user_stream_set_locking()`: `stream_lock($operation)`;
/// `lock_request` `None` asks whether locking works (php-src's
/// `stream_lock(0)`). `None` when the answer isn't a bool.
pub(crate) fn lock_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    lock_request: Option<(FileLockKind, bool)>,
) -> Option<std::io::Result<()>> {
    let lock_operation = match lock_request {
        None => 0,
        Some((lock_kind, is_nonblocking)) => {
            let kind_bits = match lock_kind {
                FileLockKind::SharedLock => 1,
                FileLockKind::ExclusiveLock => 2,
                FileLockKind::ReleaseLock => 3,
            };
            kind_bits | if is_nonblocking { 4 } else { 0 }
        }
    };
    let lock_failure = || Err(std::io::Error::other("the user stream refused the lock"));
    if !has_user_method(native_context, user_stream, "stream_lock") {
        if lock_operation == 0 {
            return Some(Ok(()));
        }
        native_context.report_warning(&format!(
            "{}::stream_lock is not implemented!",
            user_stream.get_class_text()
        ));
        return Some(lock_failure());
    }
    match call_user_method(
        native_context,
        user_stream,
        "stream_lock",
        vec![PhpValue::Int(lock_operation)],
    ) {
        None => Some(lock_failure()),
        Some(PhpValue::Bool(true)) => Some(Ok(())),
        Some(PhpValue::Bool(false)) => Some(lock_failure()),
        Some(_) => None,
    }
}

/// php-src's `user_stream_set_truncation()`: `stream_truncate($size)`.
pub(crate) fn truncate_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    new_size: u64,
) -> bool {
    let Ok(new_size) = i64::try_from(new_size) else {
        return false;
    };
    if !has_user_method(native_context, user_stream, "stream_truncate") {
        native_context.report_warning(&format!(
            "{}::stream_truncate is not implemented!",
            user_stream.get_class_text()
        ));
        return false;
    }
    match call_user_method(
        native_context,
        user_stream,
        "stream_truncate",
        vec![PhpValue::Int(new_size)],
    ) {
        None => false,
        Some(PhpValue::Bool(is_truncated)) => is_truncated,
        Some(other_value) => {
            native_context.report_warning(&format!(
                "{}::stream_truncate value must be of type bool, {} given",
                user_stream.get_class_text(),
                describe_value_name(&other_value)
            ));
            false
        }
    }
}

/// php-src's `user_stream_set_option()`:
/// `stream_set_option($option, $value, $extra)`; whether it worked.
pub(crate) fn set_user_option(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    [option_code, option_value]: [i64; 2],
    extra_value: PhpValue,
) -> bool {
    if !has_user_method(native_context, user_stream, "stream_set_option") {
        native_context.report_warning(&format!(
            "{}::stream_set_option is not implemented!",
            user_stream.get_class_text()
        ));
        return false;
    }
    call_user_method(
        native_context,
        user_stream,
        "stream_set_option",
        vec![
            PhpValue::Int(option_code),
            PhpValue::Int(option_value),
            extra_value,
        ],
    )
    .is_some_and(|set_value| native_context.convert_to_bool(&set_value))
}

/// php-src's `php_userstreamop_readdir()`: `dir_readdir()`; `None` after
/// the last entry.
pub(crate) fn read_user_directory(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
) -> Option<Vec<u8>> {
    if !has_user_method(native_context, user_stream, "dir_readdir") {
        native_context.report_warning(&format!(
            "{}::dir_readdir is not implemented!",
            user_stream.get_class_text()
        ));
        return None;
    }
    let entry_value = call_user_method(native_context, user_stream, "dir_readdir", Vec::new())?;
    if matches!(entry_value, PhpValue::Bool(_)) {
        return None;
    }
    match native_context.convert_to_string(&entry_value) {
        Ok(entry_name) => Some(entry_name.get_byte_slice().to_vec()),
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            None
        }
    }
}

/// `stream_close()` or `dir_closedir()`, when the class has it.
pub(crate) fn close_user_stream(
    native_context: &mut dyn NativeContext,
    user_stream: UserStream,
    method_name: &str,
) {
    if has_user_method(native_context, &user_stream, method_name) {
        call_user_method(native_context, &user_stream, method_name, Vec::new());
    }
}

/// A user wrapper's operation on a path, which php-src runs on a new
/// wrapper object: `url_stat()`, `unlink()`, `rename()`, `mkdir()`,
/// `rmdir()`, `stream_metadata()`. `None` when the object can't be made
/// or the method isn't there (after php-src's warning).
pub(crate) fn call_path_method(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    method_name: &str,
    argument_items: Vec<PhpValue>,
    stream_context: Option<ResourceHandle>,
) -> Option<PhpValue> {
    let wrapper_object = create_wrapper_object(native_context, wrapper_class, stream_context)?;
    let user_stream = UserStream {
        wrapper_object,
        class_name: wrapper_class.class_name.clone(),
        is_url_wrapper: wrapper_class.is_url_wrapper,
    };
    if !has_user_method(native_context, &user_stream, method_name) {
        native_context.report_warning(&format!(
            "{}::{method_name} is not implemented!",
            wrapper_class.get_class_text()
        ));
        return None;
    }
    call_user_method(native_context, &user_stream, method_name, argument_items)
}

/// php-src's `statbuf_from_array()`: the fields a `url_stat()` or
/// `stream_stat()` array has (missing ones are 0).
pub(crate) fn convert_stat_array(
    native_context: &mut dyn NativeContext,
    stat_array: &PhpArray,
) -> FileMetadata {
    let mut read_field = |field_name: &str| -> i64 {
        stat_array
            .get_value(&ArrayKey::String(PhpString::from(field_name)))
            .map(|field_value| native_context.convert_to_int(&field_value.resolve_reference()))
            .unwrap_or(0)
    };
    let file_mode = read_field("mode") as u32;
    let file_kind = match file_mode & 0o170000 {
        0o100000 => FileKind::PlainFile,
        0o040000 => FileKind::DirectoryNode,
        0o120000 => FileKind::SymbolicLink,
        0o010000 => FileKind::NamedPipe,
        0o020000 => FileKind::CharDevice,
        0o060000 => FileKind::BlockDevice,
        0o140000 => FileKind::UnixSocket,
        _ => FileKind::UnknownKind,
    };
    FileMetadata {
        file_kind,
        file_mode,
        device_id: read_field("dev") as u64,
        inode_number: read_field("ino") as u64,
        link_count: read_field("nlink") as u64,
        user_id: read_field("uid") as u32,
        group_id: read_field("gid") as u32,
        special_device_id: read_field("rdev") as u64,
        file_size: read_field("size") as u64,
        access_time: read_field("atime"),
        modify_time: read_field("mtime"),
        change_time: read_field("ctime"),
        block_size: read_field("blksize") as u64,
        block_count: read_field("blocks") as u64,
    }
}

/// Whether the wrapper object has the method (php-src's
/// `zend_call_method_if_exists()`, which counts `__call`).
pub(crate) fn has_user_method(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    method_name: &str,
) -> bool {
    let callable_value = PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::Object(user_stream.wrapper_object.clone()),
        PhpValue::from(method_name),
    ]));
    native_context.check_callable(&callable_value)
}

/// Calls a method of the wrapper object; `None` when it threw (the
/// exception stays pending).
pub(crate) fn call_user_method(
    native_context: &mut dyn NativeContext,
    user_stream: &UserStream,
    method_name: &str,
    argument_items: Vec<PhpValue>,
) -> Option<PhpValue> {
    match native_context.call_method(&user_stream.wrapper_object, method_name, argument_items) {
        Ok(return_value) => Some(return_value.resolve_reference()),
        Err(native_error) => {
            native_context.keep_pending_error(native_error);
            None
        }
    }
}

/// php-src's `user_stream_create_object()`: an object of the wrapper class
/// with `$context` set, then its constructor run. `None` for a class that
/// can't be instantiated.
fn create_wrapper_object(
    native_context: &mut dyn NativeContext,
    wrapper_class: &UserWrapperClass,
    stream_context: Option<ResourceHandle>,
) -> Option<ObjectHandle> {
    let wrapper_object = native_context
        .create_bare_object(&wrapper_class.get_class_text())
        .ok()?;
    let context_value = stream_context.map_or(PhpValue::Null, PhpValue::Resource);
    if let Err(native_error) = native_context.get_engine_inspector().write_scoped_property(
        &wrapper_object,
        wrapper_class.class_name.get_byte_slice(),
        b"context",
        context_value,
        false,
    ) {
        native_context.keep_pending_error(native_error);
        return None;
    }
    if native_context.has_method(&wrapper_object, "__construct")
        && let Err(native_error) =
            native_context.call_method(&wrapper_object, "__construct", Vec::new())
    {
        native_context.keep_pending_error(native_error);
        return None;
    }
    Some(wrapper_object)
}
