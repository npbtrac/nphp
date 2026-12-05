//! The stream functions: `fopen()` and the `f*()` functions on an open
//! stream (php-src's `file.c`), the `stream_*()` functions and stream
//! contexts (`streamsfuncs.c`), and directory handles (`dir.c`). The
//! streams themselves are [`nphp_ext_api::php_stream`].

use std::rc::Rc;

use nphp_ext_api::php_stream::{
    self, CONTEXT_RESOURCE_TYPE, PhpStream, SEEK_CUR, SEEK_SET, StreamContext, StreamOpenFlag,
    StreamRegistry,
};
use nphp_ext_api::{
    ArrayKey, FileLockKind, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    PhpArray, PhpString, PhpValue, ResourceHandle, make_string_value,
};

use crate::file_function::build_stat_array;

/// `flock()`'s operations.
const LOCK_SH: i64 = 1;
const LOCK_EX: i64 = 2;
const LOCK_UN: i64 = 3;
const LOCK_NB: i64 = 4;

/// `fopen(string $filename, string $mode, bool $use_include_path = false, $context = null)`
pub fn run_fopen(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_argument(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let mode_text = native_context.read_string_argument(1);
    let use_include_path = native_context.read_bool_argument(2);
    let stream_context = php_stream::read_context_argument(native_context, 3, true)?;
    let open_flag = StreamOpenFlag {
        use_include_path,
        report_errors: true,
        is_for_include: false,
        is_header_only: false,
    };
    Ok(
        match php_stream::open_stream(
            native_context,
            path_text.get_byte_slice(),
            mode_text.get_byte_slice(),
            open_flag,
            stream_context,
        )? {
            Some(resource_handle) => PhpValue::Resource(resource_handle),
            None => PhpValue::Bool(false),
        },
    )
}

/// `fclose($stream): bool`
pub fn run_fclose(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, php_stream) =
        php_stream::read_stream_argument(native_context, 0, "stream")?;
    if php_stream.is_fclose_refused() {
        native_context
            .report_warning("cannot close the provided stream, as it must not be manually closed");
        return Ok(PhpValue::Bool(false));
    }
    close_stream_resource(native_context, &resource_handle);
    Ok(PhpValue::Bool(true))
}

/// `feof($stream): bool`
pub fn run_feof(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(PhpValue::Bool(php_stream.is_at_end(native_context)))
}

/// `fgets($stream, ?int $length = null): string|false`
pub fn run_fgets(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let max_length = match native_context.read_optional_int_argument(1) {
        None => None,
        Some(max_length) if max_length <= 0 => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "length",
                "must be greater than 0",
            ));
        }
        Some(max_length) => Some(max_length as usize),
    };
    Ok(match php_stream.read_line(native_context, max_length) {
        Some(line_bytes) => make_string_value(&line_bytes),
        None => PhpValue::Bool(false),
    })
}

/// `fgetc($stream): string|false`
pub fn run_fgetc(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(match php_stream.read_bytes(native_context, 1) {
        Some(read_bytes) if !read_bytes.is_empty() => make_string_value(&read_bytes),
        _ => PhpValue::Bool(false),
    })
}

/// `fread($stream, int $length): string|false`
pub fn run_fread(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let read_length = native_context.read_int_argument(1);
    if read_length <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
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

/// `fwrite($stream, string $data, ?int $length = null): int|false` (and
/// `fputs()`)
pub fn run_fwrite(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_result = php_stream::read_stream_argument(native_context, 0, "stream");
    let data_text = native_context.read_string_argument(1);
    let data_bytes = data_text.get_byte_slice();
    let write_length = match native_context.read_optional_int_argument(2) {
        None => data_bytes.len(),
        Some(max_length) if max_length <= 0 => 0,
        Some(max_length) => (max_length as usize).min(data_bytes.len()),
    };
    let (_, php_stream) = stream_result?;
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

/// `fflush($stream): bool`
pub fn run_fflush(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(PhpValue::Bool(php_stream.flush_stream(native_context)))
}

/// `rewind($stream): bool`
pub fn run_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(PhpValue::Bool(php_stream.seek_position(
        native_context,
        0,
        SEEK_SET,
    )))
}

/// `ftell($stream): int|false`
pub fn run_ftell(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(match php_stream.get_position() {
        -1 => PhpValue::Bool(false),
        current_position => PhpValue::Int(current_position),
    })
}

/// `fseek($stream, int $offset, int $whence = SEEK_SET): int`
pub fn run_fseek(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let seek_offset = native_context.read_int_argument(1);
    let seek_whence = if native_context.get_argument_count() > 2 {
        native_context.read_int_argument(2)
    } else {
        SEEK_SET
    };
    Ok(PhpValue::Int(
        if php_stream.seek_position(native_context, seek_offset, seek_whence) {
            0
        } else {
            -1
        },
    ))
}

/// `fpassthru($stream): int`
pub fn run_fpassthru(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let content_bytes = php_stream.read_remaining(native_context, None);
    native_context.write_output(&content_bytes);
    Ok(PhpValue::Int(content_bytes.len() as i64))
}

/// `ftruncate($stream, int $size): bool`
pub fn run_ftruncate(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let new_size = native_context.read_int_argument(1);
    if new_size < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "size",
            "must be greater than or equal to 0",
        ));
    }
    if !php_stream.can_truncate(native_context) {
        native_context.report_warning("Can't truncate this stream!");
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(
        php_stream.truncate_stream(native_context, new_size as u64),
    ))
}

/// `fstat($stream): array|false`
pub fn run_fstat(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(match php_stream.read_metadata(native_context) {
        Some(file_metadata) => PhpValue::Array(build_stat_array(&file_metadata)),
        None => PhpValue::Bool(false),
    })
}

/// `fsync($stream): bool`
pub fn run_fsync(native_context: &mut dyn NativeContext) -> NativeResult {
    sync_stream_argument(native_context, false)
}

/// `fdatasync($stream): bool`
pub fn run_fdatasync(native_context: &mut dyn NativeContext) -> NativeResult {
    sync_stream_argument(native_context, true)
}

/// `flock($stream, int $operation, &$would_block = null): bool`
pub fn run_flock(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let lock_operation = native_context.read_int_argument(1);
    apply_stream_lock(native_context, &php_stream, lock_operation, 1)
}

/// php-src's `php_flock_common()`: `flock()` and `SplFileObject::flock()`,
/// whose `$operation` is argument `operation_index` and `&$would_block`
/// the next one.
pub fn apply_stream_lock(
    native_context: &mut dyn NativeContext,
    php_stream: &PhpStream,
    lock_operation: i64,
    operation_index: usize,
) -> NativeResult {
    let would_block_index = operation_index + 1;
    let lock_kind = match lock_operation & 3 {
        LOCK_SH => FileLockKind::SharedLock,
        LOCK_EX => FileLockKind::ExclusiveLock,
        LOCK_UN => FileLockKind::ReleaseLock,
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                operation_index + 1,
                "operation",
                "must be one of LOCK_SH, LOCK_EX, or LOCK_UN",
            ));
        }
    };
    let has_would_block = native_context.is_argument_passed(would_block_index);
    if has_would_block {
        native_context.write_reference_argument(would_block_index, PhpValue::Int(0));
    }
    match php_stream.lock_stream(native_context, lock_kind, lock_operation & LOCK_NB != 0) {
        Some(Ok(())) => Ok(PhpValue::Bool(true)),
        Some(Err(io_error)) => {
            if has_would_block && io_error.raw_os_error() == Some(libc::EWOULDBLOCK) {
                native_context.write_reference_argument(would_block_index, PhpValue::Int(1));
            }
            Ok(PhpValue::Bool(false))
        }
        None => Ok(PhpValue::Bool(false)),
    }
}

/// `tmpfile()`
pub fn run_tmpfile(native_context: &mut dyn NativeContext) -> NativeResult {
    let temp_directory = crate::file_function::run_sys_get_temp_dir(native_context)?;
    let temp_directory = native_context.convert_to_string(&temp_directory)?;
    Ok(
        match php_stream::create_temp_file_stream(
            native_context,
            &php_stream::make_os_path(temp_directory.get_byte_slice()),
        ) {
            Some(resource_handle) => PhpValue::Resource(resource_handle),
            None => PhpValue::Bool(false),
        },
    )
}

/// `fprintf($stream, string $format, mixed ...$values): int`
pub fn run_fprintf(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let format_text = native_context.read_string_argument(1);
    let argument_items = crate::format_function::read_variadic_items(native_context, 2);
    let result_bytes = crate::format_function::format_text(
        native_context,
        format_text.get_byte_slice(),
        &argument_items,
        3,
        false,
    )?;
    php_stream.write_bytes(native_context, &result_bytes);
    Ok(PhpValue::Int(result_bytes.len() as i64))
}

/// `vfprintf($stream, string $format, array $values): int`
pub fn run_vfprintf(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let format_text = native_context.read_string_argument(1);
    let argument_items = native_context
        .read_array_argument(2)
        .iterate_entry_items()
        .map(|(_, element_value)| element_value.resolve_reference())
        .collect::<Vec<_>>();
    let result_bytes = crate::format_function::format_text(
        native_context,
        format_text.get_byte_slice(),
        &argument_items,
        3,
        true,
    )?;
    php_stream.write_bytes(native_context, &result_bytes);
    Ok(PhpValue::Int(result_bytes.len() as i64))
}

/// `fgetcsv($stream, ?int $length = null, string $separator = ",", string $enclosure = "\"", string $escape = "\\"): array|false`
pub fn run_fgetcsv(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let delimiter_byte = read_csv_character(native_context, 2, "separator", b',')?;
    let enclosure_byte = read_csv_character(native_context, 3, "enclosure", b'"')?;
    let escape_byte = crate::binary_function::read_csv_escape(native_context, 4)?;
    let max_length = match native_context.read_optional_int_argument(1) {
        None | Some(0) => None,
        Some(line_length) if !(0..=i64::MAX - 1).contains(&line_length) => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "length",
                &format!("must be between 0 and {}", i64::MAX - 1),
            ));
        }
        Some(line_length) => Some(line_length as usize + 1),
    };
    let Some(first_line) = php_stream.read_line(native_context, max_length) else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(read_csv_fields(
        native_context,
        &php_stream,
        first_line,
        delimiter_byte,
        enclosure_byte,
        escape_byte,
    ))
}

/// `fputcsv($stream, array $fields, string $separator = ",", string $enclosure = "\"", string $escape = "\\", string $eol = "\n"): int|false`
pub fn run_fputcsv(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let field_array = native_context.read_array_argument(1);
    let delimiter_byte = read_csv_character(native_context, 2, "separator", b',')?;
    let enclosure_byte = read_csv_character(native_context, 3, "enclosure", b'"')?;
    let escape_byte = crate::binary_function::read_csv_escape(native_context, 4)?;
    let line_ending = match native_context.get_argument_count() > 5 {
        true => native_context.read_optional_string_argument(5).map_or_else(
            || b"\n".to_vec(),
            |line_ending| line_ending.get_byte_slice().to_vec(),
        ),
        false => b"\n".to_vec(),
    };
    write_csv_fields(
        native_context,
        &php_stream,
        &field_array,
        [delimiter_byte, enclosure_byte],
        escape_byte,
        &line_ending,
    )
}

/// `fscanf($stream, string $format, mixed &...$vars): array|int|false|null`
pub fn run_fscanf(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_value = native_context.read_argument(0).resolve_reference();
    let PhpValue::Resource(resource_handle) = &argument_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            0,
            "stream",
            &argument_value,
        ));
    };
    let format_text = native_context.read_string_argument(1);
    let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) else {
        return Err(NativeError::create_type_error(format!(
            "{}(): supplied resource is not a valid File-Handle resource",
            native_context.get_function_name()
        )));
    };
    let Some(line_bytes) = php_stream.read_line(native_context, None) else {
        return Ok(PhpValue::Bool(false));
    };
    crate::binary_function::scan_formatted(
        native_context,
        &line_bytes,
        format_text.get_byte_slice(),
        2,
    )
}

/// The fields of a CSV record that starts with `first_line`, reading the
/// next lines of `php_stream` while a field is still enclosed; `[null]`
/// for a blank line (php-src's `php_bc_fgetcsv_empty_line()`).
pub fn read_csv_fields(
    native_context: &mut dyn NativeContext,
    php_stream: &PhpStream,
    first_line: Vec<u8>,
    delimiter_byte: u8,
    enclosure_byte: u8,
    escape_byte: Option<u8>,
) -> PhpValue {
    let field_items = crate::binary_function::parse_csv_record(
        first_line,
        delimiter_byte,
        enclosure_byte,
        escape_byte,
        &mut || php_stream.read_line(native_context, None),
    );
    PhpValue::Array(PhpArray::create_list(match field_items {
        Some(field_items) => field_items
            .iter()
            .map(|field_bytes| make_string_value(field_bytes))
            .collect(),
        None => vec![PhpValue::Null],
    }))
}

/// php-src's `php_fputcsv()`: writes the fields as one CSV line; the
/// number of bytes written, or false.
pub fn write_csv_fields(
    native_context: &mut dyn NativeContext,
    php_stream: &PhpStream,
    field_array: &PhpArray,
    [delimiter_byte, enclosure_byte]: [u8; 2],
    escape_byte: Option<u8>,
    line_ending: &[u8],
) -> NativeResult {
    let mut field_items = Vec::with_capacity(field_array.get_length());
    for (_, field_value) in field_array.iterate_entry_items() {
        field_items.push(
            native_context
                .convert_to_string(&field_value.resolve_reference())?
                .get_byte_slice()
                .to_vec(),
        );
    }
    let line_bytes = crate::binary_function::format_csv_line(
        &field_items,
        delimiter_byte,
        enclosure_byte,
        escape_byte,
        line_ending,
    );
    Ok(match php_stream.write_bytes(native_context, &line_bytes) {
        Some(written_count) => PhpValue::Int(written_count as i64),
        None => PhpValue::Bool(false),
    })
}

/// `stream_get_contents($stream, ?int $length = null, int $offset = -1): string|false`
pub fn run_stream_get_contents(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let max_length = match native_context.read_optional_int_argument(1) {
        None | Some(-1) => None,
        Some(max_length) if max_length < 0 => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "length",
                "must be greater than or equal to -1",
            ));
        }
        Some(max_length) => Some(max_length as usize),
    };
    let wanted_position = if native_context.get_argument_count() > 2 {
        native_context.read_int_argument(2)
    } else {
        -1
    };
    if wanted_position >= 0 {
        let current_position = php_stream.get_position();
        let is_moved = if current_position >= 0 && wanted_position > current_position {
            php_stream.seek_position(native_context, wanted_position - current_position, SEEK_CUR)
        } else if wanted_position < current_position {
            php_stream.seek_position(native_context, wanted_position, SEEK_SET)
        } else {
            true
        };
        if !is_moved {
            native_context.report_warning(&format!(
                "Failed to seek to position {wanted_position} in the stream"
            ));
            return Ok(PhpValue::Bool(false));
        }
    }
    if max_length == Some(0) {
        return Ok(make_string_value(b""));
    }
    let content_bytes = php_stream.read_remaining(native_context, max_length);
    Ok(make_string_value(&content_bytes))
}

/// `stream_copy_to_stream($from, $to, ?int $length = null, int $offset = 0): int|false`
pub fn run_stream_copy_to_stream(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, source_stream) = php_stream::read_stream_argument(native_context, 0, "from")?;
    let (_, target_stream) = php_stream::read_stream_argument(native_context, 1, "to")?;
    let max_length = match native_context.read_optional_int_argument(2) {
        None => None,
        Some(max_length) if max_length < 0 => None,
        Some(max_length) => Some(max_length as usize),
    };
    let start_offset = if native_context.get_argument_count() > 3 {
        native_context.read_int_argument(3)
    } else {
        0
    };
    if start_offset > 0 && !source_stream.seek_position(native_context, start_offset, SEEK_SET) {
        native_context.report_warning(&format!(
            "Failed to seek to position {start_offset} in the stream"
        ));
        return Ok(PhpValue::Bool(false));
    }
    Ok(
        match php_stream::copy_stream_bytes(
            native_context,
            &source_stream,
            &target_stream,
            max_length,
        ) {
            Some(copied_count) => PhpValue::Int(copied_count as i64),
            None => PhpValue::Bool(false),
        },
    )
}

/// `stream_get_meta_data($stream): array` (and `socket_get_status()`)
pub fn run_stream_get_meta_data(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let meta_data = php_stream.describe_meta_data();
    // A temp stream gives its own entries (a `data:` stream's media
    // type) in place of the first three.
    let has_own_meta = meta_data.own_meta.is_some();
    let mut meta_array = meta_data
        .own_meta
        .clone()
        .unwrap_or_else(PhpArray::create_empty);
    let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
        meta_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
    };
    if !has_own_meta {
        // php-src's openssl socket adds its `crypto` entry first.
        if let Some(crypto_meta) = meta_data.crypto_meta.clone() {
            set_entry("crypto", PhpValue::Array(crypto_meta));
        }
        set_entry("timed_out", PhpValue::Bool(meta_data.is_timed_out));
        set_entry("blocked", PhpValue::Bool(meta_data.is_blocked));
        set_entry("eof", PhpValue::Bool(meta_data.is_eof));
    }
    if let Some(wrapper_data) = meta_data.wrapper_data.clone() {
        set_entry("wrapper_data", wrapper_data);
    }
    if let Some(wrapper_type) = meta_data.wrapper_type {
        set_entry("wrapper_type", PhpValue::from(wrapper_type));
    }
    set_entry("stream_type", PhpValue::from(meta_data.stream_type));
    set_entry("mode", make_string_value(&meta_data.mode_text));
    set_entry("unread_bytes", PhpValue::Int(meta_data.unread_count));
    set_entry("seekable", PhpValue::Bool(meta_data.is_seekable));
    if let Some(uri_text) = &meta_data.uri_text {
        set_entry("uri", make_string_value(uri_text));
    }
    Ok(PhpValue::Array(meta_array))
}

/// `stream_get_line($stream, int $length, string $ending = ""): string|false`
pub fn run_stream_get_line(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let max_length = native_context.read_int_argument(1);
    if max_length < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must be greater than or equal to 0",
        ));
    }
    let ending_text = if native_context.get_argument_count() > 2 {
        native_context.read_string_argument(2)
    } else {
        PhpString::create_empty()
    };
    Ok(
        match php_stream.read_record(
            native_context,
            max_length as usize,
            ending_text.get_byte_slice(),
        ) {
            Some(record_bytes) => make_string_value(&record_bytes),
            None => PhpValue::Bool(false),
        },
    )
}

/// `stream_select(?array &$read, ?array &$write, ?array &$except,
/// ?int $seconds, ?int $microseconds = null): int|false` (php-src's
/// `streamsfuncs.c`): waits until a stream can be read or written. Only
/// the streams with a descriptor take part (files, pipes, the standard
/// streams); a stream with read-ahead bytes counts as readable at once.
/// php-src's `select(2)` is `poll(2)` here, with `select()`'s idea of
/// ready (Linux's `POLLIN_SET`, `POLLOUT_SET` and `POLLEX_SET`).
pub fn run_stream_select(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut stream_set_items: Vec<Option<Vec<SelectedStream>>> = Vec::new();
    let mut has_descriptor = false;
    let mut max_descriptor = 0;
    for parameter_index in 0..3 {
        let PhpValue::Array(stream_array) = native_context
            .read_argument(parameter_index)
            .resolve_reference()
        else {
            stream_set_items.push(None);
            continue;
        };
        let mut selected_items = Vec::new();
        for (entry_key, entry_value) in stream_array.iterate_entry_items() {
            let entry_value = entry_value.resolve_reference();
            let PhpValue::Resource(resource_handle) = &entry_value else {
                continue;
            };
            let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) else {
                continue;
            };
            let file_descriptor = php_stream.cast_to_descriptor(native_context, true, true);
            if let Some(file_descriptor) = file_descriptor {
                has_descriptor = true;
                max_descriptor = max_descriptor.max(file_descriptor);
            }
            selected_items.push(SelectedStream {
                entry_key,
                entry_value: entry_value.clone(),
                php_stream,
                file_descriptor,
            });
        }
        stream_set_items.push(Some(selected_items));
    }
    if !has_descriptor {
        return Err(NativeError::create_value_error(
            "No stream arrays were passed",
        ));
    }
    let timeout_seconds = native_context.read_optional_int_argument(3);
    let timeout_microseconds = native_context.read_optional_int_argument(4);
    let wait_timeout = match timeout_seconds {
        None => {
            if timeout_microseconds.is_some_and(|timeout_microseconds| timeout_microseconds != 0) {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    5,
                    "microseconds",
                    "must be null when argument #4 ($seconds) is null",
                ));
            }
            None
        }
        Some(timeout_seconds) => {
            let timeout_microseconds = timeout_microseconds.unwrap_or(0);
            if timeout_seconds < 0 {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    4,
                    "seconds",
                    "must be greater than or equal to 0",
                ));
            }
            if timeout_microseconds < 0 {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    5,
                    "microseconds",
                    "must be greater than or equal to 0",
                ));
            }
            Some(libc::timespec {
                tv_sec: timeout_seconds.saturating_add(timeout_microseconds / 1_000_000)
                    as libc::time_t,
                tv_nsec: ((timeout_microseconds % 1_000_000) * 1000) as libc::c_long,
            })
        }
    };
    // Streams with read-ahead bytes are readable without waiting.
    if let Some(Some(read_items)) = stream_set_items.first() {
        let mut buffered_array = PhpArray::create_empty();
        for selected_stream in read_items {
            if selected_stream.php_stream.count_unread_bytes() > 0 {
                buffered_array.set_value(
                    selected_stream.entry_key.clone(),
                    selected_stream.entry_value.clone(),
                );
            }
        }
        if !buffered_array.is_empty() {
            let ready_count = buffered_array.get_length() as i64;
            native_context.write_reference_argument(0, PhpValue::Array(buffered_array));
            for (parameter_index, stream_set) in stream_set_items.iter().enumerate().skip(1) {
                if stream_set.is_some() {
                    native_context.write_reference_argument(
                        parameter_index,
                        PhpValue::Array(PhpArray::create_empty()),
                    );
                }
            }
            return Ok(PhpValue::Int(ready_count));
        }
    }
    // One `pollfd` per descriptor, asking for what its sets ask.
    const SET_EVENT_ITEMS: [libc::c_short; 3] = [libc::POLLIN, libc::POLLOUT, libc::POLLPRI];
    let mut poll_items: Vec<libc::pollfd> = Vec::new();
    for (set_index, selected_items) in stream_set_items.iter().enumerate() {
        for file_descriptor in selected_items
            .iter()
            .flatten()
            .filter_map(|selected_stream| selected_stream.file_descriptor)
        {
            match poll_items
                .iter_mut()
                .find(|poll_item| poll_item.fd == file_descriptor)
            {
                Some(poll_item) => poll_item.events |= SET_EVENT_ITEMS[set_index],
                None => poll_items.push(libc::pollfd {
                    fd: file_descriptor,
                    events: SET_EVENT_ITEMS[set_index],
                    revents: 0,
                }),
            }
        }
    }
    let timeout_pointer = match &wait_timeout {
        Some(wait_timeout) => wait_timeout as *const libc::timespec,
        None => std::ptr::null(),
    };
    // SAFETY: the list and the timeout outlive the call.
    let poll_result = unsafe {
        libc::ppoll(
            poll_items.as_mut_ptr(),
            poll_items.len() as libc::nfds_t,
            timeout_pointer,
            std::ptr::null(),
        )
    };
    let invalid_descriptor = poll_items
        .iter()
        .any(|poll_item| poll_item.revents & libc::POLLNVAL != 0);
    if poll_result < 0 || invalid_descriptor {
        let io_error = if poll_result < 0 {
            std::io::Error::last_os_error()
        } else {
            std::io::Error::from_raw_os_error(libc::EBADF)
        };
        native_context.report_warning(&format!(
            "Unable to select [{}]: {} (max_fd={max_descriptor})",
            io_error.raw_os_error().unwrap_or(0),
            php_stream::describe_io_error(&io_error)
        ));
        return Ok(PhpValue::Bool(false));
    }
    // Linux's `select()`: what counts as ready in each set.
    const SET_READY_ITEMS: [libc::c_short; 3] = [
        libc::POLLIN | libc::POLLHUP | libc::POLLERR,
        libc::POLLOUT | libc::POLLERR,
        libc::POLLPRI,
    ];
    let mut ready_count = 0;
    for (set_index, selected_items) in stream_set_items.iter().enumerate() {
        let Some(selected_items) = selected_items else {
            continue;
        };
        let is_descriptor_ready = |file_descriptor: i32| {
            poll_items.iter().any(|poll_item| {
                poll_item.fd == file_descriptor
                    && poll_item.revents & SET_READY_ITEMS[set_index] != 0
            })
        };
        // php-src casts each stream again (a user stream's
        // `stream_cast()` runs again).
        let mut ready_array = PhpArray::create_empty();
        for selected_stream in selected_items {
            if selected_stream
                .php_stream
                .cast_to_descriptor(native_context, true, true)
                .is_some_and(is_descriptor_ready)
            {
                ready_array.set_value(
                    selected_stream.entry_key.clone(),
                    selected_stream.entry_value.clone(),
                );
            }
        }
        // `select()` counts each descriptor once per set.
        let mut counted_items: Vec<i32> = Vec::new();
        for file_descriptor in selected_items
            .iter()
            .filter_map(|selected_stream| selected_stream.file_descriptor)
        {
            if is_descriptor_ready(file_descriptor) && !counted_items.contains(&file_descriptor) {
                counted_items.push(file_descriptor);
            }
        }
        ready_count += counted_items.len() as i64;
        native_context.write_reference_argument(set_index, PhpValue::Array(ready_array));
    }
    Ok(PhpValue::Int(ready_count))
}

/// A stream of one of `stream_select()`'s arrays.
struct SelectedStream {
    entry_key: ArrayKey,
    entry_value: PhpValue,
    php_stream: Rc<PhpStream>,
    file_descriptor: Option<i32>,
}

/// `stream_set_blocking($stream, bool $enable): bool`
pub fn run_stream_set_blocking(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let is_blocking = native_context.read_bool_argument(1);
    Ok(PhpValue::Bool(
        php_stream.set_blocking(native_context, is_blocking),
    ))
}

/// `stream_set_timeout($stream, int $seconds, int $microseconds = 0): bool`:
/// only sockets have a read timeout.
pub fn run_stream_set_timeout(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let timeout_seconds = native_context.read_int_argument(1);
    let timeout_microseconds = if native_context.get_argument_count() > 2 {
        native_context.read_int_argument(2)
    } else {
        0
    };
    let (timeout_seconds, timeout_microseconds) = (
        timeout_seconds.saturating_add(timeout_microseconds / 1_000_000),
        timeout_microseconds % 1_000_000,
    );
    Ok(PhpValue::Bool(
        php_stream
            .set_user_timeout(native_context, timeout_seconds, timeout_microseconds)
            .unwrap_or(false),
    ))
}

/// `stream_set_write_buffer($stream, int $size): int`: nphp's writes
/// aren't buffered, so nothing changes (php-src's plain files answer
/// the same); a user stream's `stream_set_option()` decides.
pub fn run_stream_set_write_buffer(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let buffer_size = native_context.read_int_argument(1);
    let is_set = match php_stream.set_user_buffering(native_context, false, buffer_size) {
        Some(is_set) => is_set,
        None => php_stream.describe_meta_data().wrapper_type == Some("plainfile"),
    };
    Ok(PhpValue::Int(if is_set { 0 } else { -1 }))
}

/// `stream_set_read_buffer($stream, int $size): int`
pub fn run_stream_set_read_buffer(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let buffer_size = native_context.read_int_argument(1);
    if let Some(is_set) = php_stream.set_user_buffering(native_context, true, buffer_size) {
        return Ok(PhpValue::Int(if is_set { 0 } else { -1 }));
    }
    php_stream.set_read_buffering(buffer_size != 0);
    Ok(PhpValue::Int(0))
}

/// `stream_wrapper_register(string $protocol, string $class, int $flags = 0): bool`
/// (and `stream_register_wrapper()`)
pub fn run_stream_wrapper_register(native_context: &mut dyn NativeContext) -> NativeResult {
    let protocol_name = native_context.read_string_argument(0);
    let class_text = native_context.read_string_argument(1);
    let Some(class_name) =
        native_context.find_class_name(&class_text.convert_to_lossy_text(), true)
    else {
        return Err(native_context.create_argument_error(
            "TypeError",
            2,
            "class",
            &format!(
                "must be a valid class name, {} given",
                class_text.convert_to_lossy_text()
            ),
        ));
    };
    let wrapper_flags = native_context.read_int_argument(2);
    Ok(PhpValue::Bool(php_stream::register_user_wrapper(
        native_context,
        protocol_name.get_byte_slice(),
        class_name,
        wrapper_flags & 1 != 0,
    )))
}

/// `stream_wrapper_unregister(string $protocol): bool`
pub fn run_stream_wrapper_unregister(native_context: &mut dyn NativeContext) -> NativeResult {
    let protocol_name = native_context.read_string_argument(0);
    Ok(PhpValue::Bool(php_stream::unregister_wrapper(
        native_context,
        protocol_name.get_byte_slice(),
    )))
}

/// `stream_wrapper_restore(string $protocol): bool`
pub fn run_stream_wrapper_restore(native_context: &mut dyn NativeContext) -> NativeResult {
    let protocol_name = native_context.read_string_argument(0);
    Ok(PhpValue::Bool(php_stream::restore_wrapper(
        native_context,
        protocol_name.get_byte_slice(),
    )))
}

/// `stream_set_chunk_size($stream, int $size): int`
pub fn run_stream_set_chunk_size(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let chunk_size = native_context.read_int_argument(1);
    if chunk_size <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "size",
            "must be greater than 0",
        ));
    }
    if chunk_size > i64::from(i32::MAX) {
        return Err(native_context.create_argument_error("ValueError", 2, "size", "is too large"));
    }
    Ok(PhpValue::Int(
        php_stream.set_chunk_size(chunk_size as usize) as i64,
    ))
}

/// `stream_is_local($stream): bool`
pub fn run_stream_is_local(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_value = native_context.read_argument(0).resolve_reference();
    if let PhpValue::Resource(_) = argument_value {
        let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
        return Ok(PhpValue::Bool(php_stream.is_local_stream()));
    }
    let path_text = native_context.convert_to_string(&argument_value)?;
    let path_bytes = path_text.get_byte_slice();
    let scheme_length = path_bytes
        .iter()
        .take_while(|byte_value| {
            byte_value.is_ascii_alphanumeric() || matches!(byte_value, b'+' | b'-' | b'.')
        })
        .count();
    let has_scheme = scheme_length > 1
        && path_bytes.get(scheme_length) == Some(&b':')
        && path_bytes[scheme_length + 1..].starts_with(b"//");
    // Only the network wrappers (which nphp doesn't have) are remote.
    let is_remote = has_scheme
        && matches!(
            path_bytes[..scheme_length].to_ascii_lowercase().as_slice(),
            b"http" | b"https" | b"ftp" | b"ftps"
        );
    Ok(PhpValue::Bool(!is_remote))
}

/// `stream_isatty($stream): bool`
pub fn run_stream_isatty(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(PhpValue::Bool(php_stream.is_terminal_stream()))
}

/// `stream_supports_lock($stream): bool`
pub fn run_stream_supports_lock(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    Ok(PhpValue::Bool(php_stream.can_lock(native_context)))
}

/// `stream_get_wrappers(): array`
pub fn run_stream_get_wrappers(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(
        php_stream::collect_wrapper_names(native_context)
            .iter()
            .map(|wrapper_name| make_string_value(wrapper_name))
            .collect(),
    )))
}

/// `stream_resolve_include_path(string $filename): string|false`
pub fn run_stream_resolve_include_path(native_context: &mut dyn NativeContext) -> NativeResult {
    check_path_argument(native_context, 0, "filename")?;
    let path_text = native_context.read_string_argument(0);
    let path_bytes = path_text.get_byte_slice();
    if path_bytes.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let file_access = native_context.get_file_access();
    let is_explicit = path_bytes.starts_with(b"/")
        || path_bytes.starts_with(b"./")
        || path_bytes.starts_with(b"../");
    let mut candidate_items = Vec::new();
    if !is_explicit && let Some(include_path) = native_context.read_ini_value("include_path") {
        for directory_bytes in include_path
            .get_byte_slice()
            .split(|byte_value| *byte_value == b':')
            .filter(|directory_bytes| !directory_bytes.is_empty())
        {
            let mut candidate_bytes = directory_bytes.to_vec();
            candidate_bytes.push(b'/');
            candidate_bytes.extend_from_slice(path_bytes);
            candidate_items.push(candidate_bytes);
        }
    }
    candidate_items.push(path_bytes.to_vec());
    for candidate_bytes in candidate_items {
        if let Ok(full_path) =
            file_access.canonicalize_path(&php_stream::make_os_path(&candidate_bytes))
        {
            return Ok(make_string_value(&php_stream::convert_path_to_bytes(
                &full_path,
            )));
        }
    }
    Ok(PhpValue::Bool(false))
}

/// `stream_context_create(?array $options = null, ?array $params = null)`
pub fn run_stream_context_create(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_context = Rc::new(StreamContext::default());
    let option_value = read_optional_argument(native_context, 0);
    let parameter_value = read_optional_argument(native_context, 1);
    if let PhpValue::Array(option_array) = &option_value {
        apply_context_options(native_context, &stream_context, option_array)?;
    }
    if let PhpValue::Array(parameter_array) = &parameter_value {
        apply_context_params(native_context, &stream_context, parameter_array)?;
    }
    Ok(PhpValue::Resource(ResourceHandle::create_resource(
        CONTEXT_RESOURCE_TYPE,
        stream_context,
    )))
}

/// `stream_context_get_options($stream_or_context): array`
pub fn run_stream_context_get_options(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_context = read_context_or_stream(native_context, 0)?;
    Ok(PhpValue::Array(
        stream_context.option_array.borrow().clone(),
    ))
}

/// `stream_context_set_option($context, array|string $wrapper_or_options, ?string $option_name = null, mixed $value = null): true`
pub fn run_stream_context_set_option(native_context: &mut dyn NativeContext) -> NativeResult {
    if native_context.get_argument_count() == 2 {
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Deprecated,
            "Calling stream_context_set_option() with 2 arguments is deprecated, use stream_context_set_options() instead".to_string(),
        );
    }
    let stream_context = read_context_or_stream(native_context, 0)?;
    let wrapper_value = native_context.read_argument(1).resolve_reference();
    let option_name = read_optional_argument(native_context, 2);
    let has_value = native_context.get_argument_count() > 3;
    if let PhpValue::Array(option_array) = &wrapper_value {
        if !matches!(option_name, PhpValue::Null) {
            return Err(native_context.create_argument_error(
                "ValueError",
                3,
                "option_name",
                "must be null when argument #2 ($wrapper_or_options) is an array",
            ));
        }
        if has_value {
            return Err(native_context.create_argument_error(
                "ValueError",
                4,
                "value",
                "cannot be provided when argument #2 ($wrapper_or_options) is an array",
            ));
        }
        apply_context_options(native_context, &stream_context, option_array)?;
        return Ok(PhpValue::Bool(true));
    }
    let wrapper_name = native_context.convert_to_string(&wrapper_value)?;
    if matches!(option_name, PhpValue::Null) {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "option_name",
            "cannot be null when argument #2 ($wrapper_or_options) is a string",
        ));
    }
    if !has_value {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "value",
            "must be provided when argument #2 ($wrapper_or_options) is a string",
        ));
    }
    let option_name = native_context.convert_to_string(&option_name)?;
    let option_value = native_context.read_argument(3).resolve_reference();
    set_context_option(&stream_context, wrapper_name, option_name, option_value);
    Ok(PhpValue::Bool(true))
}

/// `stream_context_set_options($context, array $options): true`
pub fn run_stream_context_set_options(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_context = read_context_or_stream(native_context, 0)?;
    let option_array = native_context.read_array_argument(1);
    apply_context_options(native_context, &stream_context, &option_array)?;
    Ok(PhpValue::Bool(true))
}

/// `stream_context_get_params($context): array`
pub fn run_stream_context_get_params(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_context = read_context_or_stream(native_context, 0)?;
    let mut parameter_array = PhpArray::create_empty();
    if let Some(notification_value) = stream_context.notification_value.borrow().clone() {
        parameter_array.set_value(
            ArrayKey::String(PhpString::from("notification")),
            notification_value,
        );
    }
    parameter_array.set_value(
        ArrayKey::String(PhpString::from("options")),
        PhpValue::Array(stream_context.option_array.borrow().clone()),
    );
    Ok(PhpValue::Array(parameter_array))
}

/// `stream_context_set_params($context, array $params): true`
pub fn run_stream_context_set_params(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_context = read_context_or_stream(native_context, 0)?;
    let parameter_array = native_context.read_array_argument(1);
    apply_context_params(native_context, &stream_context, &parameter_array)?;
    Ok(PhpValue::Bool(true))
}

/// `stream_context_get_default(?array $options = null)`
pub fn run_stream_context_get_default(native_context: &mut dyn NativeContext) -> NativeResult {
    let resource_handle = php_stream::ensure_default_context(native_context);
    if let PhpValue::Array(option_array) = read_optional_argument(native_context, 0)
        && let Some(stream_context) = resource_handle.get_payload::<StreamContext>()
    {
        apply_context_options(native_context, &stream_context, &option_array)?;
    }
    Ok(PhpValue::Resource(resource_handle))
}

/// `stream_context_set_default(array $options)`
pub fn run_stream_context_set_default(native_context: &mut dyn NativeContext) -> NativeResult {
    let resource_handle = php_stream::ensure_default_context(native_context);
    let option_array = native_context.read_array_argument(0);
    if let Some(stream_context) = resource_handle.get_payload::<StreamContext>() {
        apply_context_options(native_context, &stream_context, &option_array)?;
    }
    Ok(PhpValue::Resource(resource_handle))
}

/// `opendir(string $directory, $context = null)`
pub fn run_opendir(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match open_directory_argument(native_context)? {
        Some(resource_handle) => PhpValue::Resource(resource_handle),
        None => PhpValue::Bool(false),
    })
}

/// `dir(string $directory, $context = null): Directory|false`
pub fn run_dir(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let Some(resource_handle) = open_directory_argument(native_context)? else {
        return Ok(PhpValue::Bool(false));
    };
    let directory_object = native_context.create_bare_object("Directory")?;
    let engine_inspector = native_context.get_engine_inspector();
    engine_inspector.write_scoped_property(
        &directory_object,
        b"Directory",
        b"path",
        PhpValue::String(path_text),
        false,
    )?;
    engine_inspector.write_scoped_property(
        &directory_object,
        b"Directory",
        b"handle",
        PhpValue::Resource(resource_handle),
        false,
    )?;
    Ok(PhpValue::Object(directory_object))
}

/// `readdir($dir_handle = null): string|false`
pub fn run_readdir(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = read_directory_argument(native_context)?;
    Ok(match php_stream.read_directory_entry(native_context) {
        Some(entry_name) => make_string_value(&entry_name),
        None => PhpValue::Bool(false),
    })
}

/// `rewinddir($dir_handle = null): void`
pub fn run_rewinddir(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = read_directory_argument(native_context)?;
    php_stream.rewind_directory(native_context);
    Ok(PhpValue::Null)
}

/// `closedir($dir_handle = null): void`
pub fn run_closedir(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, _) = read_directory_argument(native_context)?;
    close_directory_resource(native_context, &resource_handle);
    Ok(PhpValue::Null)
}

/// `Directory::read(): string|false`
pub fn run_directory_read(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = read_directory_handle(native_context)?;
    Ok(match php_stream.read_directory_entry(native_context) {
        Some(entry_name) => make_string_value(&entry_name),
        None => PhpValue::Bool(false),
    })
}

/// `Directory::rewind(): void`
pub fn run_directory_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = read_directory_handle(native_context)?;
    php_stream.rewind_directory(native_context);
    Ok(PhpValue::Null)
}

/// `Directory::close(): void`
pub fn run_directory_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, _) = read_directory_handle(native_context)?;
    close_directory_resource(native_context, &resource_handle);
    Ok(PhpValue::Null)
}

/// `is_resource(mixed $value): bool`: false for a closed one.
pub fn run_is_resource(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(matches!(
        native_context.read_argument(0).resolve_reference(),
        PhpValue::Resource(resource_handle) if !resource_handle.is_closed()
    )))
}

/// A CSV control character argument (`$separator`, `$enclosure`): one
/// byte, `default_byte` when it isn't passed.
fn read_csv_character(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
    default_byte: u8,
) -> Result<u8, NativeError> {
    if native_context.get_argument_count() <= parameter_index {
        return Ok(default_byte);
    }
    crate::binary_function::read_single_character(native_context, parameter_index, parameter_name)
}

/// The open-for-reading checks of a path argument: a `ValueError` for a
/// NUL byte (php-src's `Z_PARAM_PATH`).
fn check_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<(), NativeError> {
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

fn read_optional_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> PhpValue {
    if native_context.get_argument_count() > parameter_index {
        native_context
            .read_argument(parameter_index)
            .resolve_reference()
    } else {
        PhpValue::Null
    }
}

fn sync_stream_argument(
    native_context: &mut dyn NativeContext,
    is_data_only: bool,
) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    match php_stream.sync_stream(native_context, is_data_only) {
        Some(is_synced) => Ok(PhpValue::Bool(is_synced)),
        None => {
            native_context.report_warning("Can't fsync this stream!");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `fclose()`: the resource stays, closed.
fn close_stream_resource(native_context: &mut dyn NativeContext, resource_handle: &ResourceHandle) {
    if let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) {
        php_stream.close_stream(native_context);
    }
    resource_handle.close_resource();
    let stream_registry = native_context
        .get_extension_state()
        .get_state::<StreamRegistry>();
    if stream_registry
        .default_directory
        .as_ref()
        .is_some_and(|default_directory| default_directory.is_same_resource(resource_handle))
    {
        stream_registry.default_directory = None;
    }
}

fn close_directory_resource(
    native_context: &mut dyn NativeContext,
    resource_handle: &ResourceHandle,
) {
    close_stream_resource(native_context, resource_handle);
}

/// `opendir()` and `dir()`: the directory, now the default one.
fn open_directory_argument(
    native_context: &mut dyn NativeContext,
) -> Result<Option<ResourceHandle>, NativeError> {
    check_path_argument(native_context, 0, "directory")?;
    let path_text = native_context.read_string_argument(0);
    let stream_context = php_stream::read_context_argument(native_context, 1, true)?;
    let Some(resource_handle) = php_stream::open_directory_stream(
        native_context,
        path_text.get_byte_slice(),
        stream_context,
    ) else {
        return Ok(None);
    };
    native_context
        .get_extension_state()
        .get_state::<StreamRegistry>()
        .default_directory = Some(resource_handle.clone());
    Ok(Some(resource_handle))
}

/// The directory handle of `readdir()`, `rewinddir()` and `closedir()`:
/// the last one opened when none is given (deprecated).
fn read_directory_argument(
    native_context: &mut dyn NativeContext,
) -> Result<(ResourceHandle, Rc<PhpStream>), NativeError> {
    let argument_value = read_optional_argument(native_context, 0);
    let (resource_handle, php_stream) = if matches!(argument_value, PhpValue::Null) {
        native_context.report_deprecation(
            "Passing null is deprecated, instead the last opened directory stream should be provided",
        );
        let default_directory = native_context
            .get_extension_state()
            .get_state::<StreamRegistry>()
            .default_directory
            .clone();
        let Some(resource_handle) = default_directory else {
            return Err(NativeError::create_type_error("No resource supplied"));
        };
        let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) else {
            return Err(NativeError::create_type_error("No resource supplied"));
        };
        (resource_handle, php_stream)
    } else {
        php_stream::read_stream_argument(native_context, 0, "dir_handle")?
    };
    if !php_stream.is_directory_stream() {
        return Err(native_context.create_argument_error(
            "TypeError",
            1,
            "dir_handle",
            "must be a valid Directory resource",
        ));
    }
    Ok((resource_handle, php_stream))
}

/// The handle of a `Directory` object.
fn read_directory_handle(
    native_context: &mut dyn NativeContext,
) -> Result<(ResourceHandle, Rc<PhpStream>), NativeError> {
    let this_object = native_context
        .get_this_object()
        .ok_or_else(|| NativeError::create_throw("Error", "Directory method called statically"))?;
    let handle_value = native_context
        .get_engine_inspector()
        .read_scoped_property(&this_object, b"Directory", b"handle", false)?
        .resolve_reference();
    let PhpValue::Resource(resource_handle) = handle_value else {
        return Err(NativeError::create_throw(
            "Error",
            "Internal directory stream has been altered",
        ));
    };
    let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) else {
        let method_name = native_context.get_function_name();
        return Err(NativeError::create_type_error(format!(
            "{method_name}(): cannot use Directory resource after it has been closed"
        )));
    };
    if !php_stream.is_directory_stream() {
        return Err(NativeError::create_throw(
            "Error",
            "Internal directory stream has been altered",
        ));
    }
    Ok((resource_handle, php_stream))
}

/// The context of `stream_context_*()`'s first argument: a context, or a
/// stream's context (php-src's `decode_context_param()`).
fn read_context_or_stream(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Rc<StreamContext>, NativeError> {
    let argument_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    let PhpValue::Resource(resource_handle) = &argument_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            parameter_index,
            "context",
            &argument_value,
        ));
    };
    if let Some(stream_context) = resource_handle.get_payload::<StreamContext>() {
        return Ok(stream_context);
    }
    if let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) {
        let context_handle = match php_stream.get_context() {
            Some(context_handle) => context_handle,
            None => {
                let context_handle = ResourceHandle::create_resource(
                    CONTEXT_RESOURCE_TYPE,
                    Rc::new(StreamContext::default()),
                );
                php_stream.set_context(context_handle.clone());
                context_handle
            }
        };
        if let Some(stream_context) = context_handle.get_payload::<StreamContext>() {
            return Ok(stream_context);
        }
    }
    Err(native_context.create_argument_error(
        "TypeError",
        parameter_index + 1,
        "context",
        "must be a valid stream/context",
    ))
}

/// php-src's `parse_context_options()`.
fn apply_context_options(
    _native_context: &mut dyn NativeContext,
    stream_context: &StreamContext,
    option_array: &PhpArray,
) -> Result<(), NativeError> {
    for (wrapper_key, wrapper_value) in option_array.iterate_entry_items() {
        let wrapper_value = wrapper_value.resolve_reference();
        let (ArrayKey::String(wrapper_name), PhpValue::Array(wrapper_options)) =
            (&wrapper_key, &wrapper_value)
        else {
            return Err(NativeError::create_value_error(
                "Options should have the form [\"wrappername\"][\"optionname\"] = $value",
            ));
        };
        for (option_key, option_value) in wrapper_options.iterate_entry_items() {
            if let ArrayKey::String(option_name) = option_key {
                set_context_option(
                    stream_context,
                    wrapper_name.clone(),
                    option_name,
                    option_value.resolve_reference(),
                );
            }
        }
    }
    Ok(())
}

/// php-src's `parse_context_params()`.
fn apply_context_params(
    native_context: &mut dyn NativeContext,
    stream_context: &StreamContext,
    parameter_array: &PhpArray,
) -> Result<(), NativeError> {
    if let Some(notification_value) =
        parameter_array.get_value(&ArrayKey::String(PhpString::from("notification")))
    {
        let notification_value = notification_value.resolve_reference();
        if !native_context.check_callable(&notification_value) {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "context",
                "must be an array with valid callbacks as values, no array or string given",
            ));
        }
        *stream_context.notification_value.borrow_mut() = Some(notification_value);
    }
    if let Some(option_value) =
        parameter_array.get_value(&ArrayKey::String(PhpString::from("options")))
    {
        let PhpValue::Array(option_array) = option_value.resolve_reference() else {
            return Err(NativeError::create_type_error(
                "Invalid stream/context parameter",
            ));
        };
        apply_context_options(native_context, stream_context, &option_array)?;
    }
    Ok(())
}

/// php-src's `php_stream_context_set_option()`.
fn set_context_option(
    stream_context: &StreamContext,
    wrapper_name: PhpString,
    option_name: PhpString,
    option_value: PhpValue,
) {
    let mut option_array = stream_context.option_array.borrow_mut();
    let wrapper_key = ArrayKey::String(wrapper_name);
    let mut wrapper_options = match option_array.get_value(&wrapper_key) {
        Some(PhpValue::Array(wrapper_options)) => wrapper_options.clone(),
        _ => PhpArray::create_empty(),
    };
    wrapper_options.set_value(ArrayKey::String(option_name), option_value);
    option_array.set_value(wrapper_key, PhpValue::Array(wrapper_options));
}
