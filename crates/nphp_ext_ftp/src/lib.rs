//! PHP's `ftp` extension, ported from php-src's `ext/ftp` (PHP 8.5.13):
//! the `ftp_*()` functions and the final class `FTP\Connection`.
//!
//! `php_ftp.c`'s functions are the handlers here, with its argument
//! checks, `ValueError`s and warnings (most print the server's last reply,
//! php-src's `ftp->inbuf`); `ftp.c` is [`ftp_session`], the connection
//! itself, and its sockets and TLS are [`ftp_socket`]. `ftp_ssl_connect()`
//! is explicit FTPS on the bundled libssl, as php-src's is on OpenSSL.
//!
//! Local files are opened through nphp's streams (`php_stream_open_wrapper()`
//! in php-src), so they use up resource ids as PHP's do; the FTP
//! connection's own sockets don't.

mod ftp_session;
mod ftp_socket;

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::php_stream::{self, PhpStream, SEEK_END, SEEK_SET, StreamOpenFlag};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, ObjectPayload, PhpArray, PhpString, PhpValue, ResourceHandle,
    make_string_value,
};

use crate::ftp_session::{
    ASCII_TYPE, FtpSession, IMAGE_TYPE, IN_USE_MESSAGE, TRANSFER_FAILED, TRANSFER_FINISHED,
    TRANSFER_MORE_DATA, TransferStream,
};

/// The `ftp` extension.
pub static FTP_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "ftp",
    extension_version: "8.5.13",
    stub_source: include_str!("ftp.stub.php"),
    function_items: FTP_FUNCTION_ITEMS,
    method_items: &[],
    class_items: FTP_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// php-src's `FTP_DEFAULT_TIMEOUT`.
const DEFAULT_TIMEOUT_SECONDS: i64 = 90;
/// php-src's `PHP_FTP_TIMEOUT_SEC_MAX`: `PHP_TIMEOUT_ULL_MAX` microseconds
/// in seconds.
const MAX_TIMEOUT_SECONDS: u64 = (u64::MAX as f64 / 1_000_000.0) as u64;
/// php-src's `PHP_FTP_AUTORESUME`.
const AUTORESUME_POSITION: i64 = -1;
/// php-src's `PHP_FTP_OPT_TIMEOUT_SEC`, `PHP_FTP_OPT_AUTOSEEK` and
/// `PHP_FTP_OPT_USEPASVADDRESS`.
const TIMEOUT_OPTION: i64 = 0;
const AUTOSEEK_OPTION: i64 = 1;
const PASSIVE_ADDRESS_OPTION: i64 = 2;
const CLASS_NAME: &str = "FTP\\Connection";
const OPTION_ERROR_TEXT: &str =
    "must be one of FTP_TIMEOUT_SEC, FTP_AUTOSEEK, or FTP_USEPASVADDRESS";

const FTP_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: CLASS_NAME,
    create_payload: Some(create_closed_payload),
}];

const FTP_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("ftp_connect", run_ftp_connect),
    ("ftp_ssl_connect", run_ftp_ssl_connect),
    ("ftp_login", run_ftp_login),
    ("ftp_pwd", run_ftp_pwd),
    ("ftp_cdup", run_ftp_cdup),
    ("ftp_chdir", run_ftp_chdir),
    ("ftp_exec", run_ftp_exec),
    ("ftp_raw", run_ftp_raw),
    ("ftp_mkdir", run_ftp_mkdir),
    ("ftp_rmdir", run_ftp_rmdir),
    ("ftp_chmod", run_ftp_chmod),
    ("ftp_alloc", run_ftp_alloc),
    ("ftp_nlist", run_ftp_nlist),
    ("ftp_rawlist", run_ftp_rawlist),
    ("ftp_mlsd", run_ftp_mlsd),
    ("ftp_systype", run_ftp_systype),
    ("ftp_fget", run_ftp_fget),
    ("ftp_nb_fget", run_ftp_nb_fget),
    ("ftp_pasv", run_ftp_pasv),
    ("ftp_get", run_ftp_get),
    ("ftp_nb_get", run_ftp_nb_get),
    ("ftp_nb_continue", run_ftp_nb_continue),
    ("ftp_fput", run_ftp_fput),
    ("ftp_nb_fput", run_ftp_nb_fput),
    ("ftp_put", run_ftp_put),
    ("ftp_append", run_ftp_append),
    ("ftp_nb_put", run_ftp_nb_put),
    ("ftp_size", run_ftp_size),
    ("ftp_mdtm", run_ftp_mdtm),
    ("ftp_rename", run_ftp_rename),
    ("ftp_delete", run_ftp_delete),
    ("ftp_site", run_ftp_site),
    ("ftp_close", run_ftp_close),
    ("ftp_quit", run_ftp_close),
    ("ftp_set_option", run_ftp_set_option),
    ("ftp_get_option", run_ftp_get_option),
];

/// The data of an `FTP\Connection` (php-src's `php_ftp_object`): its
/// connection, `None` once closed.
struct ConnectionPayload {
    ftp_session: RefCell<Option<Rc<FtpSession>>>,
}

impl ObjectPayload for ConnectionPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some(
            "Cannot directly construct FTP\\Connection, use ftp_connect() or ftp_ssl_connect() instead"
                .to_string(),
        )
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

impl Drop for ConnectionPayload {
    /// php-src's `ftp_object_destroy()`: `ftp_close()`, without `QUIT`,
    /// once code can run again.
    fn drop(&mut self) {
        if let Some(ftp_session) = self.ftp_session.get_mut().take() {
            php_stream::defer_release_task(Box::new(move |native_context| {
                ftp_session.close_session(native_context);
            }));
        }
    }
}

fn create_closed_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(ConnectionPayload {
        ftp_session: RefCell::new(None),
    })
}

/// The connection payload of argument 0.
fn find_connection_payload(
    native_context: &mut dyn NativeContext,
) -> Option<Rc<dyn ObjectPayload>> {
    let PhpValue::Object(connection_object) = native_context.read_argument(0).resolve_reference()
    else {
        return None;
    };
    connection_object.get_native_payload()
}

/// php-src's `GET_FTPBUF()`: the open connection of argument 0.
fn read_session(native_context: &mut dyn NativeContext) -> Result<Rc<FtpSession>, NativeError> {
    let object_payload = find_connection_payload(native_context);
    object_payload
        .as_ref()
        .and_then(|object_payload| object_payload.as_any().downcast_ref::<ConnectionPayload>())
        .and_then(|connection_payload| connection_payload.ftp_session.borrow().clone())
        .ok_or_else(|| NativeError::create_value_error("FTP\\Connection is already closed"))
}

/// A `p` (path) argument: a `ValueError` when it holds a NUL byte.
fn read_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<Vec<u8>, NativeError> {
    let path_value = native_context.read_string_argument(parameter_index);
    if path_value.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(path_value.get_byte_slice().to_vec())
}

fn read_bytes_argument(native_context: &mut dyn NativeContext, parameter_index: usize) -> Vec<u8> {
    native_context
        .read_string_argument(parameter_index)
        .get_byte_slice()
        .to_vec()
}

/// php-src's `XTYPE()`: the transfer mode of argument 4.
fn read_mode_argument(native_context: &mut dyn NativeContext) -> Result<i64, NativeError> {
    let transfer_mode = native_context.read_int_argument(3);
    if transfer_mode != ASCII_TYPE && transfer_mode != IMAGE_TYPE {
        return Err(native_context.create_argument_error(
            "ValueError",
            4,
            "mode",
            "must be either FTP_ASCII or FTP_BINARY",
        ));
    }
    Ok(transfer_mode)
}

/// The checks of `ftp_connect()`'s `$timeout`.
fn check_connect_timeout(
    native_context: &mut dyn NativeContext,
    timeout_seconds: i64,
) -> Result<(), NativeError> {
    if timeout_seconds <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "timeout",
            "must be greater than 0",
        ));
    }
    if timeout_seconds as u64 >= MAX_TIMEOUT_SECONDS {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "timeout",
            &format!("must be less than {MAX_TIMEOUT_SECONDS}"),
        ));
    }
    Ok(())
}

/// `ftp_connect()` and `ftp_ssl_connect()`.
fn connect_server(native_context: &mut dyn NativeContext, uses_ssl: bool) -> NativeResult {
    let host_bytes = read_bytes_argument(native_context, 0);
    let port_value = native_context.read_int_argument(1);
    let timeout_seconds = if native_context.is_argument_passed(2) {
        native_context.read_int_argument(2)
    } else {
        DEFAULT_TIMEOUT_SECONDS
    };
    check_connect_timeout(native_context, timeout_seconds)?;
    // php-src passes the port as a `short`, then 21 for 0.
    let short_port = port_value as i16;
    let port_number = if short_port != 0 {
        short_port as u16
    } else {
        21
    };
    let Some(ftp_session) =
        FtpSession::open_session(native_context, &host_bytes, port_number, timeout_seconds)
    else {
        return Ok(PhpValue::Bool(false));
    };
    ftp_session.set_ssl_use(uses_ssl);
    let connection_object = native_context.create_bare_object(CLASS_NAME)?;
    connection_object.set_native_payload(Rc::new(ConnectionPayload {
        ftp_session: RefCell::new(Some(ftp_session)),
    }));
    Ok(PhpValue::Object(connection_object))
}

/// `ftp_connect(string $hostname, int $port = 21, int $timeout = 90): FTP\Connection|false`
fn run_ftp_connect(native_context: &mut dyn NativeContext) -> NativeResult {
    connect_server(native_context, false)
}

/// `ftp_ssl_connect(string $hostname, int $port = 21, int $timeout = 90): FTP\Connection|false`
fn run_ftp_ssl_connect(native_context: &mut dyn NativeContext) -> NativeResult {
    connect_server(native_context, true)
}

/// The common end of php-src's handlers: true, or the server's last
/// reply as a warning and false.
fn finish_with_reply(
    native_context: &mut dyn NativeContext,
    ftp_session: &FtpSession,
    is_done: bool,
) -> NativeResult {
    if !is_done {
        ftp_session.report_reply_warning(native_context);
    }
    Ok(PhpValue::Bool(is_done))
}

/// `ftp_login(FTP\Connection $ftp, string $username, string $password): bool`
fn run_ftp_login(native_context: &mut dyn NativeContext) -> NativeResult {
    let user_name = read_bytes_argument(native_context, 1);
    let password_bytes = read_bytes_argument(native_context, 2);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.log_in(native_context, &user_name, &password_bytes);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// The string result of `ftp_pwd()`, `ftp_mkdir()` and `ftp_systype()`.
fn finish_with_text(
    native_context: &mut dyn NativeContext,
    ftp_session: &FtpSession,
    result_text: Option<Vec<u8>>,
) -> NativeResult {
    match result_text {
        Some(result_text) => Ok(make_string_value(&result_text)),
        None => {
            ftp_session.report_reply_warning(native_context);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `ftp_pwd(FTP\Connection $ftp): string|false`
fn run_ftp_pwd(native_context: &mut dyn NativeContext) -> NativeResult {
    let ftp_session = read_session(native_context)?;
    let working_directory = ftp_session.find_working_directory(native_context);
    finish_with_text(native_context, &ftp_session, working_directory)
}

/// `ftp_cdup(FTP\Connection $ftp): bool`
fn run_ftp_cdup(native_context: &mut dyn NativeContext) -> NativeResult {
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.change_to_parent(native_context);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_chdir(FTP\Connection $ftp, string $directory): bool`
fn run_ftp_chdir(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.change_directory(native_context, &directory_bytes);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_exec(FTP\Connection $ftp, string $command): bool`
fn run_ftp_exec(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.run_site_exec(native_context, &command_bytes);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// A list of strings.
fn make_string_list(line_items: Vec<Vec<u8>>) -> PhpValue {
    PhpValue::Array(PhpArray::create_list(
        line_items
            .iter()
            .map(|line_item| make_string_value(line_item))
            .collect(),
    ))
}

/// `ftp_raw(FTP\Connection $ftp, string $command): ?array`
fn run_ftp_raw(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    Ok(
        match ftp_session.run_raw_command(native_context, &command_bytes) {
            Some(line_items) => make_string_list(line_items),
            None => PhpValue::Null,
        },
    )
}

/// `ftp_mkdir(FTP\Connection $ftp, string $directory): string|false`
fn run_ftp_mkdir(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let made_directory = ftp_session.make_directory(native_context, &directory_bytes);
    finish_with_text(native_context, &ftp_session, made_directory)
}

/// `ftp_rmdir(FTP\Connection $ftp, string $directory): bool`
fn run_ftp_rmdir(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.remove_directory(native_context, &directory_bytes);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_chmod(FTP\Connection $ftp, int $permissions, string $filename): int|false`
fn run_ftp_chmod(native_context: &mut dyn NativeContext) -> NativeResult {
    let permission_mode = native_context.read_int_argument(1);
    let file_name = read_path_argument(native_context, 2, "filename")?;
    let ftp_session = read_session(native_context)?;
    if !ftp_session.change_mode(native_context, permission_mode as i32, &file_name) {
        ftp_session.report_reply_warning(native_context);
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Int(permission_mode))
}

/// `ftp_alloc(FTP\Connection $ftp, int $size, &$response = null): bool`
fn run_ftp_alloc(native_context: &mut dyn NativeContext) -> NativeResult {
    let allocated_size = native_context.read_int_argument(1);
    let ftp_session = read_session(native_context)?;
    let (is_done, reply_text) = ftp_session.allocate_space(native_context, allocated_size);
    if let Some(reply_text) = reply_text
        && native_context.is_argument_passed(2)
    {
        native_context.write_reference_argument(2, make_string_value(&reply_text));
    }
    Ok(PhpValue::Bool(is_done))
}

/// A listing's lines as an array, false when it failed.
fn finish_with_listing(line_items: Option<Vec<Vec<u8>>>) -> NativeResult {
    Ok(match line_items {
        Some(line_items) => make_string_list(line_items),
        None => PhpValue::Bool(false),
    })
}

/// `ftp_nlist(FTP\Connection $ftp, string $directory): array|false`
fn run_ftp_nlist(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_bytes = read_path_argument(native_context, 1, "directory")?;
    let ftp_session = read_session(native_context)?;
    finish_with_listing(ftp_session.collect_listing(native_context, b"NLST", &directory_bytes))
}

/// `ftp_rawlist(FTP\Connection $ftp, string $directory, bool $recursive = false): array|false`
fn run_ftp_rawlist(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_bytes = read_bytes_argument(native_context, 1);
    let is_recursive = native_context.read_bool_argument(2);
    let ftp_session = read_session(native_context)?;
    let command_bytes: &[u8] = if is_recursive { b"LIST -R" } else { b"LIST" };
    finish_with_listing(ftp_session.collect_listing(
        native_context,
        command_bytes,
        &directory_bytes,
    ))
}

/// `ftp_mlsd(FTP\Connection $ftp, string $directory): array|false`
fn run_ftp_mlsd(native_context: &mut dyn NativeContext) -> NativeResult {
    let directory_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let Some(line_items) = ftp_session.collect_listing(native_context, b"MLSD", &directory_bytes)
    else {
        return Ok(PhpValue::Bool(false));
    };
    let mut entry_items = Vec::new();
    for line_item in line_items {
        if let Some(fact_map) = parse_mlsd_line(native_context, &line_item) {
            entry_items.push(PhpValue::Array(fact_map));
        }
    }
    Ok(PhpValue::Array(PhpArray::create_list(entry_items)))
}

/// php-src's `ftp_mlsd_parse_line()`: `name` (after the first space),
/// then each `fact=value;` before it; `None` after a warning when the
/// line is malformed.
fn parse_mlsd_line(native_context: &mut dyn NativeContext, line_bytes: &[u8]) -> Option<PhpArray> {
    let Some(space_index) = line_bytes.iter().position(|line_byte| *line_byte == b' ') else {
        native_context.report_warning("Missing pathname in MLSD response");
        return None;
    };
    let mut fact_map = PhpArray::create_empty();
    fact_map.set_value(
        ArrayKey::String(PhpString::from("name")),
        make_string_value(&line_bytes[space_index + 1..]),
    );
    let mut fact_start = 0;
    while fact_start < space_index {
        let fact_bytes = &line_bytes[fact_start..space_index];
        let Some(semicolon_offset) = fact_bytes.iter().position(|fact_byte| *fact_byte == b';')
        else {
            native_context.report_warning("Malformed fact in MLSD response");
            return None;
        };
        let Some(equals_offset) = fact_bytes[..semicolon_offset]
            .iter()
            .position(|fact_byte| *fact_byte == b'=')
        else {
            native_context.report_warning("Malformed fact in MLSD response");
            return None;
        };
        fact_map.set_value(
            ArrayKey::String(PhpString::from(&fact_bytes[..equals_offset])),
            make_string_value(&fact_bytes[equals_offset + 1..semicolon_offset]),
        );
        fact_start += semicolon_offset + 1;
    }
    Some(fact_map)
}

/// `ftp_systype(FTP\Connection $ftp): string|false`
fn run_ftp_systype(native_context: &mut dyn NativeContext) -> NativeResult {
    let ftp_session = read_session(native_context)?;
    let system_type = ftp_session.find_system_type(native_context);
    finish_with_text(native_context, &ftp_session, system_type)
}

/// The resume handling of `ftp_fget()` and `ftp_nb_fget()`: the position
/// to resume from, after seeking the stream to it.
fn seek_resume_position(
    native_context: &mut dyn NativeContext,
    ftp_session: &FtpSession,
    output_stream: &PhpStream,
    resume_position: i64,
) -> i64 {
    let uses_autoseek = ftp_session.uses_autoseek();
    let mut resume_position = resume_position;
    if !uses_autoseek && resume_position == AUTORESUME_POSITION {
        resume_position = 0;
    }
    if uses_autoseek && resume_position != 0 {
        if resume_position == AUTORESUME_POSITION {
            output_stream.seek_position(native_context, 0, SEEK_END);
            resume_position = output_stream.get_position();
        } else {
            output_stream.seek_position(native_context, resume_position, SEEK_SET);
        }
    }
    resume_position
}

/// The start position of the stores: with autoseek, `FTP_AUTORESUME`
/// asks the server for the remote size, and the stream is moved there.
fn seek_start_position(
    native_context: &mut dyn NativeContext,
    ftp_session: &FtpSession,
    input_stream: &PhpStream,
    remote_path: &[u8],
    start_position: i64,
) -> i64 {
    let uses_autoseek = ftp_session.uses_autoseek();
    let mut start_position = start_position;
    if !uses_autoseek && start_position == AUTORESUME_POSITION {
        start_position = 0;
    }
    if uses_autoseek && start_position != 0 {
        if start_position == AUTORESUME_POSITION {
            start_position = ftp_session
                .find_file_size(native_context, remote_path)
                .max(0);
        }
        if start_position != 0 {
            input_stream.seek_position(native_context, start_position, SEEK_SET);
        }
    }
    start_position
}

/// `ftp_fget(FTP\Connection $ftp, $stream, string $remote_filename, int $mode = FTP_BINARY, int $offset = 0): bool`
fn run_ftp_fget(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, output_stream) = php_stream::read_stream_argument(native_context, 1, "stream")?;
    let remote_path = read_bytes_argument(native_context, 2);
    let resume_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let resume_position = seek_resume_position(
        native_context,
        &ftp_session,
        &output_stream,
        resume_position,
    );
    let is_done = ftp_session.get_file(
        native_context,
        &output_stream,
        &remote_path,
        transfer_type,
        resume_position,
    );
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_nb_fget(FTP\Connection $ftp, $stream, string $remote_filename, int $mode = FTP_BINARY, int $offset = 0): int`
fn run_ftp_nb_fget(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, output_stream) =
        php_stream::read_stream_argument(native_context, 1, "stream")?;
    let remote_path = read_bytes_argument(native_context, 2);
    let resume_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let resume_position = seek_resume_position(
        native_context,
        &ftp_session,
        &output_stream,
        resume_position,
    );
    if ftp_session.is_in_use() {
        native_context.report_warning(IN_USE_MESSAGE);
        return Ok(PhpValue::Bool(false));
    }
    ftp_session.set_transfer_setting(false, false);
    let transfer_result = ftp_session.start_nonblocking_get(
        native_context,
        TransferStream {
            php_stream: output_stream,
            resource_handle: Some(resource_handle),
        },
        &remote_path,
        transfer_type,
        resume_position,
    );
    if transfer_result != TRANSFER_MORE_DATA {
        ftp_session.clear_transfer_stream();
    }
    if transfer_result == TRANSFER_FAILED {
        ftp_session.report_reply_warning(native_context);
    }
    Ok(PhpValue::Int(transfer_result))
}

/// `ftp_pasv(FTP\Connection $ftp, bool $enable): bool`
fn run_ftp_pasv(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_passive = native_context.read_bool_argument(1);
    let ftp_session = read_session(native_context)?;
    Ok(PhpValue::Bool(
        ftp_session.set_passive(native_context, is_passive),
    ))
}

/// Opens a local file (php-src's `php_stream_open_wrapper()` with
/// `REPORT_ERRORS`): the stream's resource, `None` after the warnings, or
/// the `ValueError` of an empty path.
fn open_local_file(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
) -> Result<Option<ResourceHandle>, NativeError> {
    php_stream::open_stream(
        native_context,
        path_bytes,
        mode_bytes,
        StreamOpenFlag {
            report_errors: true,
            ..StreamOpenFlag::default()
        },
        None,
    )
}

/// The local file of `ftp_get()` and `ftp_nb_get()`: opened for update and
/// moved to the resume position when resuming, else truncated; the
/// position to resume from. The `ValueError` an empty path throws is kept
/// pending, before php-src's "Error opening" warning.
fn open_get_output(
    native_context: &mut dyn NativeContext,
    ftp_session: &FtpSession,
    local_path: &[u8],
    transfer_type: i64,
    resume_position: i64,
) -> Result<Option<(ResourceHandle, i64)>, NativeError> {
    let mut resume_position = resume_position;
    if !ftp_session.uses_autoseek() && resume_position == AUTORESUME_POSITION {
        resume_position = 0;
    }
    let is_ascii = transfer_type == ASCII_TYPE;
    let write_mode: &[u8] = if is_ascii { b"wt" } else { b"wb" };
    let open_result = if ftp_session.uses_autoseek() && resume_position != 0 {
        let update_mode: &[u8] = if is_ascii { b"rt+" } else { b"rb+" };
        match open_local_file(native_context, local_path, update_mode) {
            Ok(None) => open_local_file(native_context, local_path, write_mode),
            other_result => other_result,
        }
        .map(|resource_handle| {
            resource_handle.inspect(|resource_handle| {
                if let Some(output_stream) = PhpStream::find_resource_stream(resource_handle) {
                    if resume_position == AUTORESUME_POSITION {
                        output_stream.seek_position(native_context, 0, SEEK_END);
                        resume_position = output_stream.get_position();
                    } else {
                        output_stream.seek_position(native_context, resume_position, SEEK_SET);
                    }
                }
            })
        })
    } else {
        open_local_file(native_context, local_path, write_mode)
    };
    match open_result {
        Ok(Some(resource_handle)) => Ok(Some((resource_handle, resume_position))),
        Ok(None) => {
            report_open_failure(native_context, local_path);
            Ok(None)
        }
        Err(native_error) => {
            // The ValueError is already thrown when php-src warns, so a
            // user error handler isn't called.
            native_context.keep_pending_error(native_error);
            report_open_failure(native_context, local_path);
            Ok(None)
        }
    }
}

/// php-src's "Error opening <file>" warning.
fn report_open_failure(native_context: &mut dyn NativeContext, local_path: &[u8]) {
    native_context.report_warning(&format!(
        "Error opening {}",
        String::from_utf8_lossy(ftp_socket::cut_at_nul(local_path))
    ));
}

/// php-src's `VCWD_UNLINK()` of a local file a failed retrieval made.
fn remove_local_file(native_context: &mut dyn NativeContext, local_path: &[u8]) {
    let file_path = php_stream::make_os_path(ftp_socket::cut_at_nul(local_path));
    let _ = native_context.get_file_access().remove_file(&file_path);
}

/// `ftp_get(FTP\Connection $ftp, string $local_filename, string $remote_filename, int $mode = FTP_BINARY, int $offset = 0): bool`
fn run_ftp_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let local_path = read_path_argument(native_context, 1, "local_filename")?;
    let remote_path = read_path_argument(native_context, 2, "remote_filename")?;
    let resume_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let Some((resource_handle, resume_position)) = open_get_output(
        native_context,
        &ftp_session,
        &local_path,
        transfer_type,
        resume_position,
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let is_done = match PhpStream::find_resource_stream(&resource_handle) {
        Some(output_stream) => ftp_session.get_file(
            native_context,
            &output_stream,
            &remote_path,
            transfer_type,
            resume_position,
        ),
        None => false,
    };
    php_stream::close_stream_resource(native_context, &resource_handle);
    if !is_done {
        remove_local_file(native_context, &local_path);
        ftp_session.report_reply_warning(native_context);
    }
    Ok(PhpValue::Bool(is_done))
}

/// `ftp_nb_get(FTP\Connection $ftp, string $local_filename, string $remote_filename, int $mode = FTP_BINARY, int $offset = 0): int|false`
fn run_ftp_nb_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let local_path = read_bytes_argument(native_context, 1);
    let remote_path = read_bytes_argument(native_context, 2);
    let resume_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    if ftp_session.is_in_use() {
        native_context.report_warning(IN_USE_MESSAGE);
        return Ok(PhpValue::Bool(false));
    }
    let transfer_type = read_mode_argument(native_context)?;
    let local_path = ftp_socket::cut_at_nul(&local_path).to_vec();
    let Some((resource_handle, resume_position)) = open_get_output(
        native_context,
        &ftp_session,
        &local_path,
        transfer_type,
        resume_position,
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_stream) = PhpStream::find_resource_stream(&resource_handle) else {
        return Ok(PhpValue::Bool(false));
    };
    ftp_session.set_transfer_setting(false, true);
    let transfer_result = ftp_session.start_nonblocking_get(
        native_context,
        TransferStream {
            php_stream: output_stream,
            resource_handle: Some(resource_handle.clone()),
        },
        &remote_path,
        transfer_type,
        resume_position,
    );
    if transfer_result == TRANSFER_FAILED {
        ftp_session.clear_transfer_stream();
        php_stream::close_stream_resource(native_context, &resource_handle);
        remove_local_file(native_context, &local_path);
        ftp_session.report_reply_warning(native_context);
        return Ok(PhpValue::Int(TRANSFER_FAILED));
    }
    if transfer_result == TRANSFER_FINISHED {
        ftp_session.clear_transfer_stream();
        php_stream::close_stream_resource(native_context, &resource_handle);
    }
    Ok(PhpValue::Int(transfer_result))
}

/// `ftp_nb_continue(FTP\Connection $ftp): int`
fn run_ftp_nb_continue(native_context: &mut dyn NativeContext) -> NativeResult {
    let ftp_session = read_session(native_context)?;
    if !ftp_session.is_nonblocking() {
        native_context.report_warning("No non-blocking transfer to continue");
        return Ok(PhpValue::Int(TRANSFER_FAILED));
    }
    let transfer_result = if ftp_session.is_sending() {
        ftp_session.continue_nonblocking_write(native_context)
    } else {
        ftp_session.continue_nonblocking_read(native_context)
    };
    if transfer_result != TRANSFER_MORE_DATA {
        let transfer_stream = ftp_session.take_transfer_stream();
        if ftp_session.closes_stream()
            && let Some(transfer_stream) = transfer_stream
        {
            transfer_stream.close_transfer_stream(native_context);
        }
    }
    if transfer_result == TRANSFER_FAILED {
        ftp_session.report_reply_always(native_context);
    }
    Ok(PhpValue::Int(transfer_result))
}

/// `ftp_fput(FTP\Connection $ftp, string $remote_filename, $stream, int $mode = FTP_BINARY, int $offset = 0): bool`
fn run_ftp_fput(native_context: &mut dyn NativeContext) -> NativeResult {
    let remote_path = read_bytes_argument(native_context, 1);
    let (_, input_stream) = php_stream::read_stream_argument(native_context, 2, "stream")?;
    let start_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let start_position = seek_start_position(
        native_context,
        &ftp_session,
        &input_stream,
        &remote_path,
        start_position,
    );
    let is_done = ftp_session.put_file(
        native_context,
        b"STOR",
        &remote_path,
        &input_stream,
        transfer_type,
        start_position,
    );
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_nb_fput(FTP\Connection $ftp, string $remote_filename, $stream, int $mode = FTP_BINARY, int $offset = 0): int`
fn run_ftp_nb_fput(native_context: &mut dyn NativeContext) -> NativeResult {
    let remote_path = read_bytes_argument(native_context, 1);
    let (resource_handle, input_stream) =
        php_stream::read_stream_argument(native_context, 2, "stream")?;
    let start_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let start_position = seek_start_position(
        native_context,
        &ftp_session,
        &input_stream,
        &remote_path,
        start_position,
    );
    if ftp_session.is_in_use() {
        native_context.report_warning(IN_USE_MESSAGE);
        return Ok(PhpValue::Bool(false));
    }
    ftp_session.set_transfer_setting(true, false);
    let transfer_result = ftp_session.start_nonblocking_put(
        native_context,
        TransferStream {
            php_stream: input_stream,
            resource_handle: Some(resource_handle),
        },
        &remote_path,
        transfer_type,
        start_position,
    );
    if transfer_result != TRANSFER_MORE_DATA {
        ftp_session.clear_transfer_stream();
    }
    if transfer_result == TRANSFER_FAILED {
        ftp_session.report_reply_warning(native_context);
    }
    Ok(PhpValue::Int(transfer_result))
}

/// The local file of the stores: opened for reading; `None` after the
/// open's warnings.
fn open_put_input(
    native_context: &mut dyn NativeContext,
    local_path: &[u8],
    transfer_type: i64,
) -> Result<Option<(ResourceHandle, Rc<PhpStream>)>, NativeError> {
    let read_mode: &[u8] = if transfer_type == ASCII_TYPE {
        b"rt"
    } else {
        b"rb"
    };
    let Some(resource_handle) = open_local_file(native_context, local_path, read_mode)? else {
        return Ok(None);
    };
    let Some(input_stream) = PhpStream::find_resource_stream(&resource_handle) else {
        return Ok(None);
    };
    Ok(Some((resource_handle, input_stream)))
}

/// `ftp_put(FTP\Connection $ftp, string $remote_filename, string $local_filename, int $mode = FTP_BINARY, int $offset = 0): bool`
fn run_ftp_put(native_context: &mut dyn NativeContext) -> NativeResult {
    let remote_path = read_path_argument(native_context, 1, "remote_filename")?;
    let local_path = read_path_argument(native_context, 2, "local_filename")?;
    let start_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let Some((resource_handle, input_stream)) =
        open_put_input(native_context, &local_path, transfer_type)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let start_position = seek_start_position(
        native_context,
        &ftp_session,
        &input_stream,
        &remote_path,
        start_position,
    );
    let is_done = ftp_session.put_file(
        native_context,
        b"STOR",
        &remote_path,
        &input_stream,
        transfer_type,
        start_position,
    );
    php_stream::close_stream_resource(native_context, &resource_handle);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_append(FTP\Connection $ftp, string $remote_filename, string $local_filename, int $mode = FTP_BINARY): bool`
fn run_ftp_append(native_context: &mut dyn NativeContext) -> NativeResult {
    let remote_path = read_path_argument(native_context, 1, "remote_filename")?;
    let local_path = read_path_argument(native_context, 2, "local_filename")?;
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let Some((resource_handle, input_stream)) =
        open_put_input(native_context, &local_path, transfer_type)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let is_done = ftp_session.put_file(
        native_context,
        b"APPE",
        &remote_path,
        &input_stream,
        transfer_type,
        0,
    );
    php_stream::close_stream_resource(native_context, &resource_handle);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_nb_put(FTP\Connection $ftp, string $remote_filename, string $local_filename, int $mode = FTP_BINARY, int $offset = 0): int|false`
fn run_ftp_nb_put(native_context: &mut dyn NativeContext) -> NativeResult {
    let remote_path = read_path_argument(native_context, 1, "remote_filename")?;
    let local_path = read_path_argument(native_context, 2, "local_filename")?;
    let start_position = native_context.read_int_argument(4);
    let ftp_session = read_session(native_context)?;
    let transfer_type = read_mode_argument(native_context)?;
    let Some((resource_handle, input_stream)) =
        open_put_input(native_context, &local_path, transfer_type)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let start_position = seek_start_position(
        native_context,
        &ftp_session,
        &input_stream,
        &remote_path,
        start_position,
    );
    if ftp_session.is_in_use() {
        php_stream::close_stream_resource(native_context, &resource_handle);
        native_context.report_warning(IN_USE_MESSAGE);
        return Ok(PhpValue::Bool(false));
    }
    ftp_session.set_transfer_setting(true, true);
    let transfer_result = ftp_session.start_nonblocking_put(
        native_context,
        TransferStream {
            php_stream: input_stream,
            resource_handle: Some(resource_handle.clone()),
        },
        &remote_path,
        transfer_type,
        start_position,
    );
    if transfer_result != TRANSFER_MORE_DATA {
        ftp_session.clear_transfer_stream();
        php_stream::close_stream_resource(native_context, &resource_handle);
    }
    if transfer_result == TRANSFER_FAILED {
        ftp_session.report_reply_always(native_context);
    }
    Ok(PhpValue::Int(transfer_result))
}

/// `ftp_size(FTP\Connection $ftp, string $filename): int`
fn run_ftp_size(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = read_path_argument(native_context, 1, "filename")?;
    let ftp_session = read_session(native_context)?;
    Ok(PhpValue::Int(
        ftp_session.find_file_size(native_context, &file_name),
    ))
}

/// `ftp_mdtm(FTP\Connection $ftp, string $filename): int`
fn run_ftp_mdtm(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = read_path_argument(native_context, 1, "filename")?;
    let ftp_session = read_session(native_context)?;
    Ok(PhpValue::Int(
        ftp_session.find_modify_time(native_context, &file_name),
    ))
}

/// `ftp_rename(FTP\Connection $ftp, string $from, string $to): bool`
fn run_ftp_rename(native_context: &mut dyn NativeContext) -> NativeResult {
    let from_path = read_bytes_argument(native_context, 1);
    let to_path = read_bytes_argument(native_context, 2);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.rename_file(native_context, &from_path, &to_path);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_delete(FTP\Connection $ftp, string $filename): bool`
fn run_ftp_delete(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.delete_file(native_context, &file_name);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_site(FTP\Connection $ftp, string $command): bool`
fn run_ftp_site(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_bytes = read_bytes_argument(native_context, 1);
    let ftp_session = read_session(native_context)?;
    let is_done = ftp_session.run_site_command(native_context, &command_bytes);
    finish_with_reply(native_context, &ftp_session, is_done)
}

/// `ftp_close(FTP\Connection $ftp): bool` and its alias `ftp_quit()`:
/// `QUIT`, then the connection is closed.
fn run_ftp_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let object_payload = find_connection_payload(native_context);
    let Some(connection_payload) = object_payload
        .as_ref()
        .and_then(|object_payload| object_payload.as_any().downcast_ref::<ConnectionPayload>())
    else {
        return Ok(PhpValue::Bool(true));
    };
    let Some(ftp_session) = connection_payload.ftp_session.borrow().clone() else {
        return Ok(PhpValue::Bool(true));
    };
    if ftp_session.is_in_use() {
        return Err(NativeError::create_throw(
            "Error",
            "Cannot close FTP\\Connection while a transfer is in progress",
        ));
    }
    let has_quit = ftp_session.quit_session(native_context);
    ftp_session.close_session(native_context);
    connection_payload.ftp_session.borrow_mut().take();
    Ok(PhpValue::Bool(has_quit))
}

/// `ftp_set_option(FTP\Connection $ftp, int $option, $value): true`
fn run_ftp_set_option(native_context: &mut dyn NativeContext) -> NativeResult {
    let option_number = native_context.read_int_argument(1);
    let option_value = native_context.read_argument(2).resolve_reference();
    let ftp_session = read_session(native_context)?;
    match option_number {
        TIMEOUT_OPTION => {
            let PhpValue::Int(timeout_seconds) = option_value else {
                return Err(native_context.create_argument_error(
                    "TypeError",
                    3,
                    "value",
                    &format!(
                        "must be of type int for the FTP_TIMEOUT_SEC option, {} given",
                        php_stream::describe_value_name(&option_value)
                    ),
                ));
            };
            if timeout_seconds <= 0 {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "value",
                    "must be greater than 0 for the FTP_TIMEOUT_SEC option",
                ));
            }
            if timeout_seconds as u64 >= MAX_TIMEOUT_SECONDS {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    3,
                    "value",
                    &format!(
                        "must be less than {MAX_TIMEOUT_SECONDS} for the FTP_TIMEOUT_SEC option"
                    ),
                ));
            }
            ftp_session.set_timeout_seconds(timeout_seconds);
        }
        AUTOSEEK_OPTION | PASSIVE_ADDRESS_OPTION => {
            let PhpValue::Bool(is_enabled) = option_value else {
                let option_name = if option_number == AUTOSEEK_OPTION {
                    "FTP_AUTOSEEK"
                } else {
                    "FTP_USEPASVADDRESS"
                };
                return Err(native_context.create_argument_error(
                    "TypeError",
                    3,
                    "value",
                    &format!(
                        "must be of type bool for the {option_name} option, {} given",
                        php_stream::describe_value_name(&option_value)
                    ),
                ));
            };
            if option_number == AUTOSEEK_OPTION {
                ftp_session.set_autoseek(is_enabled);
            } else {
                ftp_session.set_passive_address_use(is_enabled);
            }
        }
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "option",
                OPTION_ERROR_TEXT,
            ));
        }
    }
    Ok(PhpValue::Bool(true))
}

/// `ftp_get_option(FTP\Connection $ftp, int $option): int|bool`
fn run_ftp_get_option(native_context: &mut dyn NativeContext) -> NativeResult {
    let option_number = native_context.read_int_argument(1);
    let ftp_session = read_session(native_context)?;
    match option_number {
        TIMEOUT_OPTION => Ok(PhpValue::Int(ftp_session.get_timeout_seconds())),
        AUTOSEEK_OPTION => Ok(PhpValue::Bool(ftp_session.uses_autoseek())),
        PASSIVE_ADDRESS_OPTION => Ok(PhpValue::Bool(ftp_session.uses_passive_address())),
        _ => {
            Err(native_context.create_argument_error("ValueError", 2, "option", OPTION_ERROR_TEXT))
        }
    }
}
