//! File-system functions that work on paths: tests, `stat()`, reading and
//! writing whole files, directories, path names, `glob()` and
//! `fnmatch()`. Open file handles and directory handles are streams
//! (their own module).

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use nphp_ext_api::php_stream;
use nphp_ext_api::{
    AccessMode, ArrayKey, FileAccess, FileKind, FileMetadata, FileWriteError, FileWriteMode,
    NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpString, PhpValue,
    make_string_value,
};

const FILE_USE_INCLUDE_PATH: i64 = 1;
const FILE_IGNORE_NEW_LINES: i64 = 2;
const FILE_SKIP_EMPTY_LINES: i64 = 4;
const FILE_APPEND: i64 = 8;
const FILE_NO_DEFAULT_CONTEXT: i64 = 16;

/// A path argument as an OS path.
fn read_path_argument(native_context: &mut dyn NativeContext, parameter_index: usize) -> PathBuf {
    let path_text = native_context.read_string_argument(parameter_index);
    PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()))
}

/// The message of an OS error, as C's `strerror()` writes it.
pub fn describe_io_error(io_error: &std::io::Error) -> String {
    match io_error.raw_os_error() {
        Some(error_number) => {
            // SAFETY: strerror returns a pointer to a static message.
            let message_pointer = unsafe { libc::strerror(error_number) };
            if message_pointer.is_null() {
                return io_error.to_string();
            }
            // SAFETY: the pointer is a valid NUL-terminated string.
            unsafe { std::ffi::CStr::from_ptr(message_pointer) }
                .to_string_lossy()
                .into_owned()
        }
        None => io_error.to_string(),
    }
}

/// Whether a path contains a NUL byte, which PHP rejects with a
/// `ValueError` for path parameters.
pub(crate) fn check_path_has_nul(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<(), nphp_ext_api::NativeError> {
    if native_context
        .read_string_argument(parameter_index)
        .get_byte_slice()
        .contains(&0)
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(())
}

/// What `file_exists()` and the `is_*()` functions check.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PathCheck {
    Exists,
    RegularFile,
    Directory,
    SymbolicLink,
    Readable,
    Writable,
    Executable,
}

/// The file tests: `file_exists()`, `is_dir()`, ... A path with a NUL
/// byte is false (no error), as in PHP. A user wrapper's path is checked
/// on what its `url_stat()` gives (php-src's `php_stat()`).
fn test_path(native_context: &mut dyn NativeContext, path_check: PathCheck) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    if path_text.get_byte_slice().contains(&0) || path_text.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    if let Some(path_operations) =
        php_stream::find_native_path_operations(native_context, path_text.get_byte_slice())
    {
        let stat_flags = 2 | i64::from(path_check == PathCheck::SymbolicLink);
        return Ok(PhpValue::Bool(
            (path_operations.stat_url)(native_context, path_text.get_byte_slice(), stat_flags)
                .is_some_and(|file_metadata| check_wrapper_metadata(&file_metadata, path_check)),
        ));
    }
    // An extension's wrapper (`compress.zlib://`) has no `url_stat()`.
    if php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice()).is_some() {
        return Ok(PhpValue::Bool(false));
    }
    if let Some((wrapper_class, open_path)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        // `STREAM_URL_STAT_QUIET` and `STREAM_URL_STAT_IGNORE_OPEN_BASEDIR`,
        // and `STREAM_URL_STAT_LINK` for a link.
        let stat_flags = 6 | i64::from(path_check == PathCheck::SymbolicLink);
        let Some(file_metadata) = php_stream::stat_user_path(
            native_context,
            &wrapper_class,
            [path_text.get_byte_slice(), &open_path],
            stat_flags,
        ) else {
            return Ok(PhpValue::Bool(false));
        };
        return Ok(PhpValue::Bool(check_wrapper_metadata(
            &file_metadata,
            path_check,
        )));
    }
    let path_bytes = path_text.get_byte_slice();
    let local_path = php_stream::strip_file_scheme(path_bytes).unwrap_or(path_bytes);
    let file_path = PathBuf::from(OsStr::from_bytes(local_path));
    let file_access = native_context.get_file_access();
    let file_access = file_access.as_ref();
    Ok(PhpValue::Bool(match path_check {
        PathCheck::Exists => file_access.is_path_present(&file_path),
        PathCheck::RegularFile => file_access.is_regular_file(&file_path),
        PathCheck::Directory => file_access.is_directory_path(&file_path),
        PathCheck::SymbolicLink => file_access
            .read_file_metadata(&file_path, false)
            .is_ok_and(|file_metadata| file_metadata.file_kind == FileKind::SymbolicLink),
        PathCheck::Readable => file_access.check_path_access(&file_path, AccessMode::ReadAccess),
        PathCheck::Writable => file_access.check_path_access(&file_path, AccessMode::WriteAccess),
        PathCheck::Executable => {
            file_access.is_regular_file(&file_path)
                && file_access.check_path_access(&file_path, AccessMode::ExecuteAccess)
        }
    }))
}

/// php-src's `php_stat()` on a wrapper's status: the kind of file, or the
/// owner's, the group's or the others' permission bit.
fn check_wrapper_metadata(file_metadata: &FileMetadata, path_check: PathCheck) -> bool {
    // SAFETY: getuid and getgid can't fail.
    let (user_id, group_id) = unsafe { (libc::getuid(), libc::getgid()) };
    let shift_bits = if file_metadata.user_id == user_id {
        6
    } else if file_metadata.group_id == group_id || is_supplementary_group(file_metadata.group_id) {
        3
    } else {
        0
    };
    let has_permission =
        |permission_bit: u32| file_metadata.file_mode & (permission_bit << shift_bits) != 0;
    match path_check {
        PathCheck::Exists => true,
        PathCheck::RegularFile => file_metadata.file_kind == FileKind::PlainFile,
        PathCheck::Directory => file_metadata.file_kind == FileKind::DirectoryNode,
        PathCheck::SymbolicLink => file_metadata.file_kind == FileKind::SymbolicLink,
        PathCheck::Readable => has_permission(0o4),
        PathCheck::Writable => has_permission(0o2),
        PathCheck::Executable => has_permission(0o1),
    }
}

/// Whether the process belongs to the group (`getgroups(2)`).
fn is_supplementary_group(group_id: u32) -> bool {
    // SAFETY: getgroups with 0 only counts the groups.
    let group_count = unsafe { libc::getgroups(0, std::ptr::null_mut()) };
    if group_count <= 0 {
        return false;
    }
    let mut group_items = vec![0 as libc::gid_t; group_count as usize];
    // SAFETY: the buffer holds `group_count` group ids.
    let read_count = unsafe { libc::getgroups(group_count, group_items.as_mut_ptr()) };
    read_count > 0 && group_items[..read_count as usize].contains(&group_id)
}

pub fn run_file_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::Exists)
}

pub fn run_is_file(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::RegularFile)
}

pub fn run_is_dir(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::Directory)
}

pub fn run_is_link(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::SymbolicLink)
}

pub fn run_is_readable(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::Readable)
}

pub fn run_is_writable(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::Writable)
}

pub fn run_is_executable(native_context: &mut dyn NativeContext) -> NativeResult {
    test_path(native_context, PathCheck::Executable)
}

/// A `stat()`-family function: the metadata, or a warning
/// "func(): stat failed for path" and false.
fn read_metadata(
    native_context: &mut dyn NativeContext,
    follow_link: bool,
) -> Option<FileMetadata> {
    let path_text = native_context.read_string_argument(0);
    let path_bytes = path_text.get_byte_slice();
    let file_path = PathBuf::from(OsStr::from_bytes(
        php_stream::strip_file_scheme(path_bytes).unwrap_or(path_bytes),
    ));
    let native_operations =
        php_stream::find_native_path_operations(native_context, path_text.get_byte_slice());
    let is_native_path =
        php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice()).is_some();
    let metadata_result =
        match php_stream::find_user_wrapper(native_context, path_text.get_byte_slice()) {
            _ if native_operations.is_some() => native_operations
                .and_then(|path_operations| {
                    (path_operations.stat_url)(
                        native_context,
                        path_text.get_byte_slice(),
                        i64::from(!follow_link),
                    )
                })
                .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ENOENT)),
            _ if is_native_path => Err(std::io::Error::from_raw_os_error(libc::ENOENT)),
            Some((wrapper_class, open_path)) => php_stream::stat_user_path(
                native_context,
                &wrapper_class,
                [path_text.get_byte_slice(), &open_path],
                4 | i64::from(!follow_link),
            )
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ENOENT)),
            None => native_context
                .get_file_access()
                .read_file_metadata(&file_path, follow_link),
        };
    match metadata_result {
        Ok(file_metadata) if !path_text.get_byte_slice().contains(&0) => Some(file_metadata),
        _ => {
            let failure_word = if follow_link { "stat" } else { "Lstat" };
            native_context.report_warning(&format!(
                "{failure_word} failed for {}",
                path_text.convert_to_lossy_text()
            ));
            None
        }
    }
}

macro_rules! define_stat_function {
    ($($function_name:ident => $read_field:expr),* $(,)?) => {
        $(
            pub fn $function_name(native_context: &mut dyn NativeContext) -> NativeResult {
                Ok(match read_metadata(native_context, true) {
                    Some(file_metadata) => {
                        let read_field: fn(&FileMetadata) -> i64 = $read_field;
                        PhpValue::Int(read_field(&file_metadata))
                    }
                    None => PhpValue::Bool(false),
                })
            }
        )*
    };
}

define_stat_function! {
    run_filesize => |file_metadata| file_metadata.file_size as i64,
    run_filemtime => |file_metadata| file_metadata.modify_time,
    run_fileatime => |file_metadata| file_metadata.access_time,
    run_filectime => |file_metadata| file_metadata.change_time,
    run_fileinode => |file_metadata| file_metadata.inode_number as i64,
    run_fileperms => |file_metadata| i64::from(file_metadata.file_mode),
    run_fileowner => |file_metadata| i64::from(file_metadata.user_id),
    run_filegroup => |file_metadata| i64::from(file_metadata.group_id),
}

pub fn run_filetype(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(file_metadata) = read_metadata(native_context, false) else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::from(match file_metadata.file_kind {
        FileKind::SymbolicLink => "link",
        FileKind::DirectoryNode => "dir",
        FileKind::PlainFile => "file",
        FileKind::NamedPipe => "fifo",
        FileKind::CharDevice => "char",
        FileKind::BlockDevice => "block",
        FileKind::UnixSocket => "socket",
        FileKind::UnknownKind => "unknown",
    }))
}

/// The array `stat()` returns: numbered and named entries.
pub fn build_stat_array(file_metadata: &FileMetadata) -> PhpArray {
    let field_items: [(&str, i64); 13] = [
        ("dev", file_metadata.device_id as i64),
        ("ino", file_metadata.inode_number as i64),
        ("mode", i64::from(file_metadata.file_mode)),
        ("nlink", file_metadata.link_count as i64),
        ("uid", i64::from(file_metadata.user_id)),
        ("gid", i64::from(file_metadata.group_id)),
        ("rdev", file_metadata.special_device_id as i64),
        ("size", file_metadata.file_size as i64),
        ("atime", file_metadata.access_time),
        ("mtime", file_metadata.modify_time),
        ("ctime", file_metadata.change_time),
        ("blksize", file_metadata.block_size as i64),
        ("blocks", file_metadata.block_count as i64),
    ];
    let mut stat_array = PhpArray::create_empty();
    for (field_index, (_, field_value)) in field_items.iter().enumerate() {
        stat_array.set_value(
            ArrayKey::Int(field_index as i64),
            PhpValue::Int(*field_value),
        );
    }
    for (field_name, field_value) in field_items {
        stat_array.set_value(
            ArrayKey::String(PhpString::from(field_name)),
            PhpValue::Int(field_value),
        );
    }
    stat_array
}

pub fn run_stat(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(
        read_metadata(native_context, true).map_or(PhpValue::Bool(false), |file_metadata| {
            PhpValue::Array(build_stat_array(&file_metadata))
        }),
    )
}

pub fn run_lstat(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(
        read_metadata(native_context, false).map_or(PhpValue::Bool(false), |file_metadata| {
            PhpValue::Array(build_stat_array(&file_metadata))
        }),
    )
}

/// "func(path): Failed to open stream: reason"
fn report_open_failure(
    native_context: &mut dyn NativeContext,
    path_text: &PhpString,
    io_error: &std::io::Error,
) {
    let function_name = native_context.get_function_name();
    native_context.report_diagnostic(
        nphp_ext_api::DiagnosticLevel::Warning,
        format!(
            "{function_name}({}): Failed to open stream: {}",
            path_text.convert_to_lossy_text(),
            describe_io_error(io_error)
        ),
    );
}

/// `file_get_contents(string $filename, bool $use_include_path = false, $context = null, int $offset = 0, ?int $length = null): string|false`
pub fn run_file_get_contents(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let read_offset = native_context.read_int_argument(3);
    let read_length = native_context.read_optional_int_argument(4);
    if let Some(read_length) = read_length
        && read_length < 0
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            5,
            "length",
            "must be greater than or equal to 0",
        ));
    }
    let stream_context = php_stream::read_context_argument(native_context, 2, true)?;
    if path_text.is_empty() {
        return Err(nphp_ext_api::NativeError::create_value_error(
            "Path must not be empty",
        ));
    }
    if php_stream::needs_stream_open(native_context, path_text.get_byte_slice()) {
        let use_include_path = native_context.read_bool_argument(1);
        return read_url_contents(
            native_context,
            &path_text,
            use_include_path,
            stream_context,
            read_offset,
            read_length,
        );
    }
    let file_path = PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()));
    let file_access = native_context.get_file_access();
    let file_bytes = match file_access.read_file_bytes(&file_path) {
        Ok(file_bytes) => file_bytes,
        Err(io_error) => {
            let io_error = if file_access.is_directory_path(&file_path) {
                std::io::Error::from_raw_os_error(libc::EISDIR)
            } else {
                io_error
            };
            if io_error.raw_os_error() == Some(libc::EISDIR) {
                php_stream::consume_stream_id();
                native_context
                    .report_warning("read of 8192 bytes failed with errno=21 Is a directory");
                return Ok(make_string_value(b""));
            }
            report_open_failure(native_context, &path_text, &io_error);
            return Ok(PhpValue::Bool(false));
        }
    };
    php_stream::consume_stream_id();
    let start_index = if read_offset < 0 {
        (file_bytes.len() as i64 + read_offset).max(0) as usize
    } else {
        read_offset as usize
    };
    if start_index > file_bytes.len() {
        native_context.report_warning(&format!(
            "Failed to seek to position {read_offset} in the stream"
        ));
        return Ok(PhpValue::Bool(false));
    }
    let end_index = read_length.map_or(file_bytes.len(), |read_length| {
        (start_index + read_length as usize).min(file_bytes.len())
    });
    Ok(make_string_value(&file_bytes[start_index..end_index]))
}

/// `file_put_contents(string $filename, mixed $data, int $flags = 0, $context = null): int|false`
pub fn run_file_put_contents(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let data_value = native_context.read_argument(1).resolve_reference();
    let write_flags = native_context.read_int_argument(2);
    let data_bytes = match &data_value {
        PhpValue::Resource(_) => {
            let (_, source_stream) = php_stream::read_stream_argument(native_context, 1, "data")?;
            source_stream.read_remaining(native_context, None)
        }
        PhpValue::Array(data_array) => {
            let mut data_bytes = Vec::new();
            for (_, element_value) in data_array.iterate_entry_items() {
                data_bytes.extend_from_slice(
                    native_context
                        .convert_to_string(&element_value.resolve_reference())?
                        .get_byte_slice(),
                );
            }
            data_bytes
        }
        other_value => native_context
            .convert_to_string(other_value)?
            .get_byte_slice()
            .to_vec(),
    };
    let stream_context = php_stream::read_context_argument(
        native_context,
        3,
        write_flags & FILE_NO_DEFAULT_CONTEXT == 0,
    )?;
    if path_text.is_empty() {
        return Err(nphp_ext_api::NativeError::create_value_error(
            "Path must not be empty",
        ));
    }
    if php_stream::needs_stream_open(native_context, path_text.get_byte_slice()) {
        let mode_bytes: &[u8] = if write_flags & FILE_APPEND != 0 {
            b"ab"
        } else {
            b"wb"
        };
        let open_flag = php_stream::StreamOpenFlag {
            use_include_path: write_flags & FILE_USE_INCLUDE_PATH != 0,
            report_errors: true,
            is_for_include: false,
            is_header_only: false,
        };
        let Some(resource_handle) = php_stream::open_stream(
            native_context,
            path_text.get_byte_slice(),
            mode_bytes,
            open_flag,
            stream_context,
        )?
        else {
            return Ok(PhpValue::Bool(false));
        };
        let written_count = php_stream::PhpStream::find_resource_stream(&resource_handle)
            .and_then(|php_stream| php_stream.write_bytes(native_context, &data_bytes));
        php_stream::close_stream_resource(native_context, &resource_handle);
        return Ok(match written_count {
            Some(written_count) if written_count == data_bytes.len() => {
                PhpValue::Int(written_count as i64)
            }
            Some(written_count) => {
                native_context.report_warning(&format!(
                    "Only {written_count} of {} bytes written, possibly out of free disk space",
                    data_bytes.len()
                ));
                PhpValue::Bool(false)
            }
            None => PhpValue::Bool(false),
        });
    }
    let file_path = PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()));
    let write_mode = if write_flags & FILE_APPEND != 0 {
        FileWriteMode::AppendContent
    } else {
        FileWriteMode::ReplaceContent
    };
    match native_context
        .get_file_access()
        .write_file_bytes(&file_path, &data_bytes, write_mode)
    {
        Ok(()) => {
            php_stream::consume_stream_id();
            Ok(PhpValue::Int(data_bytes.len() as i64))
        }
        Err(FileWriteError::OpenFailure(io_error)) => {
            report_open_failure(native_context, &path_text, &io_error);
            Ok(PhpValue::Bool(false))
        }
        Err(FileWriteError::WriteFailure(_)) => {
            php_stream::consume_stream_id();
            native_context.report_warning(&format!(
                "Only 0 of {} bytes written, possibly out of free disk space",
                data_bytes.len()
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `file(string $filename, int $flags = 0, $context = null): array|false`
pub fn run_file(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let read_flags = native_context.read_int_argument(1);
    if !(0..=(FILE_USE_INCLUDE_PATH | FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES | 16))
        .contains(&read_flags)
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "flags",
            "must be a valid flag value",
        ));
    }
    let stream_context = php_stream::read_context_argument(
        native_context,
        2,
        read_flags & FILE_NO_DEFAULT_CONTEXT == 0,
    )?;
    let file_bytes = if php_stream::needs_stream_open(native_context, path_text.get_byte_slice()) {
        match read_url_contents(
            native_context,
            &path_text,
            read_flags & FILE_USE_INCLUDE_PATH != 0,
            stream_context,
            0,
            None,
        )? {
            PhpValue::String(content_text) => content_text.get_byte_slice().to_vec(),
            other_value => return Ok(other_value),
        }
    } else {
        let file_path = PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()));
        match native_context.get_file_access().read_file_bytes(&file_path) {
            Ok(file_bytes) => {
                php_stream::consume_stream_id();
                file_bytes
            }
            Err(io_error) => {
                report_open_failure(native_context, &path_text, &io_error);
                return Ok(PhpValue::Bool(false));
            }
        }
    };
    let mut line_items = Vec::new();
    let mut line_start = 0;
    while line_start < file_bytes.len() {
        let line_end = file_bytes[line_start..]
            .iter()
            .position(|file_byte| *file_byte == b'\n')
            .map_or(file_bytes.len(), |newline_offset| {
                line_start + newline_offset + 1
            });
        let mut line_slice = &file_bytes[line_start..line_end];
        if read_flags & FILE_IGNORE_NEW_LINES != 0 {
            line_slice = line_slice.strip_suffix(b"\n").unwrap_or(line_slice);
            line_slice = line_slice.strip_suffix(b"\r").unwrap_or(line_slice);
        }
        if !(read_flags & FILE_SKIP_EMPTY_LINES != 0
            && read_flags & FILE_IGNORE_NEW_LINES != 0
            && line_slice.is_empty())
        {
            line_items.push(make_string_value(line_slice));
        }
        line_start = line_end;
    }
    Ok(PhpValue::Array(PhpArray::create_list(line_items)))
}

/// `readfile(string $filename, bool $use_include_path = false, $context = null): int|false`
pub fn run_readfile(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let file_path = read_path_argument(native_context, 0);
    let path_text = native_context.read_string_argument(0);
    let stream_context = php_stream::read_context_argument(native_context, 2, true)?;
    if php_stream::needs_stream_open(native_context, path_text.get_byte_slice()) {
        let use_include_path = native_context.read_bool_argument(1);
        return Ok(
            match read_url_contents(
                native_context,
                &path_text,
                use_include_path,
                stream_context,
                0,
                None,
            )? {
                PhpValue::String(content_text) => {
                    native_context.write_output(content_text.get_byte_slice());
                    PhpValue::Int(content_text.get_length() as i64)
                }
                other_value => other_value,
            },
        );
    }
    match native_context.get_file_access().read_file_bytes(&file_path) {
        Ok(file_bytes) => {
            php_stream::consume_stream_id();
            native_context.write_output(&file_bytes);
            Ok(PhpValue::Int(file_bytes.len() as i64))
        }
        Err(io_error) => {
            report_open_failure(native_context, &path_text, &io_error);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// "func(path): reason" (`unlink()`, `rmdir()`, ...).
fn report_path_failure(
    native_context: &mut dyn NativeContext,
    path_label: &str,
    io_error: &std::io::Error,
) {
    let function_name = native_context.get_function_name();
    native_context.report_diagnostic(
        nphp_ext_api::DiagnosticLevel::Warning,
        format!(
            "{function_name}({path_label}): {}",
            describe_io_error(io_error)
        ),
    );
}

pub fn run_unlink(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let stream_context = php_stream::read_context_argument(native_context, 1, true)?;
    if let Some(path_operations) =
        php_stream::find_native_path_operations(native_context, path_text.get_byte_slice())
    {
        // `REPORT_ERRORS`.
        return Ok(PhpValue::Bool((path_operations.unlink_url)(
            native_context,
            path_text.get_byte_slice(),
            8,
            stream_context,
        )));
    }
    if let Some(wrapper_label) =
        php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice())
    {
        native_context.report_warning(&format!("{wrapper_label} does not allow unlinking"));
        return Ok(PhpValue::Bool(false));
    }
    if let Some((wrapper_class, _)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        return Ok(PhpValue::Bool(php_stream::run_user_path_method(
            native_context,
            &wrapper_class,
            "unlink",
            vec![PhpValue::String(path_text)],
            stream_context,
        )));
    }
    let file_path = PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()));
    php_stream::clear_stat_cache(native_context);
    let file_access = native_context.get_file_access();
    // A symbolic link to a directory is removed like any link.
    if file_access
        .read_file_metadata(&file_path, false)
        .is_ok_and(|file_metadata| file_metadata.file_kind == FileKind::DirectoryNode)
    {
        report_path_failure(
            native_context,
            &path_text.convert_to_lossy_text(),
            &std::io::Error::from_raw_os_error(libc::EISDIR),
        );
        return Ok(PhpValue::Bool(false));
    }
    match file_access.remove_file(&file_path) {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            report_path_failure(
                native_context,
                &path_text.convert_to_lossy_text(),
                &io_error,
            );
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `mkdir(string $directory, int $permissions = 0777, bool $recursive = false, $context = null): bool`
pub fn run_mkdir(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "directory")?;
    let directory_path = read_path_argument(native_context, 0);
    let permission_mode = native_context.read_int_argument(1) as u32;
    let is_recursive = native_context.read_bool_argument(2);
    let stream_context = php_stream::read_context_argument(native_context, 3, true)?;
    let path_text = native_context.read_string_argument(0);
    if let Some(path_operations) =
        php_stream::find_native_path_operations(native_context, path_text.get_byte_slice())
    {
        // `PHP_STREAM_MKDIR_RECURSIVE` and `REPORT_ERRORS`.
        return Ok(PhpValue::Bool((path_operations.make_directory)(
            native_context,
            path_text.get_byte_slice(),
            permission_mode,
            i64::from(is_recursive) | 8,
            stream_context,
        )));
    }
    // An extension's wrapper can't make directories: false, no warning.
    if php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice()).is_some() {
        return Ok(PhpValue::Bool(false));
    }
    if let Some((wrapper_class, _)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        // `STREAM_MKDIR_RECURSIVE` and `STREAM_REPORT_ERRORS`.
        let mkdir_options = i64::from(is_recursive) | 8;
        return Ok(PhpValue::Bool(php_stream::run_user_path_method(
            native_context,
            &wrapper_class,
            "mkdir",
            vec![
                PhpValue::String(path_text),
                PhpValue::Int(i64::from(permission_mode)),
                PhpValue::Int(mkdir_options),
            ],
            stream_context,
        )));
    }
    php_stream::clear_stat_cache(native_context);
    // php-src's recursive mkdir expands the path first, which fails for
    // an empty one.
    if is_recursive && path_text.is_empty() {
        native_context.report_warning("Invalid path");
        return Ok(PhpValue::Bool(false));
    }
    let file_access = native_context.get_file_access();
    if is_recursive && file_access.is_directory_path(&directory_path) {
        native_context.report_warning("File exists");
        return Ok(PhpValue::Bool(false));
    }
    match file_access.create_directory(&directory_path, permission_mode, is_recursive) {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_rmdir(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "directory")?;
    let directory_path = read_path_argument(native_context, 0);
    let path_text = native_context.read_string_argument(0);
    let stream_context = php_stream::read_context_argument(native_context, 1, true)?;
    if let Some(path_operations) =
        php_stream::find_native_path_operations(native_context, path_text.get_byte_slice())
    {
        return Ok(PhpValue::Bool((path_operations.remove_directory)(
            native_context,
            path_text.get_byte_slice(),
            8,
            stream_context,
        )));
    }
    if php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice()).is_some() {
        return Ok(PhpValue::Bool(false));
    }
    if let Some((wrapper_class, _)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        return Ok(PhpValue::Bool(php_stream::run_user_path_method(
            native_context,
            &wrapper_class,
            "rmdir",
            vec![PhpValue::String(path_text), PhpValue::Int(8)],
            stream_context,
        )));
    }
    php_stream::clear_stat_cache(native_context);
    match native_context
        .get_file_access()
        .remove_directory(&directory_path)
    {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            report_path_failure(
                native_context,
                &path_text.convert_to_lossy_text(),
                &io_error,
            );
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_rename(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "from")?;
    check_path_has_nul(native_context, 1, "to")?;
    let from_text = native_context.read_string_argument(0);
    let to_text = native_context.read_string_argument(1);
    let stream_context = php_stream::read_context_argument(native_context, 2, true)?;
    if let Some(path_operations) =
        php_stream::find_native_path_operations(native_context, from_text.get_byte_slice())
    {
        let to_operations =
            php_stream::find_native_path_operations(native_context, to_text.get_byte_slice());
        if !to_operations.is_some_and(|to_operations| std::ptr::eq(to_operations, path_operations))
        {
            native_context.report_warning("Cannot rename a file across wrapper types");
            return Ok(PhpValue::Bool(false));
        }
        return Ok(PhpValue::Bool((path_operations.rename_url)(
            native_context,
            from_text.get_byte_slice(),
            to_text.get_byte_slice(),
            0,
            stream_context,
        )));
    }
    if let Some(wrapper_label) =
        php_stream::find_native_wrapper_label(native_context, from_text.get_byte_slice())
    {
        native_context.report_warning(&format!(
            "{wrapper_label} wrapper does not support renaming"
        ));
        return Ok(PhpValue::Bool(false));
    }
    if php_stream::find_native_wrapper_label(native_context, to_text.get_byte_slice()).is_some() {
        native_context.report_warning("Cannot rename a file across wrapper types");
        return Ok(PhpValue::Bool(false));
    }
    let from_wrapper = php_stream::find_user_wrapper(native_context, from_text.get_byte_slice());
    let to_wrapper = php_stream::find_user_wrapper(native_context, to_text.get_byte_slice());
    if from_wrapper.is_some() || to_wrapper.is_some() {
        let (Some((wrapper_class, _)), Some((to_class, _))) = (from_wrapper, to_wrapper) else {
            native_context.report_warning("Cannot rename a file across wrapper types");
            return Ok(PhpValue::Bool(false));
        };
        if !wrapper_class.is_same_class(&to_class) {
            native_context.report_warning("Cannot rename a file across wrapper types");
            return Ok(PhpValue::Bool(false));
        }
        return Ok(PhpValue::Bool(php_stream::run_user_path_method(
            native_context,
            &wrapper_class,
            "rename",
            vec![PhpValue::String(from_text), PhpValue::String(to_text)],
            stream_context,
        )));
    }
    php_stream::clear_stat_cache(native_context);
    match native_context.get_file_access().rename_path(
        Path::new(OsStr::from_bytes(from_text.get_byte_slice())),
        Path::new(OsStr::from_bytes(to_text.get_byte_slice())),
    ) {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            let path_label = format!(
                "{},{}",
                from_text.convert_to_lossy_text(),
                to_text.convert_to_lossy_text()
            );
            report_path_failure(native_context, &path_label, &io_error);
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_copy(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "from")?;
    check_path_has_nul(native_context, 1, "to")?;
    let from_text = native_context.read_string_argument(0);
    let to_text = native_context.read_string_argument(1);
    let stream_context = php_stream::read_context_argument(native_context, 2, true)?;
    if php_stream::needs_stream_open(native_context, from_text.get_byte_slice())
        || php_stream::needs_stream_open(native_context, to_text.get_byte_slice())
    {
        return copy_url_contents(native_context, &from_text, &to_text, stream_context);
    }
    let from_path = PathBuf::from(OsStr::from_bytes(from_text.get_byte_slice()));
    let file_access = native_context.get_file_access();
    if file_access.is_directory_path(&from_path) {
        native_context
            .report_warning("The first argument to copy() function cannot be a directory");
        return Ok(PhpValue::Bool(false));
    }
    // php_copy_file_ctx(): a folder as the target is refused, and so is a
    // copy of a file onto itself (same device and inode), silently.
    let to_path = Path::new(OsStr::from_bytes(to_text.get_byte_slice()));
    if let Ok(to_metadata) = file_access.read_file_metadata(to_path, true) {
        if to_metadata.file_kind == nphp_ext_api::FileKind::DirectoryNode {
            native_context
                .report_warning("The second argument to copy() function cannot be a directory");
            return Ok(PhpValue::Bool(false));
        }
        if let Ok(from_metadata) = file_access.read_file_metadata(&from_path, true)
            && from_metadata.inode_number != 0
            && from_metadata.inode_number == to_metadata.inode_number
            && from_metadata.device_id == to_metadata.device_id
        {
            return Ok(PhpValue::Bool(false));
        }
    }
    let source_bytes = match file_access.read_file_bytes(&from_path) {
        Ok(source_bytes) => source_bytes,
        Err(io_error) => {
            report_open_failure(native_context, &from_text, &io_error);
            return Ok(PhpValue::Bool(false));
        }
    };
    php_stream::consume_stream_id();
    match file_access.write_file_bytes(
        Path::new(OsStr::from_bytes(to_text.get_byte_slice())),
        &source_bytes,
        FileWriteMode::ReplaceContent,
    ) {
        Ok(()) => {
            php_stream::consume_stream_id();
            Ok(PhpValue::Bool(true))
        }
        Err(write_error) => {
            report_open_failure(native_context, &to_text, write_error.get_io_error());
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `touch(string $filename, ?int $mtime = null, ?int $atime = null): bool`
pub fn run_touch(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let modify_time = native_context.read_optional_int_argument(1);
    let access_time = native_context.read_optional_int_argument(2).or(modify_time);
    if php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice()).is_some() {
        // php-src opens it ("c") when the wrapper has no `stream_metadata`.
        if native_context.is_argument_passed(1) || native_context.is_argument_passed(2) {
            native_context.report_warning("Cannot call touch() for a non-standard stream");
            return Ok(PhpValue::Bool(false));
        }
        let open_flag = php_stream::StreamOpenFlag {
            report_errors: true,
            ..php_stream::StreamOpenFlag::default()
        };
        return Ok(PhpValue::Bool(
            match php_stream::open_stream(
                native_context,
                path_text.get_byte_slice(),
                b"c",
                open_flag,
                None,
            )? {
                Some(resource_handle) => {
                    php_stream::close_stream_resource(native_context, &resource_handle);
                    true
                }
                None => false,
            },
        ));
    }
    if let Some((wrapper_class, _)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        // `STREAM_META_TOUCH` with `[$mtime, $atime]`, or `[]` for now.
        let time_items = match (modify_time, access_time) {
            (Some(modify_time), Some(access_time)) => {
                vec![PhpValue::Int(modify_time), PhpValue::Int(access_time)]
            }
            _ => Vec::new(),
        };
        return Ok(PhpValue::Bool(run_user_metadata(
            native_context,
            &wrapper_class,
            path_text,
            1,
            PhpValue::Array(PhpArray::create_list(time_items)),
        )));
    }
    let file_path = PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()));
    php_stream::clear_stat_cache(native_context);
    let file_access = native_context.get_file_access();
    // Appending nothing creates a missing file and leaves the contents of
    // an existing one.
    if !file_access.is_path_present(&file_path)
        && let Err(write_error) =
            file_access.write_file_bytes(&file_path, b"", FileWriteMode::AppendContent)
    {
        native_context.report_warning(&format!(
            "Unable to create file {} because {}",
            path_text.convert_to_lossy_text(),
            describe_io_error(write_error.get_io_error())
        ));
        return Ok(PhpValue::Bool(false));
    }
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64);
    let modify_seconds = modify_time.unwrap_or(now_seconds);
    let access_seconds = access_time.unwrap_or(now_seconds);
    if let Err(io_error) = file_access.set_file_time(&file_path, access_seconds, modify_seconds) {
        native_context.report_warning(&format!("Utime failed: {}", describe_io_error(&io_error)));
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

pub fn run_chmod(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let file_path = read_path_argument(native_context, 0);
    let permission_mode = native_context.read_int_argument(1) as u32;
    let path_text = native_context.read_string_argument(0);
    if php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice()).is_some() {
        native_context.report_warning("Cannot call chmod() for a non-standard stream");
        return Ok(PhpValue::Bool(false));
    }
    if let Some((wrapper_class, _)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        // `STREAM_META_ACCESS`.
        return Ok(PhpValue::Bool(run_user_metadata(
            native_context,
            &wrapper_class,
            path_text,
            6,
            PhpValue::Int(i64::from(permission_mode)),
        )));
    }
    php_stream::clear_stat_cache(native_context);
    match native_context
        .get_file_access()
        .set_permission_mode(&file_path, permission_mode & 0o7777)
    {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `chown()`, `chgrp()`, `lchown()`, `lchgrp()`: a user or group by id or
/// name.
fn change_owner(
    native_context: &mut dyn NativeContext,
    change_group: bool,
    follow_link: bool,
) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let file_path = read_path_argument(native_context, 0);
    let owner_value = native_context.read_argument(1).resolve_reference();
    let path_text = native_context.read_string_argument(0);
    if follow_link
        && php_stream::find_native_wrapper_label(native_context, path_text.get_byte_slice())
            .is_some()
    {
        let function_name = native_context.get_function_name();
        native_context.report_warning(&format!(
            "Cannot call {function_name}() for a non-standard stream"
        ));
        return Ok(PhpValue::Bool(false));
    }
    if let Some((wrapper_class, _)) =
        php_stream::find_user_wrapper(native_context, path_text.get_byte_slice())
    {
        // `STREAM_META_OWNER(_NAME)` or `STREAM_META_GROUP(_NAME)`.
        let (metadata_option, option_value) = match owner_value {
            PhpValue::Int(owner_id) => (if change_group { 5 } else { 3 }, PhpValue::Int(owner_id)),
            other_value => (
                if change_group { 4 } else { 2 },
                PhpValue::String(native_context.convert_to_string(&other_value)?),
            ),
        };
        return Ok(PhpValue::Bool(run_user_metadata(
            native_context,
            &wrapper_class,
            path_text,
            metadata_option,
            option_value,
        )));
    }
    let owner_id: u32 = match &owner_value {
        PhpValue::Int(owner_id) => *owner_id as u32,
        PhpValue::String(owner_name) => {
            let Ok(c_name) = CString::new(owner_name.get_byte_slice()) else {
                return Ok(PhpValue::Bool(false));
            };
            // SAFETY: c_name is NUL-terminated; the returned entry is read at once.
            let found_id = unsafe {
                if change_group {
                    let group_entry = libc::getgrnam(c_name.as_ptr());
                    (!group_entry.is_null()).then(|| (*group_entry).gr_gid)
                } else {
                    let user_entry = libc::getpwnam(c_name.as_ptr());
                    (!user_entry.is_null()).then(|| (*user_entry).pw_uid)
                }
            };
            match found_id {
                Some(found_id) => found_id,
                None => {
                    native_context.report_warning(&format!(
                        "Unable to find {} for {}",
                        if change_group { "gid" } else { "uid" },
                        owner_name.convert_to_lossy_text()
                    ));
                    return Ok(PhpValue::Bool(false));
                }
            }
        }
        _ => return Ok(PhpValue::Bool(false)),
    };
    let (user_id, group_id) = if change_group {
        (None, Some(owner_id))
    } else {
        (Some(owner_id), None)
    };
    php_stream::clear_stat_cache(native_context);
    if let Err(io_error) = native_context.get_file_access().change_file_owner(
        &file_path,
        user_id,
        group_id,
        follow_link,
    ) {
        native_context.report_warning(&describe_io_error(&io_error));
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

pub fn run_chown(native_context: &mut dyn NativeContext) -> NativeResult {
    change_owner(native_context, false, true)
}

pub fn run_chgrp(native_context: &mut dyn NativeContext) -> NativeResult {
    change_owner(native_context, true, true)
}

pub fn run_lchown(native_context: &mut dyn NativeContext) -> NativeResult {
    change_owner(native_context, false, false)
}

pub fn run_lchgrp(native_context: &mut dyn NativeContext) -> NativeResult {
    change_owner(native_context, true, false)
}

pub fn run_symlink(native_context: &mut dyn NativeContext) -> NativeResult {
    let target_path = read_path_argument(native_context, 0);
    let link_path = read_path_argument(native_context, 1);
    match native_context
        .get_file_access()
        .create_symbolic_link(&target_path, &link_path)
    {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_link(native_context: &mut dyn NativeContext) -> NativeResult {
    let target_path = read_path_argument(native_context, 0);
    let link_path = read_path_argument(native_context, 1);
    match native_context
        .get_file_access()
        .create_hard_link(&target_path, &link_path)
    {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_readlink(native_context: &mut dyn NativeContext) -> NativeResult {
    let link_path = read_path_argument(native_context, 0);
    match native_context
        .get_file_access()
        .read_link_target(&link_path)
    {
        Ok(target_path) => Ok(make_string_value(target_path.as_os_str().as_bytes())),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_linkinfo(native_context: &mut dyn NativeContext) -> NativeResult {
    let link_path = read_path_argument(native_context, 0);
    match native_context
        .get_file_access()
        .read_file_metadata(&link_path, false)
    {
        Ok(file_metadata) => Ok(PhpValue::Int(file_metadata.device_id as i64)),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Int(-1))
        }
    }
}

pub fn run_realpath(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    if path_text.get_byte_slice().contains(&0) {
        return Ok(PhpValue::Bool(false));
    }
    let file_path = if path_text.is_empty() {
        PathBuf::from(".")
    } else {
        PathBuf::from(OsStr::from_bytes(path_text.get_byte_slice()))
    };
    Ok(
        match native_context
            .get_file_access()
            .canonicalize_path(&file_path)
        {
            Ok(real_path) => make_string_value(real_path.as_os_str().as_bytes()),
            Err(_) => PhpValue::Bool(false),
        },
    )
}

pub fn run_getcwd(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match std::env::current_dir() {
        Ok(current_path) => make_string_value(current_path.as_os_str().as_bytes()),
        Err(_) => PhpValue::Bool(false),
    })
}

pub fn run_chdir(native_context: &mut dyn NativeContext) -> NativeResult {
    php_stream::clear_stat_cache(native_context);
    check_path_has_nul(native_context, 0, "directory")?;
    let directory_path = read_path_argument(native_context, 0);
    match std::env::set_current_dir(&directory_path) {
        Ok(()) => Ok(PhpValue::Bool(true)),
        Err(io_error) => {
            native_context.report_warning(&format!(
                "{} (errno {})",
                describe_io_error(&io_error),
                io_error.raw_os_error().unwrap_or(0)
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_umask(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_mask = native_context.read_optional_int_argument(0);
    // SAFETY: umask has no memory effects.
    let old_mask = unsafe { libc::umask(new_mask.unwrap_or(0) as libc::mode_t) };
    if new_mask.is_none() {
        // SAFETY: as above, restoring the mask that was read.
        unsafe { libc::umask(old_mask) };
    }
    Ok(PhpValue::Int(i64::from(old_mask)))
}

pub fn run_sys_get_temp_dir(native_context: &mut dyn NativeContext) -> NativeResult {
    if let Some(configured_dir) = native_context
        .read_ini_value("sys_temp_dir")
        .filter(|configured_dir| !configured_dir.is_empty())
    {
        let mut dir_bytes = configured_dir.get_byte_slice().to_vec();
        while dir_bytes.len() > 1 && dir_bytes.last() == Some(&b'/') {
            dir_bytes.pop();
        }
        return Ok(make_string_value(&dir_bytes));
    }
    let temp_dir = std::env::var_os("TMPDIR")
        .filter(|temp_dir| !temp_dir.is_empty())
        .unwrap_or_else(|| "/tmp".into());
    let mut dir_bytes = temp_dir.as_bytes().to_vec();
    while dir_bytes.len() > 1 && dir_bytes.last() == Some(&b'/') {
        dir_bytes.pop();
    }
    Ok(make_string_value(&dir_bytes))
}

/// `tempnam(string $directory, string $prefix): string|false`
pub fn run_tempnam(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_text = native_context.read_string_argument(0);
    let prefix_text = native_context.read_string_argument(1);
    let mut prefix_bytes: Vec<u8> = prefix_text
        .get_byte_slice()
        .iter()
        .copied()
        .take(63)
        .collect();
    // Only the last part of a prefix with a slash is used.
    if let Some(slash_index) = prefix_bytes
        .iter()
        .rposition(|prefix_byte| *prefix_byte == b'/')
    {
        prefix_bytes.drain(..=slash_index);
    }
    let mut directory_path = PathBuf::from(OsStr::from_bytes(directory_text.get_byte_slice()));
    let file_access = native_context.get_file_access();
    if directory_text.is_empty() || !file_access.is_directory_path(&directory_path) {
        let temp_dir = run_sys_get_temp_dir(native_context)?;
        if let PhpValue::String(temp_dir) = temp_dir {
            directory_path = PathBuf::from(OsStr::from_bytes(temp_dir.get_byte_slice()));
        }
        native_context.report_notice("file created in the system's temporary directory");
    }
    let directory_path = file_access
        .canonicalize_path(&directory_path)
        .unwrap_or(directory_path);
    Ok(
        match file_access.create_temp_file(&directory_path, &prefix_bytes) {
            Ok(temp_path) => make_string_value(temp_path.as_os_str().as_bytes()),
            Err(_) => PhpValue::Bool(false),
        },
    )
}

/// `basename(string $path, string $suffix = ""): string` (php-src's
/// `php_basename()`).
pub fn find_base_name<'path>(path_bytes: &'path [u8], suffix_bytes: &[u8]) -> &'path [u8] {
    let mut name_end = path_bytes.len();
    while name_end > 0 && path_bytes[name_end - 1] == b'/' {
        name_end -= 1;
    }
    let name_start = path_bytes[..name_end]
        .iter()
        .rposition(|path_byte| *path_byte == b'/')
        .map_or(0, |slash_index| slash_index + 1);
    let mut base_name = &path_bytes[name_start..name_end];
    if !suffix_bytes.is_empty()
        && base_name.len() > suffix_bytes.len()
        && base_name.ends_with(suffix_bytes)
    {
        base_name = &base_name[..base_name.len() - suffix_bytes.len()];
    }
    base_name
}

pub fn run_basename(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let suffix_text = native_context.read_string_argument(1);
    Ok(make_string_value(find_base_name(
        path_text.get_byte_slice(),
        suffix_text.get_byte_slice(),
    )))
}

/// php-src's `zend_dirname()`: the path without its last part.
pub fn find_dir_name(path_bytes: &[u8]) -> Vec<u8> {
    if path_bytes.is_empty() {
        return Vec::new();
    }
    let mut path_end = path_bytes.len();
    // Trailing slashes.
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/".to_vec();
    }
    // The last part.
    while path_end > 0 && path_bytes[path_end - 1] != b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b".".to_vec();
    }
    // The slashes before it.
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/".to_vec();
    }
    path_bytes[..path_end].to_vec()
}

pub fn run_dirname(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let level_count = native_context.read_int_argument(1);
    if level_count < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "levels",
            "must be greater than or equal to 1",
        ));
    }
    let mut dir_bytes = path_text.get_byte_slice().to_vec();
    for _ in 0..level_count.min(4096) {
        let parent_bytes = find_dir_name(&dir_bytes);
        if parent_bytes == dir_bytes {
            break;
        }
        dir_bytes = parent_bytes;
    }
    Ok(make_string_value(&dir_bytes))
}

/// `pathinfo(string $path, int $flags = PATHINFO_ALL): array|string`
pub fn run_pathinfo(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let info_flags = native_context.read_int_argument(1);
    let path_bytes = path_text.get_byte_slice();
    let mut info_array = PhpArray::create_empty();
    let has_dir = path_bytes.contains(&b'/');
    if info_flags & 1 != 0 && (has_dir || !path_bytes.is_empty()) {
        let dir_bytes = if has_dir {
            find_dir_name(path_bytes)
        } else {
            b".".to_vec()
        };
        info_array.set_value(
            ArrayKey::String(PhpString::from("dirname")),
            make_string_value(&dir_bytes),
        );
    }
    let base_name = find_base_name(path_bytes, b"");
    if info_flags & 2 != 0 {
        info_array.set_value(
            ArrayKey::String(PhpString::from("basename")),
            make_string_value(base_name),
        );
    }
    let dot_index = base_name.iter().rposition(|base_byte| *base_byte == b'.');
    if info_flags & 4 != 0
        && let Some(dot_index) = dot_index
    {
        info_array.set_value(
            ArrayKey::String(PhpString::from("extension")),
            make_string_value(&base_name[dot_index + 1..]),
        );
    }
    if info_flags & 8 != 0 {
        let file_name = dot_index.map_or(base_name, |dot_index| &base_name[..dot_index]);
        info_array.set_value(
            ArrayKey::String(PhpString::from("filename")),
            make_string_value(file_name),
        );
    }
    // A single flag returns that part as a string.
    if matches!(info_flags, 1 | 2 | 4 | 8) {
        return Ok(info_array.iterate_entry_items().next().map_or_else(
            || make_string_value(b""),
            |(_, part_value)| part_value.clone(),
        ));
    }
    Ok(PhpValue::Array(info_array))
}

/// `fnmatch()`'s flags.
const FNM_NOESCAPE: i64 = 2;
const FNM_PATHNAME: i64 = 1;
const FNM_PERIOD: i64 = 4;
const FNM_CASEFOLD: i64 = 16;

/// Shell-style matching with `*`, `?`, `[...]` and `\` escapes.
pub fn match_shell_pattern(pattern_bytes: &[u8], name_bytes: &[u8], match_flags: i64) -> bool {
    match_pattern_at(pattern_bytes, name_bytes, match_flags, true)
}

fn match_pattern_at(
    pattern_bytes: &[u8],
    name_bytes: &[u8],
    match_flags: i64,
    is_segment_start: bool,
) -> bool {
    let fold_byte = |source_byte: u8| {
        if match_flags & FNM_CASEFOLD != 0 {
            source_byte.to_ascii_lowercase()
        } else {
            source_byte
        }
    };
    let leading_period = |name_index: usize| {
        match_flags & FNM_PERIOD != 0
            && name_bytes.get(name_index) == Some(&b'.')
            && (name_index == 0 && is_segment_start
                || (match_flags & FNM_PATHNAME != 0
                    && name_index > 0
                    && name_bytes[name_index - 1] == b'/'))
    };
    let mut pattern_index = 0;
    let mut name_index = 0;
    while pattern_index < pattern_bytes.len() {
        match pattern_bytes[pattern_index] {
            b'*' => {
                if leading_period(name_index) {
                    return false;
                }
                while pattern_index < pattern_bytes.len() && pattern_bytes[pattern_index] == b'*' {
                    pattern_index += 1;
                }
                if pattern_index == pattern_bytes.len() {
                    return match_flags & FNM_PATHNAME == 0
                        || !name_bytes[name_index..].contains(&b'/');
                }
                for try_index in name_index..=name_bytes.len() {
                    if match_flags & FNM_PATHNAME != 0
                        && name_bytes[name_index..try_index].contains(&b'/')
                    {
                        break;
                    }
                    if match_pattern_at(
                        &pattern_bytes[pattern_index..],
                        &name_bytes[try_index..],
                        match_flags & !FNM_PERIOD,
                        false,
                    ) {
                        return true;
                    }
                }
                return false;
            }
            b'?' => {
                let Some(name_byte) = name_bytes.get(name_index) else {
                    return false;
                };
                if (match_flags & FNM_PATHNAME != 0 && *name_byte == b'/')
                    || leading_period(name_index)
                {
                    return false;
                }
                pattern_index += 1;
                name_index += 1;
            }
            b'[' => {
                let Some(name_byte) = name_bytes.get(name_index).copied() else {
                    return false;
                };
                let mut class_index = pattern_index + 1;
                let is_negated = matches!(pattern_bytes.get(class_index), Some(b'!' | b'^'));
                if is_negated {
                    class_index += 1;
                }
                let mut is_matched = false;
                let mut is_first = true;
                let mut is_closed = false;
                while class_index < pattern_bytes.len() {
                    let class_byte = pattern_bytes[class_index];
                    if class_byte == b']' && !is_first {
                        is_closed = true;
                        break;
                    }
                    is_first = false;
                    let range_start = class_byte;
                    if class_index + 2 < pattern_bytes.len()
                        && pattern_bytes[class_index + 1] == b'-'
                        && pattern_bytes[class_index + 2] != b']'
                    {
                        let range_end = pattern_bytes[class_index + 2];
                        if fold_byte(name_byte) >= fold_byte(range_start)
                            && fold_byte(name_byte) <= fold_byte(range_end)
                        {
                            is_matched = true;
                        }
                        class_index += 3;
                    } else {
                        if fold_byte(name_byte) == fold_byte(range_start) {
                            is_matched = true;
                        }
                        class_index += 1;
                    }
                }
                if !is_closed {
                    // A lone `[` matches itself.
                    if name_byte != b'[' {
                        return false;
                    }
                    pattern_index += 1;
                    name_index += 1;
                    continue;
                }
                if is_matched == is_negated
                    || (match_flags & FNM_PATHNAME != 0 && name_byte == b'/')
                {
                    return false;
                }
                pattern_index = class_index + 1;
                name_index += 1;
            }
            b'\\' if match_flags & FNM_NOESCAPE == 0 && pattern_index + 1 < pattern_bytes.len() => {
                if name_bytes
                    .get(name_index)
                    .map(|name_byte| fold_byte(*name_byte))
                    != Some(fold_byte(pattern_bytes[pattern_index + 1]))
                {
                    return false;
                }
                pattern_index += 2;
                name_index += 1;
            }
            pattern_byte => {
                if name_bytes
                    .get(name_index)
                    .map(|name_byte| fold_byte(*name_byte))
                    != Some(fold_byte(pattern_byte))
                {
                    return false;
                }
                pattern_index += 1;
                name_index += 1;
            }
        }
    }
    name_index == name_bytes.len()
}

pub fn run_fnmatch(native_context: &mut dyn NativeContext) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let name_text = native_context.read_string_argument(1);
    let match_flags = native_context.read_int_argument(2);
    if pattern_text.get_length() >= 4096 {
        native_context
            .report_warning("Filename exceeds the maximum allowed length of 4096 characters");
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(match_shell_pattern(
        pattern_text.get_byte_slice(),
        name_text.get_byte_slice(),
        match_flags,
    )))
}

/// `glob()`'s flags, as PHP defines them (see the stub).
const GLOB_MARK: i64 = 8;
const GLOB_NOSORT: i64 = 32;
const GLOB_NOCHECK: i64 = 16;
const GLOB_NOESCAPE: i64 = 4096;
const GLOB_BRACE: i64 = 128;
const GLOB_ONLYDIR: i64 = 1 << 30;

/// `{a,b}` alternatives, expanded into separate patterns.
fn expand_brace_items(pattern_bytes: &[u8]) -> Vec<Vec<u8>> {
    let Some(open_index) = pattern_bytes
        .iter()
        .position(|pattern_byte| *pattern_byte == b'{')
    else {
        return vec![pattern_bytes.to_vec()];
    };
    let mut nesting_depth = 0;
    let mut close_index = None;
    let mut comma_items = Vec::new();
    for (scan_index, pattern_byte) in pattern_bytes.iter().enumerate().skip(open_index) {
        match pattern_byte {
            b'{' => nesting_depth += 1,
            b'}' => {
                nesting_depth -= 1;
                if nesting_depth == 0 {
                    close_index = Some(scan_index);
                    break;
                }
            }
            b',' if nesting_depth == 1 => comma_items.push(scan_index),
            _ => {}
        }
    }
    let Some(close_index) = close_index else {
        return vec![pattern_bytes.to_vec()];
    };
    let mut expanded_items = Vec::new();
    let mut alternative_start = open_index + 1;
    for alternative_end in comma_items.into_iter().chain(std::iter::once(close_index)) {
        let mut candidate_bytes = pattern_bytes[..open_index].to_vec();
        candidate_bytes.extend_from_slice(&pattern_bytes[alternative_start..alternative_end]);
        candidate_bytes.extend_from_slice(&pattern_bytes[close_index + 1..]);
        expanded_items.extend(expand_brace_items(&candidate_bytes));
        alternative_start = alternative_end + 1;
    }
    expanded_items
}

fn has_glob_magic(segment_bytes: &[u8]) -> bool {
    segment_bytes
        .iter()
        .any(|segment_byte| matches!(segment_byte, b'*' | b'?' | b'['))
}

/// The paths matching one pattern (without braces).
fn collect_glob_matches(
    file_access: &dyn FileAccess,
    pattern_bytes: &[u8],
    match_flags: i64,
    result_items: &mut Vec<Vec<u8>>,
) {
    let is_absolute = pattern_bytes.first() == Some(&b'/');
    let segment_items: Vec<&[u8]> = pattern_bytes
        .split(|pattern_byte| *pattern_byte == b'/')
        .filter(|segment_bytes| !segment_bytes.is_empty())
        .collect();
    let mut current_items: Vec<Vec<u8>> = vec![if is_absolute {
        b"/".to_vec()
    } else {
        Vec::new()
    }];
    for (segment_index, segment_bytes) in segment_items.iter().enumerate() {
        let is_last = segment_index + 1 == segment_items.len();
        let mut next_items = Vec::new();
        for base_bytes in &current_items {
            let join_path = |name_bytes: &[u8]| {
                let mut joined_bytes = base_bytes.clone();
                if !joined_bytes.is_empty() && joined_bytes.last() != Some(&b'/') {
                    joined_bytes.push(b'/');
                }
                joined_bytes.extend_from_slice(name_bytes);
                joined_bytes
            };
            if !has_glob_magic(segment_bytes) {
                let literal_bytes: Vec<u8> = if match_flags & GLOB_NOESCAPE == 0 {
                    let mut literal_bytes = Vec::new();
                    let mut scan_index = 0;
                    while scan_index < segment_bytes.len() {
                        if segment_bytes[scan_index] == b'\\'
                            && scan_index + 1 < segment_bytes.len()
                        {
                            scan_index += 1;
                        }
                        literal_bytes.push(segment_bytes[scan_index]);
                        scan_index += 1;
                    }
                    literal_bytes
                } else {
                    segment_bytes.to_vec()
                };
                let candidate_bytes = join_path(&literal_bytes);
                if file_access
                    .read_file_metadata(Path::new(OsStr::from_bytes(&candidate_bytes)), false)
                    .is_ok()
                {
                    next_items.push(candidate_bytes);
                }
                continue;
            }
            let read_dir = if base_bytes.is_empty() {
                "."
            } else {
                std::str::from_utf8(base_bytes).unwrap_or(".")
            };
            let Ok(entry_name_items) = file_access.read_directory_names(Path::new(
                OsStr::from_bytes(if base_bytes.is_empty() {
                    read_dir.as_bytes()
                } else {
                    base_bytes
                }),
            )) else {
                continue;
            };
            let fnmatch_flags = FNM_PERIOD
                | if match_flags & GLOB_NOESCAPE != 0 {
                    FNM_NOESCAPE
                } else {
                    0
                };
            let mut found_names: Vec<Vec<u8>> = entry_name_items
                .into_iter()
                .filter(|entry_name| match_shell_pattern(segment_bytes, entry_name, fnmatch_flags))
                .collect();
            found_names.sort();
            for entry_name in found_names {
                let candidate_bytes = join_path(&entry_name);
                if !is_last
                    && !file_access
                        .is_directory_path(Path::new(OsStr::from_bytes(&candidate_bytes)))
                {
                    continue;
                }
                next_items.push(candidate_bytes);
            }
        }
        current_items = next_items;
    }
    if segment_items.is_empty() && is_absolute {
        current_items = vec![b"/".to_vec()];
    }
    result_items.extend(
        current_items
            .into_iter()
            .filter(|matched_bytes| !matched_bytes.is_empty()),
    );
}

/// `glob(string $pattern, int $flags = 0): array|false`
pub fn run_glob(native_context: &mut dyn NativeContext) -> NativeResult {
    let pattern_text = native_context.read_string_argument(0);
    let match_flags = native_context.read_int_argument(1);
    if pattern_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "pattern",
            "must not contain any null bytes",
        ));
    }
    let pattern_items = if match_flags & GLOB_BRACE != 0 {
        expand_brace_items(pattern_text.get_byte_slice())
    } else {
        vec![pattern_text.get_byte_slice().to_vec()]
    };
    let file_access = native_context.get_file_access();
    let mut match_items = Vec::new();
    for pattern_bytes in &pattern_items {
        let mut pattern_matches = Vec::new();
        collect_glob_matches(
            file_access.as_ref(),
            pattern_bytes,
            match_flags,
            &mut pattern_matches,
        );
        if match_flags & GLOB_NOSORT == 0 {
            pattern_matches.sort();
        }
        match_items.extend(pattern_matches);
    }
    if match_flags & GLOB_ONLYDIR != 0 {
        match_items.retain(|matched_bytes| {
            file_access.is_directory_path(Path::new(OsStr::from_bytes(matched_bytes)))
        });
    }
    if match_flags & GLOB_MARK != 0 {
        for matched_bytes in &mut match_items {
            if file_access.is_directory_path(Path::new(OsStr::from_bytes(matched_bytes)))
                && matched_bytes.last() != Some(&b'/')
            {
                matched_bytes.push(b'/');
            }
        }
    }
    if match_items.is_empty() && match_flags & GLOB_NOCHECK != 0 {
        match_items.push(pattern_text.get_byte_slice().to_vec());
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        match_items
            .iter()
            .map(|matched_bytes| make_string_value(matched_bytes))
            .collect(),
    )))
}

/// `scandir(string $directory, int $sorting_order = SCANDIR_SORT_ASCENDING, $context = null): array|false`
pub fn run_scandir(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let sort_order = native_context.read_int_argument(1);
    if path_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "directory",
            "must not be empty",
        ));
    }
    let stream_context = php_stream::read_context_argument(native_context, 2, true)?;
    if php_stream::find_user_wrapper(native_context, path_text.get_byte_slice()).is_some()
        || php_stream::find_native_path_operations(native_context, path_text.get_byte_slice())
            .is_some()
    {
        // A wrapper's directory: read through its directory stream.
        let Some(resource_handle) = php_stream::open_directory_stream(
            native_context,
            path_text.get_byte_slice(),
            stream_context,
        ) else {
            return Ok(PhpValue::Bool(false));
        };
        let mut name_items = Vec::new();
        if let Some(php_stream) = php_stream::PhpStream::find_resource_stream(&resource_handle) {
            while let Some(entry_name) = php_stream.read_directory_entry(native_context) {
                name_items.push(entry_name);
            }
        }
        php_stream::close_stream_resource(native_context, &resource_handle);
        match sort_order {
            0 => name_items.sort(),
            1 => name_items.sort_by(|left_name, right_name| right_name.cmp(left_name)),
            _ => {}
        }
        return Ok(PhpValue::Array(PhpArray::create_list(
            name_items
                .iter()
                .map(|entry_name| make_string_value(entry_name))
                .collect(),
        )));
    }
    let entry_name_items = match native_context
        .get_file_access()
        .read_directory_names(Path::new(OsStr::from_bytes(path_text.get_byte_slice())))
    {
        Ok(entry_name_items) => entry_name_items,
        Err(io_error) => {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                format!(
                    "scandir({}): Failed to open directory: {}",
                    path_text.convert_to_lossy_text(),
                    describe_io_error(&io_error)
                ),
            );
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                format!(
                    "scandir(): (errno {}): {}",
                    io_error.raw_os_error().unwrap_or(0),
                    describe_io_error(&io_error)
                ),
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    php_stream::consume_stream_id();
    let mut name_items: Vec<Vec<u8>> = vec![b".".to_vec(), b"..".to_vec()];
    name_items.extend(entry_name_items);
    match sort_order {
        0 => name_items.sort(),
        1 => name_items.sort_by(|left_name, right_name| right_name.cmp(left_name)),
        _ => {}
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        name_items
            .iter()
            .map(|entry_name| make_string_value(entry_name))
            .collect(),
    )))
}

/// `disk_free_space()` and `disk_total_space()`.
fn measure_disk_space(native_context: &mut dyn NativeContext, want_free: bool) -> NativeResult {
    let directory_path = read_path_argument(native_context, 0);
    if directory_path.as_os_str().as_bytes().contains(&0) {
        return Ok(PhpValue::Bool(false));
    }
    match native_context
        .get_file_access()
        .read_disk_space(&directory_path)
    {
        Ok(disk_space) => Ok(PhpValue::Float(if want_free {
            disk_space.free_bytes
        } else {
            disk_space.total_bytes
        })),
        Err(io_error) => {
            native_context.report_warning(&describe_io_error(&io_error));
            Ok(PhpValue::Bool(false))
        }
    }
}

pub fn run_disk_free_space(native_context: &mut dyn NativeContext) -> NativeResult {
    measure_disk_space(native_context, true)
}

pub fn run_disk_total_space(native_context: &mut dyn NativeContext) -> NativeResult {
    measure_disk_space(native_context, false)
}

pub fn run_clearstatcache(native_context: &mut dyn NativeContext) -> NativeResult {
    php_stream::clear_stat_cache(native_context);
    Ok(PhpValue::Null)
}

/// `is_uploaded_file()`: whether this request's upload created the file.
pub fn run_is_uploaded_file(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "filename")?;
    let file_path = native_context.read_string_argument(0);
    Ok(PhpValue::Bool(check_uploaded_path(
        native_context,
        file_path.get_byte_slice(),
    )))
}

/// `move_uploaded_file()`: renames (or copies, across file systems) a
/// file this request's upload created, as php-src's `basic_functions.c`
/// does.
pub fn run_move_uploaded_file(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_has_nul(native_context, 0, "from")?;
    check_path_has_nul(native_context, 1, "to")?;
    let from_text = native_context.read_string_argument(0);
    let to_text = native_context.read_string_argument(1);
    let from_bytes = from_text.get_byte_slice();
    if !check_uploaded_path(native_context, from_bytes) {
        return Ok(PhpValue::Bool(false));
    }
    let from_path = Path::new(OsStr::from_bytes(from_bytes));
    let to_path = Path::new(OsStr::from_bytes(to_text.get_byte_slice()));
    let file_access = native_context.get_file_access();
    let mut is_moved = false;
    let mut chmod_error = None;
    if file_access.rename_path(from_path, to_path).is_ok() {
        is_moved = true;
        // SAFETY: umask has no memory effects; it is set back at once.
        let old_mask = unsafe {
            let old_mask = libc::umask(0o077);
            libc::umask(old_mask);
            old_mask
        };
        if let Err(io_error) = file_access.set_permission_mode(to_path, 0o666 & !(old_mask as u32))
        {
            chmod_error = Some(io_error);
        }
    } else if let Ok(source_bytes) = file_access.read_file_bytes(from_path) {
        // php_copy_file_ex(), when the rename fails (another file system).
        match file_access.write_file_bytes(to_path, &source_bytes, FileWriteMode::ReplaceContent) {
            Ok(()) => {
                let _ = file_access.remove_file(from_path);
                is_moved = true;
            }
            Err(write_error) => {
                report_open_failure(native_context, &to_text, write_error.get_io_error());
            }
        }
    }
    if let Some(io_error) = chmod_error {
        native_context.report_warning(&describe_io_error(&io_error));
    }
    if is_moved {
        let sapi_state = native_context
            .get_extension_state()
            .get_state::<nphp_ext_api::sapi_request::SapiState>()
            .clone();
        sapi_state
            .sapi_response
            .borrow_mut()
            .uploaded_path_items
            .retain(|uploaded_path| uploaded_path.as_slice() != from_bytes);
    } else {
        native_context.report_warning(&format!(
            "Unable to move \"{}\" to \"{}\"",
            String::from_utf8_lossy(from_bytes),
            String::from_utf8_lossy(to_text.get_byte_slice())
        ));
    }
    Ok(PhpValue::Bool(is_moved))
}

pub fn run_realpath_cache_size(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(0))
}

pub fn run_realpath_cache_get(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_empty()))
}

/// A URL's contents through a stream (`file_get_contents()` and the
/// other whole-file functions on `php://...`, `data:...`): from
/// `read_offset` (from the end when negative), at most `read_length`
/// bytes.
fn read_url_contents(
    native_context: &mut dyn NativeContext,
    path_text: &PhpString,
    use_include_path: bool,
    stream_context: Option<nphp_ext_api::ResourceHandle>,
    read_offset: i64,
    read_length: Option<i64>,
) -> NativeResult {
    let open_flag = php_stream::StreamOpenFlag {
        use_include_path,
        report_errors: true,
        is_for_include: false,
        is_header_only: false,
    };
    let Some(resource_handle) = php_stream::open_stream(
        native_context,
        path_text.get_byte_slice(),
        b"rb",
        open_flag,
        stream_context,
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(php_stream) = php_stream::PhpStream::find_resource_stream(&resource_handle) else {
        return Ok(PhpValue::Bool(false));
    };
    if read_offset != 0 {
        let seek_whence = if read_offset > 0 {
            php_stream::SEEK_SET
        } else {
            php_stream::SEEK_END
        };
        if !php_stream.seek_position(native_context, read_offset, seek_whence) {
            native_context.report_warning(&format!(
                "Failed to seek to position {read_offset} in the stream"
            ));
            php_stream::close_stream_resource(native_context, &resource_handle);
            return Ok(PhpValue::Bool(false));
        }
    }
    let content_bytes = php_stream.read_remaining(
        native_context,
        read_length.map(|read_length| read_length as usize),
    );
    php_stream::close_stream_resource(native_context, &resource_handle);
    Ok(make_string_value(&content_bytes))
}

/// `copy()` when either side is a URL (php-src's `php_copy_file_ctx()`):
/// both are stat'ed first (a directory can't be copied either way), then
/// the source is copied into the target through two streams.
fn copy_url_contents(
    native_context: &mut dyn NativeContext,
    from_text: &PhpString,
    to_text: &PhpString,
    stream_context: Option<nphp_ext_api::ResourceHandle>,
) -> NativeResult {
    if let Some((wrapper_class, open_path)) =
        php_stream::find_user_wrapper(native_context, from_text.get_byte_slice())
        && let Some(source_metadata) =
            php_stream::stat_user_path_directly(native_context, &wrapper_class, &open_path, 0)
    {
        if source_metadata.file_kind == FileKind::DirectoryNode {
            native_context
                .report_warning("The first argument to copy() function cannot be a directory");
            return Ok(PhpValue::Bool(false));
        }
        if let Some((wrapper_class, open_path)) =
            php_stream::find_user_wrapper(native_context, to_text.get_byte_slice())
            && php_stream::stat_user_path_directly(native_context, &wrapper_class, &open_path, 2)
                .is_some_and(|target_metadata| target_metadata.file_kind == FileKind::DirectoryNode)
        {
            native_context
                .report_warning("The second argument to copy() function cannot be a directory");
            return Ok(PhpValue::Bool(false));
        }
    }
    let open_flag = php_stream::StreamOpenFlag {
        use_include_path: false,
        report_errors: true,
        is_for_include: false,
        is_header_only: false,
    };
    let Some(source_handle) = php_stream::open_stream(
        native_context,
        from_text.get_byte_slice(),
        b"rb",
        open_flag,
        stream_context.clone(),
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(target_handle) = php_stream::open_stream(
        native_context,
        to_text.get_byte_slice(),
        b"wb",
        open_flag,
        stream_context,
    )?
    else {
        php_stream::close_stream_resource(native_context, &source_handle);
        return Ok(PhpValue::Bool(false));
    };
    let source_stream = php_stream::PhpStream::find_resource_stream(&source_handle);
    let target_stream = php_stream::PhpStream::find_resource_stream(&target_handle);
    let is_copied = match (source_stream, target_stream) {
        (Some(source_stream), Some(target_stream)) => {
            php_stream::copy_stream_bytes(native_context, &source_stream, &target_stream, None)
                .is_some()
        }
        _ => false,
    };
    php_stream::close_stream_resource(native_context, &source_handle);
    php_stream::close_stream_resource(native_context, &target_handle);
    Ok(PhpValue::Bool(is_copied))
}

/// A user wrapper's `stream_metadata($path, $option, $value)` (`touch()`,
/// `chmod()`, `chown()`, `chgrp()`).
fn run_user_metadata(
    native_context: &mut dyn NativeContext,
    wrapper_class: &php_stream::UserWrapperClass,
    path_text: PhpString,
    metadata_option: i64,
    option_value: PhpValue,
) -> bool {
    php_stream::run_user_path_method(
        native_context,
        wrapper_class,
        "stream_metadata",
        vec![
            PhpValue::String(path_text),
            PhpValue::Int(metadata_option),
            option_value,
        ],
        None,
    )
}

/// Whether this request's upload created `file_path` (php-src's
/// `SG(rfc1867_uploaded_files)`).
fn check_uploaded_path(native_context: &mut dyn NativeContext, file_path: &[u8]) -> bool {
    native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_response
        .borrow()
        .uploaded_path_items
        .iter()
        .any(|uploaded_path| uploaded_path.as_slice() == file_path)
}
