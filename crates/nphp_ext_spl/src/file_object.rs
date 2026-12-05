//! `SplFileObject` and `SplTempFileObject`, ported from php-src's
//! `ext/spl/spl_directory.c`: a file opened as a stream
//! (`nphp_ext_api::php_stream`), read line by line (or CSV record by
//! record) as an iterator. The object's data is the `FileState` of
//! `SplFileInfo`, with an [`OpenFileState`].
//!
//! The file state is never borrowed while the stream reads or writes:
//! a warning may run an error handler, and `getCurrentLine()` may be a
//! user method.

use std::rc::Rc;

use nphp_ext_api::php_stream::{self, PhpStream, SEEK_SET, StreamOpenFlag};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle,
    ObjectPayload, PhpArray, PhpString, PhpValue, ResourceHandle, make_string_value,
};

use crate::file_info::{FilePayload, create_uninitialized_error, downcast_file_payload};

/// `SplFileObject::DROP_NEW_LINE`.
const DROP_NEW_LINE_FLAG: i64 = 1;
/// `SplFileObject::READ_AHEAD`.
const READ_AHEAD_FLAG: i64 = 2;
/// `SplFileObject::SKIP_EMPTY`.
const SKIP_EMPTY_FLAG: i64 = 4;
/// `SplFileObject::READ_CSV`.
const READ_CSV_FLAG: i64 = 8;
/// The flags `getFlags()` reports (php-src's `SPL_FILE_OBJECT_MASK`).
const FILE_FLAG_MASK: i64 = 0xF;

pub(crate) const FILE_OBJECT_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SplFileInfo", "openFile", run_info_open_file),
    ("SplFileObject", "__construct", run_file_construct),
    ("SplTempFileObject", "__construct", run_temp_construct),
    ("SplFileObject", "rewind", run_file_rewind),
    ("SplFileObject", "eof", run_file_eof),
    ("SplFileObject", "valid", run_file_valid),
    ("SplFileObject", "fgets", run_file_fgets),
    ("SplFileObject", "getCurrentLine", run_file_fgets),
    ("SplFileObject", "fread", run_file_fread),
    ("SplFileObject", "fgetcsv", run_file_fgetcsv),
    ("SplFileObject", "fputcsv", run_file_fputcsv),
    ("SplFileObject", "setCsvControl", run_file_set_csv_control),
    ("SplFileObject", "getCsvControl", run_file_get_csv_control),
    ("SplFileObject", "flock", run_file_flock),
    ("SplFileObject", "fflush", run_file_fflush),
    ("SplFileObject", "ftell", run_file_ftell),
    ("SplFileObject", "fseek", run_file_fseek),
    ("SplFileObject", "fgetc", run_file_fgetc),
    ("SplFileObject", "fpassthru", run_file_fpassthru),
    ("SplFileObject", "fscanf", run_file_fscanf),
    ("SplFileObject", "fwrite", run_file_fwrite),
    ("SplFileObject", "fstat", run_file_fstat),
    ("SplFileObject", "ftruncate", run_file_ftruncate),
    ("SplFileObject", "current", run_file_current),
    ("SplFileObject", "key", run_file_key),
    ("SplFileObject", "next", run_file_next),
    ("SplFileObject", "setFlags", run_file_set_flags),
    ("SplFileObject", "getFlags", run_file_get_flags),
    (
        "SplFileObject",
        "setMaxLineLen",
        run_file_set_max_line_length,
    ),
    (
        "SplFileObject",
        "getMaxLineLen",
        run_file_get_max_line_length,
    ),
    ("SplFileObject", "hasChildren", run_file_has_children),
    ("SplFileObject", "getChildren", run_file_get_children),
    ("SplFileObject", "seek", run_file_seek),
    ("SplFileObject", "__toString", run_file_to_string),
];

/// php-src's `u.file` of an `spl_filesystem_object`: the open file and
/// the line it read last.
pub(crate) struct OpenFileState {
    /// The stream resource (php-src keeps it as `zresource`).
    pub(crate) stream_resource: ResourceHandle,
    pub(crate) open_mode: Vec<u8>,
    /// The line read last (php-src's `current_line`).
    current_line: Option<Vec<u8>>,
    /// The CSV record read last (php-src's `current_zval`).
    current_record: Option<PhpValue>,
    line_number: i64,
    max_line_length: usize,
    pub(crate) delimiter_byte: u8,
    pub(crate) enclosure_byte: u8,
    escape_byte: Option<u8>,
    /// The escape character was never set: using it is deprecated.
    is_escape_default: bool,
}

/// `SplFileInfo::openFile(string $mode = "r", bool $useIncludePath = false, $context = null): SplFileObject`
fn run_info_open_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = crate::file_info::read_this_file(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    if file_payload.file_state.borrow().is_directory
        && file_payload.file_state.borrow().entry_name.is_empty()
    {
        return Err(NativeError::create_throw(
            "RuntimeException",
            "Could not open file",
        ));
    }
    let open_mode = if native_context.get_argument_count() > 0 {
        native_context.read_string_argument(0)
    } else {
        PhpString::from("r")
    };
    let use_include_path = native_context.read_bool_argument(1);
    let context_value = if native_context.get_argument_count() > 2 {
        native_context.read_argument(2).resolve_reference()
    } else {
        PhpValue::Null
    };
    let (class_name, file_name) = {
        let mut file_state = file_payload.file_state.borrow_mut();
        (file_state.file_class.clone(), file_state.read_file_name()?)
    };
    let file_object = native_context.create_bare_object(&class_name.convert_to_lossy_text())?;
    let path_value = make_string_value(&file_name);
    if native_context.is_internal_method(&file_object, "__construct") {
        native_context.call_method(
            &file_object,
            "__construct",
            vec![
                path_value,
                PhpValue::String(open_mode),
                PhpValue::Bool(use_include_path),
                context_value,
            ],
        )?;
    } else {
        native_context.call_method(
            &file_object,
            "__construct",
            vec![path_value, PhpValue::String(open_mode)],
        )?;
    }
    Ok(PhpValue::Object(file_object))
}

/// `SplFileObject::__construct(string $filename, string $mode = "r", bool $useIncludePath = false, $context = null)`
fn run_file_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = crate::file_info::read_this_payload(native_context)?;
    let path_text = native_context.read_string_argument(0);
    if path_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    let open_mode = if native_context.get_argument_count() > 1 {
        native_context.read_string_argument(1)
    } else {
        PhpString::from("r")
    };
    let use_include_path = native_context.read_bool_argument(2);
    let file_payload = downcast_file_payload(&native_payload);
    if file_payload.file_state.borrow().open_file.is_some() {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot call constructor twice",
        ));
    }
    open_file_object(
        native_context,
        file_payload,
        path_text.get_byte_slice(),
        open_mode.get_byte_slice(),
        use_include_path,
        3,
    )?;
    // The directory part of the path the stream was opened with.
    let mut path_length = path_text.get_length();
    let path_bytes = path_text.get_byte_slice();
    if path_length > 1 && path_bytes[path_length - 1] == b'/' {
        path_length -= 1;
    }
    while path_length > 1 && path_bytes[path_length - 1] != b'/' {
        path_length -= 1;
    }
    path_length = path_length.saturating_sub(1);
    file_payload.file_state.borrow_mut().base_path = Some(path_bytes[..path_length].to_vec());
    Ok(PhpValue::Null)
}

/// `SplTempFileObject::__construct(int $maxMemory = 2 * 1024 * 1024)`
fn run_temp_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = crate::file_info::read_this_payload(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    if file_payload.file_state.borrow().open_file.is_some() {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot call constructor twice",
        ));
    }
    let path_text = if native_context.get_argument_count() == 0 {
        "php://temp".to_string()
    } else {
        match native_context.read_int_argument(0) {
            max_memory if max_memory < 0 => "php://memory".to_string(),
            max_memory => format!("php://temp/maxmemory:{max_memory}"),
        }
    };
    open_file_object(
        native_context,
        file_payload,
        path_text.as_bytes(),
        b"wb",
        false,
        usize::MAX,
    )?;
    file_payload.file_state.borrow_mut().base_path = Some(Vec::new());
    Ok(PhpValue::Null)
}

/// `rewind(): void`
fn run_file_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, file_payload) = read_this_file_object(native_context)?;
    rewind_file(
        native_context,
        &this_object,
        downcast_file_payload(&file_payload),
    )?;
    Ok(PhpValue::Null)
}

/// `eof(): bool`
fn run_file_eof(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, file_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&file_payload))?;
    Ok(PhpValue::Bool(php_stream.is_at_end(native_context)))
}

/// `valid(): bool`
fn run_file_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let file_state = file_payload.file_state.borrow();
    if file_state.iterator_flags & READ_AHEAD_FLAG != 0 {
        return Ok(PhpValue::Bool(file_state.open_file.as_ref().is_some_and(
            |open_file| open_file.current_line.is_some() || open_file.current_record.is_some(),
        )));
    }
    Ok(PhpValue::Bool(
        file_state
            .open_file
            .as_ref()
            .and_then(|open_file| PhpStream::find_resource_stream(&open_file.stream_resource))
            .is_some_and(|php_stream| !php_stream.is_at_end(native_context)),
    ))
}

/// `fgets(): string` (and `getCurrentLine()`)
fn run_file_fgets(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    read_file_line(native_context, file_payload, false, 1, false)?;
    Ok(make_string_value(
        &read_open_file(file_payload, |open_file| open_file.current_line.clone())
            .flatten()
            .unwrap_or_default(),
    ))
}

/// `fread(int $length): string|false`
fn run_file_fread(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    let read_length = native_context.read_int_argument(0);
    if read_length <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "length",
            "must be greater than 0",
        ));
    }
    Ok(
        match php_stream.read_bytes(native_context, read_length as usize) {
            Some(read_bytes) => make_string_value(&read_bytes),
            None => PhpValue::Bool(false),
        },
    )
}

/// `fgetcsv(string $separator = ",", string $enclosure = "\"", string $escape = "\\"): array|false`
fn run_file_fgetcsv(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    let (delimiter_byte, enclosure_byte, escape_byte) =
        read_csv_controls(native_context, file_payload, 0)?;
    Ok(
        match read_csv_record(
            native_context,
            file_payload,
            [delimiter_byte, enclosure_byte],
            escape_byte,
            true,
        )? {
            Some(record_value) => record_value,
            None => PhpValue::Bool(false),
        },
    )
}

/// `fputcsv(array $fields, string $separator = ",", string $enclosure = "\"", string $escape = "\\", string $eol = "\n"): int|false`
fn run_file_fputcsv(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let php_stream = read_open_stream(file_payload)?;
    let field_array = native_context.read_array_argument(0);
    let (delimiter_byte, enclosure_byte, escape_byte) =
        read_csv_controls(native_context, file_payload, 1)?;
    let line_ending = if native_context.get_argument_count() > 4 {
        native_context
            .read_string_argument(4)
            .get_byte_slice()
            .to_vec()
    } else {
        b"\n".to_vec()
    };
    nphp_ext_standard::write_csv_fields(
        native_context,
        &php_stream,
        &field_array,
        [delimiter_byte, enclosure_byte],
        escape_byte,
        &line_ending,
    )
}

/// `setCsvControl(string $separator = ",", string $enclosure = "\"", string $escape = "\\"): void`
fn run_file_set_csv_control(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let delimiter_byte = read_control_character(native_context, 0, "separator", b',')?;
    let enclosure_byte = read_control_character(native_context, 1, "enclosure", b'"')?;
    let has_escape = native_context.is_argument_passed(2);
    let escape_byte = nphp_ext_standard::read_csv_escape(native_context, 2)?;
    let mut file_state = file_payload.file_state.borrow_mut();
    if let Some(open_file) = file_state.open_file.as_mut() {
        open_file.delimiter_byte = delimiter_byte;
        open_file.enclosure_byte = enclosure_byte;
        open_file.escape_byte = escape_byte;
        if has_escape {
            open_file.is_escape_default = false;
        }
    }
    Ok(PhpValue::Null)
}

/// `getCsvControl(): array`
fn run_file_get_csv_control(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let control_bytes = read_open_file(file_payload, |open_file| {
        (
            open_file.delimiter_byte,
            open_file.enclosure_byte,
            open_file.escape_byte,
        )
    })
    .unwrap_or((b',', b'"', Some(b'\\')));
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        make_string_value(&[control_bytes.0]),
        make_string_value(&[control_bytes.1]),
        make_string_value(control_bytes.2.as_slice()),
    ])))
}

/// `flock(int $operation, &$wouldBlock = null): bool`
fn run_file_flock(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    let lock_operation = native_context.read_int_argument(0);
    nphp_ext_standard::apply_stream_lock(native_context, &php_stream, lock_operation, 0)
}

/// `fflush(): bool`
fn run_file_fflush(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    Ok(PhpValue::Bool(php_stream.flush_stream(native_context)))
}

/// `ftell(): int|false`
fn run_file_ftell(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    Ok(match php_stream.get_position() {
        -1 => PhpValue::Bool(false),
        current_position => PhpValue::Int(current_position),
    })
}

/// `fseek(int $offset, int $whence = SEEK_SET): int`
fn run_file_fseek(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let php_stream = read_open_stream(file_payload)?;
    let seek_offset = native_context.read_int_argument(0);
    let seek_whence = if native_context.get_argument_count() > 1 {
        native_context.read_int_argument(1)
    } else {
        SEEK_SET
    };
    free_current_line(file_payload);
    Ok(PhpValue::Int(
        if php_stream.seek_position(native_context, seek_offset, seek_whence) {
            0
        } else {
            -1
        },
    ))
}

/// `fgetc(): string|false`
fn run_file_fgetc(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let php_stream = read_open_stream(file_payload)?;
    free_current_line(file_payload);
    let Some(read_bytes) = php_stream
        .read_bytes(native_context, 1)
        .filter(|read_bytes| !read_bytes.is_empty())
    else {
        return Ok(PhpValue::Bool(false));
    };
    if read_bytes[0] == b'\n' {
        update_open_file(file_payload, |open_file| open_file.line_number += 1);
    }
    Ok(make_string_value(&read_bytes))
}

/// `fpassthru(): int`
fn run_file_fpassthru(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    let content_bytes = php_stream.read_remaining(native_context, None);
    native_context.write_output(&content_bytes);
    Ok(PhpValue::Int(content_bytes.len() as i64))
}

/// `fscanf(string $format, mixed &...$vars): array|int|null`
fn run_file_fscanf(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    let format_text = native_context.read_string_argument(0);
    let line_add = i64::from(
        read_open_file(file_payload, |open_file| open_file.current_line.is_some()).unwrap_or(false),
    );
    read_file_line(native_context, file_payload, false, line_add, false)?;
    let line_bytes = read_open_file(file_payload, |open_file| open_file.current_line.clone())
        .flatten()
        .unwrap_or_default();
    nphp_ext_standard::scan_formatted(native_context, &line_bytes, format_text.get_byte_slice(), 1)
}

/// `fwrite(string $data, int $length = 0): int|false`
fn run_file_fwrite(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    let data_text = native_context.read_string_argument(0);
    let data_bytes = data_text.get_byte_slice();
    let write_length = match native_context.read_optional_int_argument(1) {
        None => data_bytes.len(),
        Some(max_length) if max_length < 0 => 0,
        Some(max_length) => (max_length as usize).min(data_bytes.len()),
    };
    if write_length == 0 {
        return Ok(PhpValue::Int(0));
    }
    Ok(
        match php_stream.write_bytes(native_context, &data_bytes[..write_length]) {
            Some(written_count) => PhpValue::Int(written_count as i64),
            None => PhpValue::Bool(false),
        },
    )
}

/// `fstat(): array`
fn run_file_fstat(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let php_stream = read_open_stream(downcast_file_payload(&native_payload))?;
    Ok(match php_stream.read_metadata(native_context) {
        Some(file_metadata) => PhpValue::Array(nphp_ext_standard::build_stat_array(&file_metadata)),
        None => PhpValue::Bool(false),
    })
}

/// `ftruncate(int $size): bool`
fn run_file_ftruncate(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    let php_stream = read_open_stream(file_payload)?;
    let new_size = native_context.read_int_argument(0);
    if new_size < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "size",
            "must be greater than or equal to 0",
        ));
    }
    if !php_stream.can_truncate(native_context) {
        let file_name = file_payload.file_state.borrow().file_name.clone();
        return Err(NativeError::create_throw(
            "LogicException",
            format!(
                "Can't truncate file {}",
                String::from_utf8_lossy(&file_name.unwrap_or_default())
            ),
        ));
    }
    Ok(PhpValue::Bool(
        php_stream.truncate_stream(native_context, new_size as u64),
    ))
}

/// `current(): string|array|false`
fn run_file_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    let has_current = read_open_file(file_payload, |open_file| {
        open_file.current_line.is_some() || open_file.current_record.is_some()
    })
    .unwrap_or(false);
    if !has_current {
        read_next_line(native_context, &this_object, file_payload, true)?;
    }
    let is_csv = file_payload.file_state.borrow().iterator_flags & READ_CSV_FLAG != 0;
    Ok(read_open_file(file_payload, |open_file| {
        match (&open_file.current_line, &open_file.current_record) {
            (Some(current_line), None) => make_string_value(current_line),
            (Some(current_line), Some(_)) if !is_csv => make_string_value(current_line),
            (_, Some(current_record)) => current_record.clone(),
            (None, None) => PhpValue::Bool(false),
        }
    })
    .unwrap_or(PhpValue::Bool(false)))
}

/// `key(): int`
fn run_file_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    Ok(PhpValue::Int(
        read_open_file(file_payload, |open_file| open_file.line_number).unwrap_or(0),
    ))
}

/// `next(): void`
fn run_file_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    free_current_line(file_payload);
    if file_payload.file_state.borrow().iterator_flags & READ_AHEAD_FLAG != 0 {
        read_next_line(native_context, &this_object, file_payload, true)?;
    }
    update_open_file(file_payload, |open_file| open_file.line_number += 1);
    Ok(PhpValue::Null)
}

/// `setFlags(int $flags): void`
fn run_file_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let file_flags = native_context.read_int_argument(0);
    downcast_file_payload(&native_payload)
        .file_state
        .borrow_mut()
        .iterator_flags = file_flags;
    Ok(PhpValue::Null)
}

/// `getFlags(): int`
fn run_file_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    Ok(PhpValue::Int(
        downcast_file_payload(&native_payload)
            .file_state
            .borrow()
            .iterator_flags
            & FILE_FLAG_MASK,
    ))
}

/// `setMaxLineLen(int $maxLength): void`
fn run_file_set_max_line_length(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    let max_length = native_context.read_int_argument(0);
    if max_length < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "maxLength",
            "must be greater than or equal to 0",
        ));
    }
    update_open_file(downcast_file_payload(&native_payload), |open_file| {
        open_file.max_line_length = max_length as usize
    });
    Ok(PhpValue::Null)
}

/// `getMaxLineLen(): int`
fn run_file_get_max_line_length(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_file_object(native_context)?;
    Ok(PhpValue::Int(
        read_open_file(downcast_file_payload(&native_payload), |open_file| {
            open_file.max_line_length as i64
        })
        .unwrap_or(0),
    ))
}

/// `hasChildren(): false`
fn run_file_has_children(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_file_object(native_context)?;
    Ok(PhpValue::Bool(false))
}

/// `getChildren(): null`
fn run_file_get_children(native_context: &mut dyn NativeContext) -> NativeResult {
    read_this_file_object(native_context)?;
    Ok(PhpValue::Null)
}

/// `seek(int $line): void`
fn run_file_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    let line_position = native_context.read_int_argument(0);
    if line_position < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "line",
            "must be greater than or equal to 0",
        ));
    }
    rewind_file(native_context, &this_object, file_payload)?;
    for _ in 0..line_position {
        if !read_next_line(native_context, &this_object, file_payload, true)? {
            return Ok(PhpValue::Null);
        }
    }
    if line_position > 0 && file_payload.file_state.borrow().iterator_flags & READ_AHEAD_FLAG == 0 {
        update_open_file(file_payload, |open_file| open_file.line_number += 1);
        free_current_line(file_payload);
    }
    Ok(PhpValue::Null)
}

/// `__toString(): string`
fn run_file_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_file_object(native_context)?;
    let file_payload = downcast_file_payload(&native_payload);
    read_open_stream(file_payload)?;
    let has_line =
        read_open_file(file_payload, |open_file| open_file.current_line.is_some()).unwrap_or(false);
    if !has_line {
        read_next_line(native_context, &this_object, file_payload, false)?;
    }
    Ok(make_string_value(
        &read_open_file(file_payload, |open_file| open_file.current_line.clone())
            .flatten()
            .unwrap_or_default(),
    ))
}

/// `$this` and its file data; an object whose constructor didn't open a
/// file can't be used.
fn read_this_file_object(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    crate::file_info::read_this_file(native_context)
}

/// The open stream, or "Object not initialized" (php-src's
/// `CHECK_SPL_FILE_OBJECT_IS_INITIALIZED`).
fn read_open_stream(file_payload: &FilePayload) -> Result<Rc<PhpStream>, NativeError> {
    read_open_file(file_payload, |open_file| {
        PhpStream::find_resource_stream(&open_file.stream_resource)
    })
    .flatten()
    .ok_or_else(create_uninitialized_error)
}

fn read_open_file<ResultType>(
    file_payload: &FilePayload,
    read_value: impl FnOnce(&OpenFileState) -> ResultType,
) -> Option<ResultType> {
    file_payload
        .file_state
        .borrow()
        .open_file
        .as_ref()
        .map(read_value)
}

fn update_open_file(file_payload: &FilePayload, update_value: impl FnOnce(&mut OpenFileState)) {
    if let Some(open_file) = file_payload.file_state.borrow_mut().open_file.as_mut() {
        update_value(open_file);
    }
}

/// php-src's `spl_filesystem_file_free_line()`.
fn free_current_line(file_payload: &FilePayload) {
    update_open_file(file_payload, |open_file| {
        open_file.current_line = None;
        open_file.current_record = None;
    });
}

/// php-src's `spl_filesystem_file_open()`: a directory can't be opened;
/// the open's warnings become a `RuntimeException`.
fn open_file_object(
    native_context: &mut dyn NativeContext,
    file_payload: &FilePayload,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    use_include_path: bool,
    context_index: usize,
) -> Result<(), NativeError> {
    if !php_stream::has_wrapper_scheme(path_bytes)
        && native_context
            .get_file_access()
            .is_directory_path(&php_stream::make_os_path(path_bytes))
    {
        return Err(NativeError::create_throw(
            "LogicException",
            "Cannot use SplFileObject with directories",
        ));
    }
    let old_class = native_context.replace_error_handling(Some("RuntimeException"));
    let open_result = php_stream::read_context_argument(native_context, context_index, true)
        .and_then(|stream_context| {
            php_stream::open_stream(
                native_context,
                path_bytes,
                mode_bytes,
                StreamOpenFlag {
                    use_include_path,
                    report_errors: true,
                    is_for_include: false,
                    is_header_only: false,
                },
                stream_context,
            )
        });
    native_context.replace_error_handling(old_class.as_deref());
    let Some(stream_resource) = open_result? else {
        return Err(NativeError::create_throw(
            "RuntimeException",
            format!("Cannot open file '{}'", String::from_utf8_lossy(path_bytes)),
        ));
    };
    let mut path_length = path_bytes.len();
    if path_length > 1 && path_bytes[path_length - 1] == b'/' {
        path_length -= 1;
    }
    let mut file_state = file_payload.file_state.borrow_mut();
    file_state.file_name = Some(path_bytes[..path_length].to_vec());
    file_state.open_file = Some(OpenFileState {
        stream_resource,
        open_mode: mode_bytes.to_vec(),
        current_line: None,
        current_record: None,
        line_number: 0,
        max_line_length: 0,
        delimiter_byte: b',',
        enclosure_byte: b'"',
        escape_byte: Some(b'\\'),
        is_escape_default: true,
    });
    Ok(())
}

/// The CSV controls of `fgetcsv()` (from argument 0) and `fputcsv()`
/// (from argument 1): the object's own unless given. Using the default
/// escape character without saying so is deprecated.
fn read_csv_controls(
    native_context: &mut dyn NativeContext,
    file_payload: &FilePayload,
    first_index: usize,
) -> Result<(u8, u8, Option<u8>), NativeError> {
    let (delimiter_default, enclosure_default, escape_default, is_escape_default) =
        read_open_file(file_payload, |open_file| {
            (
                open_file.delimiter_byte,
                open_file.enclosure_byte,
                open_file.escape_byte,
                open_file.is_escape_default,
            )
        })
        .ok_or_else(create_uninitialized_error)?;
    let delimiter_byte =
        read_control_character(native_context, first_index, "separator", delimiter_default)?;
    let enclosure_byte = read_control_character(
        native_context,
        first_index + 1,
        "enclosure",
        enclosure_default,
    )?;
    let escape_index = first_index + 2;
    let escape_byte = if native_context.is_argument_passed(escape_index) {
        nphp_ext_standard::read_csv_escape(native_context, escape_index)?
    } else {
        if is_escape_default {
            native_context.report_deprecation(
                "the $escape parameter must be provided, as its default value will change, either explicitly or via SplFileObject::setCsvControl()",
            );
        }
        escape_default
    };
    Ok((delimiter_byte, enclosure_byte, escape_byte))
}

fn read_control_character(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
    default_byte: u8,
) -> Result<u8, NativeError> {
    if !native_context.is_argument_passed(parameter_index) {
        return Ok(default_byte);
    }
    nphp_ext_standard::read_single_character(native_context, parameter_index, parameter_name)
}

/// php-src's `spl_filesystem_file_read_ex()`: reads the next line into
/// `current_line`. False when the file is at its end (a
/// `RuntimeException` unless `is_silent`).
fn read_file_line(
    native_context: &mut dyn NativeContext,
    file_payload: &FilePayload,
    is_silent: bool,
    line_add: i64,
    is_csv: bool,
) -> Result<bool, NativeError> {
    free_current_line(file_payload);
    let php_stream = read_open_stream(file_payload)?;
    if php_stream.is_at_end(native_context) {
        if is_silent {
            return Ok(false);
        }
        let file_name = file_payload.file_state.borrow().file_name.clone();
        return Err(NativeError::create_throw(
            "RuntimeException",
            format!(
                "Cannot read from file {}",
                String::from_utf8_lossy(&file_name.unwrap_or_default())
            ),
        ));
    }
    let max_line_length =
        read_open_file(file_payload, |open_file| open_file.max_line_length).unwrap_or(0);
    let read_line = php_stream.read_line(
        native_context,
        (max_line_length > 0).then_some(max_line_length + 1),
    );
    let drops_new_line =
        !is_csv && file_payload.file_state.borrow().iterator_flags & DROP_NEW_LINE_FLAG != 0;
    let mut line_bytes = read_line.unwrap_or_default();
    if drops_new_line && line_bytes.last() == Some(&b'\n') {
        line_bytes.pop();
        if line_bytes.last() == Some(&b'\r') {
            line_bytes.pop();
        }
    }
    update_open_file(file_payload, |open_file| {
        open_file.current_line = Some(line_bytes);
        open_file.line_number += line_add;
    });
    Ok(true)
}

/// php-src's `spl_filesystem_file_read()`: a line counts when one was
/// read before.
fn read_counted_line(
    native_context: &mut dyn NativeContext,
    file_payload: &FilePayload,
    is_silent: bool,
    is_csv: bool,
) -> Result<bool, NativeError> {
    let line_add = i64::from(
        read_open_file(file_payload, |open_file| open_file.current_line.is_some()).unwrap_or(false),
    );
    read_file_line(native_context, file_payload, is_silent, line_add, is_csv)
}

/// php-src's `is_line_empty()`.
fn is_line_empty(file_payload: &FilePayload) -> bool {
    let file_state = file_payload.file_state.borrow();
    let csv_drops_new_line = file_state.iterator_flags & READ_CSV_FLAG != 0
        && file_state.iterator_flags & DROP_NEW_LINE_FLAG != 0;
    file_state.open_file.as_ref().is_none_or(|open_file| {
        let current_line = open_file.current_line.as_deref().unwrap_or_default();
        current_line.is_empty() || (csv_drops_new_line && matches!(current_line, b"\n" | b"\r\n"))
    })
}

/// php-src's `spl_filesystem_file_read_csv()`: the next record (empty
/// lines skipped with `SKIP_EMPTY`); `None` at the end.
fn read_csv_record(
    native_context: &mut dyn NativeContext,
    file_payload: &FilePayload,
    [delimiter_byte, enclosure_byte]: [u8; 2],
    escape_byte: Option<u8>,
    is_silent: bool,
) -> Result<Option<PhpValue>, NativeError> {
    loop {
        if !read_counted_line(native_context, file_payload, is_silent, true)? {
            return Ok(None);
        }
        let skips_empty = file_payload.file_state.borrow().iterator_flags & SKIP_EMPTY_FLAG != 0;
        if !(skips_empty && is_line_empty(file_payload)) {
            break;
        }
    }
    let php_stream = read_open_stream(file_payload)?;
    let first_line = read_open_file(file_payload, |open_file| open_file.current_line.clone())
        .flatten()
        .unwrap_or_default();
    let record_value = nphp_ext_standard::read_csv_fields(
        native_context,
        &php_stream,
        first_line,
        delimiter_byte,
        enclosure_byte,
        escape_byte,
    );
    update_open_file(file_payload, |open_file| {
        open_file.current_record = Some(record_value.clone())
    });
    Ok(Some(record_value))
}

/// php-src's `spl_filesystem_file_read_line_ex()`: a CSV record, a line
/// from a user `getCurrentLine()`, or a line.
fn read_line_once(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    file_payload: &FilePayload,
    is_silent: bool,
) -> Result<bool, NativeError> {
    if file_payload.file_state.borrow().iterator_flags & READ_CSV_FLAG != 0 {
        let control_bytes = read_open_file(file_payload, |open_file| {
            (
                open_file.delimiter_byte,
                open_file.enclosure_byte,
                open_file.escape_byte,
            )
        })
        .ok_or_else(create_uninitialized_error)?;
        return Ok(read_csv_record(
            native_context,
            file_payload,
            [control_bytes.0, control_bytes.1],
            control_bytes.2,
            is_silent,
        )?
        .is_some());
    }
    if native_context.is_internal_method(this_object, "getCurrentLine") {
        return read_counted_line(native_context, file_payload, is_silent, false);
    }
    free_current_line(file_payload);
    let php_stream = read_open_stream(file_payload)?;
    if php_stream.is_at_end(native_context) {
        if is_silent {
            return Ok(false);
        }
        let file_name = file_payload.file_state.borrow().file_name.clone();
        return Err(NativeError::create_throw(
            "RuntimeException",
            format!(
                "Cannot read from file {}",
                String::from_utf8_lossy(&file_name.unwrap_or_default())
            ),
        ));
    }
    let line_value = native_context.call_method(this_object, "getCurrentLine", Vec::new())?;
    let PhpValue::String(line_text) = line_value.resolve_reference() else {
        return Err(NativeError::create_type_error(format!(
            "{}::getCurrentLine(): Return value must be of type string, {} returned",
            this_object.get_display_class_name(),
            php_stream::describe_value_name(&line_value.resolve_reference())
        )));
    };
    update_open_file(file_payload, |open_file| {
        if open_file.current_line.is_some() || open_file.current_record.is_some() {
            open_file.line_number += 1;
        }
        open_file.current_line = Some(line_text.get_byte_slice().to_vec());
        open_file.current_record = None;
    });
    Ok(true)
}

/// php-src's `spl_filesystem_file_read_line()`: with `SKIP_EMPTY`, past
/// empty lines.
fn read_next_line(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    file_payload: &FilePayload,
    is_silent: bool,
) -> Result<bool, NativeError> {
    let mut is_read = read_line_once(native_context, this_object, file_payload, is_silent)?;
    while is_read
        && file_payload.file_state.borrow().iterator_flags & SKIP_EMPTY_FLAG != 0
        && is_line_empty(file_payload)
    {
        free_current_line(file_payload);
        is_read = read_line_once(native_context, this_object, file_payload, is_silent)?;
    }
    Ok(is_read)
}

/// php-src's `spl_filesystem_file_rewind()`.
fn rewind_file(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    file_payload: &FilePayload,
) -> Result<(), NativeError> {
    let php_stream = read_open_stream(file_payload)?;
    if !php_stream.seek_position(native_context, 0, SEEK_SET) {
        let file_name = file_payload.file_state.borrow().file_name.clone();
        return Err(NativeError::create_throw(
            "RuntimeException",
            format!(
                "Cannot rewind file {}",
                String::from_utf8_lossy(&file_name.unwrap_or_default())
            ),
        ));
    }
    free_current_line(file_payload);
    update_open_file(file_payload, |open_file| open_file.line_number = 0);
    if file_payload.file_state.borrow().iterator_flags & READ_AHEAD_FLAG != 0 {
        read_next_line(native_context, this_object, file_payload, true)?;
    }
    Ok(())
}
