//! The `ftp://` and `ftps://` stream wrappers, ported from php-src's
//! `ext/standard/ftp_fopen_wrapper.c`: reading (`RETR`, with the
//! `resume_pos` option), writing (`STOR`, with `overwrite`) and appending
//! (`APPE`) over a passive data connection (`EPSV`, then `PASV`),
//! `opendir()` (`NLST`), `stat()` (`CWD`, `SIZE`, `MDTM`), `unlink()`,
//! `rename()`, `mkdir()` (recursive too) and `rmdir()`, explicit FTPS
//! (`AUTH TLS`, `PBSZ 0`, `PROT P`) on openssl's transports, reads through
//! an HTTP `proxy`, and PHP's warnings ("FTP server reports 550 ...").
//!
//! A stream the wrapper opens is the data connection itself; its control
//! connection is closed when the stream is (php-src's `stream_closer`),
//! after reading the transfer's result for a write.

use nphp_ext_api::php_stream::socket_transport;
use nphp_ext_api::php_stream::{
    self, NativePathOperations, NativeWrapperEntry, PhpStream, StreamOpenFlag,
};
use nphp_ext_api::{FileKind, FileMetadata};
use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeError, ResourceHandle};

use crate::http_wrapper::open_http_wrapper_url;
use crate::url_function::{UrlPartSet, decode_url_bytes, parse_url_bytes};

/// `STREAM_CRYPTO_METHOD_SSLv23_CLIENT`.
const SSLV23_CLIENT_METHOD: i64 = 57;
/// php-src's `tmp_line[512]`: a reply line is read with at most 510
/// bytes.
const REPLY_LINE_LIMIT: usize = 510;
/// php-src's `REPORT_ERRORS` and `PHP_STREAM_MKDIR_RECURSIVE`.
const REPORT_ERRORS_OPTION: i64 = 8;
const MKDIR_RECURSIVE_OPTION: i64 = 1;

/// The `ftp://` wrapper (php-src's `php_stream_ftp_wrapper`), which the
/// standard extension registers.
pub const FTP_WRAPPER_ENTRY: NativeWrapperEntry = NativeWrapperEntry {
    protocol_name: "ftp",
    wrapper_label: "ftp",
    open_stream: php_stream::open_no_backend,
    path_operations: Some(&FTP_PATH_OPERATIONS),
    is_url: true,
    make_stream: Some(open_ftp_url),
};

/// The same wrapper as `ftps://`, which the openssl extension registers.
pub const FTPS_WRAPPER_ENTRY: NativeWrapperEntry = NativeWrapperEntry {
    protocol_name: "ftps",
    wrapper_label: "ftp",
    open_stream: php_stream::open_no_backend,
    path_operations: Some(&FTP_PATH_OPERATIONS),
    is_url: true,
    make_stream: Some(open_ftp_url),
};

/// The wrapper's path operations.
static FTP_PATH_OPERATIONS: NativePathOperations = NativePathOperations {
    stat_url: stat_ftp_url,
    open_directory: open_ftp_directory,
    unlink_url: unlink_ftp_url,
    rename_url: rename_ftp_url,
    make_directory: make_ftp_directory,
    remove_directory: remove_ftp_directory,
    directory_stream_type: "ftpdir",
};

/// A logged-in control connection (php-src's `php_ftp_fopen_connect()`
/// results).
struct FtpConnection {
    control_handle: ResourceHandle,
    control_stream: std::rc::Rc<PhpStream>,
    url_parts: UrlPartSet,
    uses_ssl_on_data: bool,
}

impl FtpConnection {
    /// php-src's `GET_FTP_RESULT()`: reply lines until a status line
    /// (`ddd `); its code (0 when the connection ended first) and the
    /// last line read.
    fn read_result(&self, native_context: &mut dyn NativeContext) -> (i64, Vec<u8>) {
        read_ftp_result(native_context, &self.control_stream)
    }

    /// Sends a command line.
    fn send_command(&self, native_context: &mut dyn NativeContext, command_bytes: &[u8]) {
        let mut line_bytes = command_bytes.to_vec();
        line_bytes.extend_from_slice(b"\r\n");
        self.control_stream.write_bytes(native_context, &line_bytes);
    }

    /// Sends `command path` (the URL's path, `/` when it has none).
    fn send_path_command(&self, native_context: &mut dyn NativeContext, command_name: &[u8]) {
        let mut command_bytes = command_name.to_vec();
        command_bytes.push(b' ');
        command_bytes.extend_from_slice(self.get_path());
        self.send_command(native_context, &command_bytes);
    }

    fn get_path(&self) -> &[u8] {
        self.url_parts.path_part.as_deref().unwrap_or(b"/")
    }

    /// Closes the control connection.
    fn close_connection(self, native_context: &mut dyn NativeContext) {
        php_stream::close_stream_resource(native_context, &self.control_handle);
    }
}

/// php-src's `get_ftp_result()`.
fn read_ftp_result(
    native_context: &mut dyn NativeContext,
    control_stream: &PhpStream,
) -> (i64, Vec<u8>) {
    let mut last_line = Vec::new();
    while let Some(reply_line) = control_stream.read_line(native_context, Some(REPLY_LINE_LIMIT)) {
        last_line = reply_line;
        if last_line.len() >= 4
            && last_line[..3].iter().all(u8::is_ascii_digit)
            && last_line[3] == b' '
        {
            let reply_code = std::str::from_utf8(&last_line[..3])
                .ok()
                .and_then(|code_text| code_text.parse().ok())
                .unwrap_or(0);
            return (reply_code, last_line);
        }
    }
    (0, last_line)
}

/// Whether a reply code is a success (2xx).
fn is_success_code(reply_code: i64) -> bool {
    (200..=299).contains(&reply_code)
}

/// The text of a reply line in a message (as php-src prints its buffer).
fn describe_reply(reply_line: &[u8]) -> String {
    String::from_utf8_lossy(reply_line).into_owned()
}

/// php-src's `php_ftp_fopen_connect()`: connects, turns TLS on for
/// `ftps://`, and logs in. `Err` carries the reply line for "FTP server
/// reports" (`None` when nothing more is to be said).
fn connect_ftp_server(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    stream_context: Option<&ResourceHandle>,
) -> Option<FtpConnection> {
    // php-src needs a path (`ftp://host` has none).
    let mut url_parts =
        parse_url_bytes(path_bytes).filter(|url_parts| url_parts.path_part.is_some())?;
    let uses_ssl = url_parts
        .scheme_part
        .as_deref()
        .is_some_and(|scheme_bytes| scheme_bytes.eq_ignore_ascii_case(b"ftps"));
    if url_parts.port_part.unwrap_or(0) == 0 {
        url_parts.port_part = Some(21);
    }
    let mut transport_address = b"tcp://".to_vec();
    transport_address.extend_from_slice(url_parts.host_part.as_deref().unwrap_or_default());
    transport_address
        .extend_from_slice(format!(":{}", url_parts.port_part.unwrap_or(21)).as_bytes());
    let connect_timeout = socket_transport::read_socket_timeout(native_context);
    let control_handle = match socket_transport::connect_transport(
        native_context,
        &transport_address,
        connect_timeout,
        stream_context.cloned(),
    ) {
        Ok(control_handle) => control_handle,
        Err(transport_failure) => {
            // php-src's `ERR_RETURN()` warns itself when no error string
            // is asked for.
            if let Some(error_text) = transport_failure.error_text {
                native_context.report_warning(&format!("connect() failed: {error_text}"));
            }
            return None;
        }
    };
    let control_stream =
        PhpStream::find_resource_stream(&control_handle).expect("the stream was just made");
    let ftp_connection = FtpConnection {
        control_handle,
        control_stream,
        url_parts,
        uses_ssl_on_data: false,
    };
    connect_and_log_in(native_context, ftp_connection, uses_ssl, stream_context)
}

/// The greeting, FTPS and the login of [`connect_ftp_server`].
fn connect_and_log_in(
    native_context: &mut dyn NativeContext,
    mut ftp_connection: FtpConnection,
    uses_ssl: bool,
    stream_context: Option<&ResourceHandle>,
) -> Option<FtpConnection> {
    php_stream::notify_stream_context(
        native_context,
        stream_context,
        php_stream::NOTIFY_CONNECT,
        php_stream::NOTIFY_SEVERITY_INFO,
        None,
        0,
        0,
        0,
    );
    let (mut reply_code, mut reply_line) = ftp_connection.read_result(native_context);
    if !is_success_code(reply_code) {
        php_stream::notify_stream_context(
            native_context,
            stream_context,
            php_stream::NOTIFY_FAILURE,
            php_stream::NOTIFY_SEVERITY_ERROR,
            Some(&reply_line),
            reply_code,
            0,
            0,
        );
        ftp_connection.close_connection(native_context);
        return None;
    }
    if uses_ssl {
        let mut reuses_session = false;
        ftp_connection.send_command(native_context, b"AUTH TLS");
        (reply_code, _) = ftp_connection.read_result(native_context);
        if reply_code != 234 {
            ftp_connection.send_command(native_context, b"AUTH SSL");
            (reply_code, _) = ftp_connection.read_result(native_context);
            if reply_code != 334 {
                php_stream::log_wrapper_error(
                    native_context,
                    "Server doesn't support FTPS.".to_string(),
                );
                ftp_connection.close_connection(native_context);
                return None;
            }
            reuses_session = true;
        }
        if ftp_connection.control_stream.setup_stream_crypto(
            native_context,
            SSLV23_CLIENT_METHOD,
            None,
        ) < 0
            || ftp_connection
                .control_stream
                .enable_stream_crypto(native_context, true)
                < 0
        {
            php_stream::log_wrapper_error(
                native_context,
                "Unable to activate SSL mode".to_string(),
            );
            ftp_connection.close_connection(native_context);
            return None;
        }
        ftp_connection.send_command(native_context, b"PBSZ 0");
        ftp_connection.read_result(native_context);
        ftp_connection.send_command(native_context, b"PROT P");
        (reply_code, _) = ftp_connection.read_result(native_context);
        ftp_connection.uses_ssl_on_data = is_success_code(reply_code) || reuses_session;
    }
    match &ftp_connection.url_parts.user_part {
        Some(user_bytes) => {
            let user_name = decode_url_bytes(user_bytes, true);
            if user_name.iter().any(u8::is_ascii_control) {
                php_stream::log_wrapper_error(
                    native_context,
                    format!("Invalid login {}", String::from_utf8_lossy(&user_name)),
                );
                ftp_connection.close_connection(native_context);
                return None;
            }
            let mut command_bytes = b"USER ".to_vec();
            command_bytes.extend_from_slice(&user_name);
            ftp_connection.send_command(native_context, &command_bytes);
        }
        None => ftp_connection.send_command(native_context, b"USER anonymous"),
    }
    (reply_code, reply_line) = ftp_connection.read_result(native_context);
    if (300..=399).contains(&reply_code) {
        php_stream::notify_stream_context(
            native_context,
            stream_context,
            php_stream::NOTIFY_AUTH_REQUIRED,
            php_stream::NOTIFY_SEVERITY_INFO,
            Some(&reply_line),
            0,
            0,
            0,
        );
        let mut command_bytes = b"PASS ".to_vec();
        match &ftp_connection.url_parts.pass_part {
            Some(pass_bytes) => {
                let password_bytes = decode_url_bytes(pass_bytes, true);
                if password_bytes.iter().any(u8::is_ascii_control) {
                    php_stream::log_wrapper_error(
                        native_context,
                        format!(
                            "Invalid password {}",
                            String::from_utf8_lossy(&password_bytes)
                        ),
                    );
                    ftp_connection.close_connection(native_context);
                    return None;
                }
                command_bytes.extend_from_slice(&password_bytes);
            }
            None => match native_context
                .read_ini_value("from")
                .filter(|from_address| !from_address.get_byte_slice().is_empty())
            {
                Some(from_address) => {
                    command_bytes.extend_from_slice(from_address.get_byte_slice())
                }
                None => command_bytes.extend_from_slice(b"anonymous"),
            },
        }
        ftp_connection.send_command(native_context, &command_bytes);
        (reply_code, reply_line) = ftp_connection.read_result(native_context);
        php_stream::notify_stream_context(
            native_context,
            stream_context,
            php_stream::NOTIFY_AUTH_RESULT,
            if is_success_code(reply_code) {
                php_stream::NOTIFY_SEVERITY_INFO
            } else {
                php_stream::NOTIFY_SEVERITY_ERROR
            },
            Some(&reply_line),
            reply_code,
            0,
            0,
        );
    }
    if !is_success_code(reply_code) {
        ftp_connection.close_connection(native_context);
        return None;
    }
    Some(ftp_connection)
}

/// php-src's `php_fopen_do_pasv()`: `EPSV`, else `PASV`; the data
/// connection's host (from `PASV`) and port, `None` when neither worked.
fn enter_passive_mode(
    native_context: &mut dyn NativeContext,
    ftp_connection: &FtpConnection,
) -> Option<(Option<Vec<u8>>, u16)> {
    ftp_connection.send_command(native_context, b"EPSV");
    let (reply_code, reply_line) = ftp_connection.read_result(native_context);
    if reply_code == 229 {
        let mut bar_count = 0;
        let mut port_index = None;
        for (line_index, line_byte) in reply_line.iter().enumerate().skip(4) {
            if *line_byte == b'|' {
                bar_count += 1;
                if bar_count == 3 {
                    port_index = Some(line_index + 1);
                    break;
                }
            }
        }
        let port_index = port_index?;
        return Some((
            None,
            parse_leading_unsigned(&reply_line[port_index..]) as u16,
        ));
    }
    ftp_connection.send_command(native_context, b"PASV");
    let (reply_code, reply_line) = ftp_connection.read_result(native_context);
    if reply_code != 227 {
        return None;
    }
    let mut line_index = 4.min(reply_line.len());
    while line_index < reply_line.len() && !reply_line[line_index].is_ascii_digit() {
        line_index += 1;
    }
    if line_index >= reply_line.len() {
        return None;
    }
    let host_start = line_index;
    let mut host_bytes = Vec::new();
    for _ in 0..4 {
        while line_index < reply_line.len() && reply_line[line_index].is_ascii_digit() {
            line_index += 1;
        }
        if reply_line.get(line_index) != Some(&b',') {
            return None;
        }
        line_index += 1;
    }
    host_bytes.extend(
        reply_line[host_start..line_index - 1]
            .iter()
            .map(|host_byte| if *host_byte == b',' { b'.' } else { *host_byte }),
    );
    // php-src's `ip` buffer holds "123.123.123.123".
    if host_bytes.len() + 1 > 16 {
        return None;
    }
    let (high_byte, high_length) = parse_unsigned_prefix(&reply_line[line_index..]);
    line_index += high_length;
    if reply_line.get(line_index) != Some(&b',') {
        return None;
    }
    line_index += 1;
    let (low_byte, _) = parse_unsigned_prefix(&reply_line[line_index..]);
    let port_number = ((high_byte as u16).wrapping_mul(256)).wrapping_add(low_byte as u16);
    Some((Some(host_bytes), port_number))
}

/// `strtoul()` of the leading digits: the number and how many bytes it
/// took.
fn parse_unsigned_prefix(text_bytes: &[u8]) -> (u64, usize) {
    let mut parsed_number: u64 = 0;
    let mut digit_count = 0;
    for text_byte in text_bytes {
        if !text_byte.is_ascii_digit() {
            break;
        }
        parsed_number = parsed_number
            .wrapping_mul(10)
            .wrapping_add(u64::from(text_byte - b'0'));
        digit_count += 1;
    }
    (parsed_number, digit_count)
}

fn parse_leading_unsigned(text_bytes: &[u8]) -> u64 {
    parse_unsigned_prefix(text_bytes).0
}

/// C's `atoi()` of a reply's number.
fn parse_leading_number(text_bytes: &[u8]) -> i64 {
    let trimmed_bytes: Vec<u8> = text_bytes
        .iter()
        .copied()
        .skip_while(|text_byte| text_byte.is_ascii_whitespace())
        .collect();
    let (is_negative, digit_bytes) = match trimmed_bytes.first() {
        Some(b'-') => (true, &trimmed_bytes[1..]),
        Some(b'+') => (false, &trimmed_bytes[1..]),
        _ => (false, &trimmed_bytes[..]),
    };
    let parsed_number = parse_leading_unsigned(digit_bytes) as i64;
    if is_negative {
        -parsed_number
    } else {
        parsed_number
    }
}

/// Connects the data channel.
fn connect_data_channel(
    native_context: &mut dyn NativeContext,
    host_bytes: &[u8],
    port_number: u16,
    stream_context: Option<&ResourceHandle>,
) -> Result<ResourceHandle, Option<String>> {
    let mut transport_address = b"tcp://".to_vec();
    transport_address.extend_from_slice(host_bytes);
    transport_address.extend_from_slice(format!(":{port_number}").as_bytes());
    let connect_timeout = socket_transport::read_socket_timeout(native_context);
    socket_transport::connect_transport(
        native_context,
        &transport_address,
        connect_timeout,
        stream_context.cloned(),
    )
    .map_err(|transport_failure| transport_failure.error_text)
}

/// php-src's `php_stream_url_wrap_ftp()`.
fn open_ftp_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    mode_bytes: &[u8],
    _open_flag: StreamOpenFlag,
    stream_context: Option<ResourceHandle>,
) -> Result<Option<ResourceHandle>, NativeError> {
    let stream_context =
        stream_context.unwrap_or_else(|| php_stream::ensure_default_context(native_context));
    let stream_context = Some(&stream_context);
    let is_read = mode_bytes
        .iter()
        .any(|mode_byte| matches!(mode_byte, b'r' | b'+'));
    let is_write = mode_bytes
        .iter()
        .any(|mode_byte| matches!(mode_byte, b'w' | b'a' | b'+'));
    if is_read && is_write {
        php_stream::log_wrapper_error(
            native_context,
            "FTP does not support simultaneous read/write connections".to_string(),
        );
        return Ok(None);
    }
    if !is_read && !is_write {
        php_stream::log_wrapper_error(native_context, "Unknown file open mode".to_string());
        return Ok(None);
    }
    let is_append = mode_bytes.contains(&b'a');
    if php_stream::find_context_option(stream_context, b"ftp", b"proxy").is_some() {
        if is_read {
            return open_http_wrapper_url(
                native_context,
                path_bytes,
                mode_bytes,
                stream_context.cloned(),
                "ftp",
            );
        }
        php_stream::log_wrapper_error(
            native_context,
            "FTP proxy may only be used in read mode".to_string(),
        );
        return Ok(None);
    }
    let Some(ftp_connection) = connect_ftp_server(native_context, path_bytes, stream_context)
    else {
        return Ok(None);
    };
    let mut file_size = 0;
    let transfer_failure = 'transfer: {
        ftp_connection.send_command(native_context, b"TYPE I");
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if !is_success_code(reply_code) {
            break 'transfer (reply_line, reply_code, None);
        }
        ftp_connection.send_path_command(native_context, b"SIZE");
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if is_read {
            if !is_success_code(reply_code) {
                break 'transfer (reply_line, reply_code, None);
            }
            if let Some(space_index) = reply_line.iter().position(|line_byte| *line_byte == b' ') {
                file_size = parse_leading_number(&reply_line[space_index + 1..]);
                php_stream::notify_stream_context(
                    native_context,
                    stream_context,
                    php_stream::NOTIFY_FILE_SIZE_IS,
                    php_stream::NOTIFY_SEVERITY_INFO,
                    Some(&reply_line),
                    reply_code,
                    0,
                    file_size,
                );
            }
        } else if !is_append && is_success_code(reply_code) {
            let allows_overwrite =
                php_stream::find_context_option(stream_context, b"ftp", b"overwrite").is_some_and(
                    |overwrite_value| native_context.convert_to_bool(&overwrite_value),
                );
            if !allows_overwrite {
                php_stream::log_wrapper_error(
                    native_context,
                    "Remote file already exists and overwrite context option not specified"
                        .to_string(),
                );
                break 'transfer (reply_line, reply_code, None);
            }
            ftp_connection.send_path_command(native_context, b"DELE");
            let (reply_code, reply_line) = ftp_connection.read_result(native_context);
            if !is_success_code(reply_code) {
                break 'transfer (reply_line, reply_code, None);
            }
        }
        let Some((passive_host, port_number)) = enter_passive_mode(native_context, &ftp_connection)
            .filter(|(_, port_number)| *port_number != 0)
        else {
            break 'transfer (reply_line, reply_code, None);
        };
        let command_name: &[u8] = if is_read {
            if let Some(nphp_ext_api::PhpValue::Int(resume_position)) =
                php_stream::find_context_option(stream_context, b"ftp", b"resume_pos")
                && resume_position > 0
            {
                ftp_connection
                    .send_command(native_context, format!("REST {resume_position}").as_bytes());
                let (reply_code, reply_line) = ftp_connection.read_result(native_context);
                if !(300..=399).contains(&reply_code) {
                    php_stream::log_wrapper_error(
                        native_context,
                        format!("Unable to resume from offset {resume_position}"),
                    );
                    break 'transfer (reply_line, reply_code, None);
                }
            }
            b"RETR"
        } else if is_append {
            b"APPE"
        } else {
            b"STOR"
        };
        ftp_connection.send_path_command(native_context, command_name);
        let data_host = passive_host.unwrap_or_else(|| {
            ftp_connection
                .url_parts
                .host_part
                .clone()
                .unwrap_or_default()
        });
        let data_handle =
            match connect_data_channel(native_context, &data_host, port_number, stream_context) {
                Ok(data_handle) => data_handle,
                Err(error_text) => break 'transfer (Vec::new(), 0, error_text),
            };
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if reply_code != 150 && reply_code != 125 {
            php_stream::close_stream_resource(native_context, &data_handle);
            break 'transfer (reply_line, reply_code, None);
        }
        let data_stream =
            PhpStream::find_resource_stream(&data_handle).expect("the stream was just made");
        php_stream::notify_progress_start(native_context, stream_context, file_size);
        if ftp_connection.uses_ssl_on_data
            && (data_stream.setup_stream_crypto(native_context, SSLV23_CLIENT_METHOD, None) < 0
                || data_stream.enable_stream_crypto(native_context, true) < 0)
        {
            php_stream::log_wrapper_error(
                native_context,
                "Unable to activate SSL mode".to_string(),
            );
            php_stream::close_stream_resource(native_context, &data_handle);
            break 'transfer (Vec::new(), reply_code, None);
        }
        data_stream.adopt_wrapper_stream("ftp", None, b"r+");
        let is_written = is_write;
        data_stream.set_close_hook(Box::new(move |native_context: &mut dyn NativeContext| {
            close_control_connection(native_context, ftp_connection, is_written);
        }));
        return Ok(Some(data_handle));
    };
    let (reply_line, reply_code, data_error) = transfer_failure;
    php_stream::notify_stream_context(
        native_context,
        stream_context,
        php_stream::NOTIFY_FAILURE,
        php_stream::NOTIFY_SEVERITY_ERROR,
        Some(&reply_line),
        reply_code,
        0,
        0,
    );
    ftp_connection.close_connection(native_context);
    if !reply_line.is_empty() {
        php_stream::log_wrapper_error(
            native_context,
            format!("FTP server reports {}", describe_reply(&reply_line)),
        );
    }
    if let Some(data_error) = data_error {
        php_stream::log_wrapper_error(
            native_context,
            format!("Failed to set up data channel: {data_error}"),
        );
    }
    Ok(None)
}

/// php-src's `php_stream_ftp_stream_close()`: a write's result, then
/// `QUIT`.
fn close_control_connection(
    native_context: &mut dyn NativeContext,
    ftp_connection: FtpConnection,
    is_written: bool,
) {
    if is_written {
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if reply_code != 226 && reply_code != 250 {
            native_context.report_warning(&format!(
                "FTP server error {reply_code}:{}",
                describe_reply(&reply_line)
            ));
        }
    }
    ftp_connection.send_command(native_context, b"QUIT");
    ftp_connection.close_connection(native_context);
}

/// php-src's `php_stream_ftp_opendir()`: the names `NLST` lists, read
/// at once (php-src reads them as `readdir()` asks).
fn open_ftp_directory(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    stream_context: Option<ResourceHandle>,
) -> Option<Vec<Vec<u8>>> {
    let ftp_connection = connect_ftp_server(native_context, path_bytes, stream_context.as_ref())?;
    let mut failure_line = Vec::new();
    let mut failure_code = 0;
    let listing_result = 'listing: {
        ftp_connection.send_command(native_context, b"TYPE A");
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if !is_success_code(reply_code) {
            (failure_line, failure_code) = (reply_line, reply_code);
            break 'listing None;
        }
        let Some((passive_host, port_number)) = enter_passive_mode(native_context, &ftp_connection)
            .filter(|(_, port_number)| *port_number != 0)
        else {
            break 'listing None;
        };
        let data_host = passive_host.unwrap_or_else(|| {
            ftp_connection
                .url_parts
                .host_part
                .clone()
                .unwrap_or_default()
        });
        let Ok(data_handle) = connect_data_channel(native_context, &data_host, port_number, None)
        else {
            break 'listing None;
        };
        ftp_connection.send_path_command(native_context, b"NLST");
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if reply_code != 150 && reply_code != 125 {
            php_stream::close_stream_resource(native_context, &data_handle);
            (failure_line, failure_code) = (reply_line, reply_code);
            break 'listing None;
        }
        let data_stream =
            PhpStream::find_resource_stream(&data_handle).expect("the stream was just made");
        if let Some(stream_context) = &stream_context {
            data_stream.set_context(stream_context.clone());
        }
        if ftp_connection.uses_ssl_on_data
            && (data_stream.setup_stream_crypto(native_context, SSLV23_CLIENT_METHOD, None) < 0
                || data_stream.enable_stream_crypto(native_context, true) < 0)
        {
            php_stream::log_wrapper_error(
                native_context,
                "Unable to activate SSL mode".to_string(),
            );
            php_stream::close_stream_resource(native_context, &data_handle);
            break 'listing None;
        }
        let mut name_items = Vec::new();
        while !data_stream.is_at_end(native_context) {
            let Some(listing_line) = data_stream.read_line(native_context, Some(4095)) else {
                break;
            };
            name_items.push(make_listing_name(&listing_line));
        }
        php_stream::close_stream_resource(native_context, &data_handle);
        Some(name_items)
    };
    if listing_result.is_none() {
        php_stream::notify_stream_context(
            native_context,
            stream_context.as_ref(),
            php_stream::NOTIFY_FAILURE,
            php_stream::NOTIFY_SEVERITY_ERROR,
            Some(&failure_line),
            failure_code,
            0,
            0,
        );
        if !failure_line.is_empty() {
            php_stream::log_wrapper_error(
                native_context,
                format!("FTP server reports {}", describe_reply(&failure_line)),
            );
        }
    }
    ftp_connection.close_connection(native_context);
    listing_result
}

/// php-src's `php_ftp_dirstream_read()`: the base name of a listing line,
/// without trailing blanks.
fn make_listing_name(listing_line: &[u8]) -> Vec<u8> {
    let mut name_bytes = crate::file_function::find_base_name(listing_line, b"").to_vec();
    while matches!(name_bytes.last(), Some(b'\n' | b'\r' | b'\t' | b' ')) {
        name_bytes.pop();
    }
    name_bytes
}

/// php-src's `php_stream_ftp_url_stat()`.
fn stat_ftp_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    _stat_flags: i64,
) -> Option<FileMetadata> {
    let stream_context = php_stream::ensure_default_context(native_context);
    let ftp_connection = connect_ftp_server(native_context, path_bytes, Some(&stream_context))?;
    let stat_result = 'stat: {
        let mut file_mode: u32 = 0o644;
        ftp_connection.send_path_command(native_context, b"CWD");
        let (reply_code, _) = ftp_connection.read_result(native_context);
        let is_directory = is_success_code(reply_code);
        if is_directory {
            file_mode |= libc::S_IFDIR | 0o111;
        } else {
            file_mode |= libc::S_IFREG;
        }
        ftp_connection.send_command(native_context, b"TYPE I");
        let (reply_code, _) = ftp_connection.read_result(native_context);
        if !is_success_code(reply_code) {
            break 'stat None;
        }
        ftp_connection.send_path_command(native_context, b"SIZE");
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        let file_size = if is_success_code(reply_code) {
            parse_leading_number(reply_line.get(4..).unwrap_or_default())
        } else if is_directory {
            0
        } else {
            break 'stat None;
        };
        ftp_connection.send_path_command(native_context, b"MDTM");
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        let modify_time = if reply_code == 213 {
            parse_modify_time(reply_line.get(4..).unwrap_or_default()).unwrap_or(-1)
        } else {
            -1
        };
        let file_size = file_size as u64;
        Some(FileMetadata {
            file_kind: if is_directory {
                FileKind::DirectoryNode
            } else {
                FileKind::PlainFile
            },
            file_mode,
            file_size,
            device_id: 0,
            inode_number: 0,
            link_count: 1,
            user_id: 0,
            group_id: 0,
            special_device_id: u64::MAX,
            access_time: -1,
            modify_time,
            change_time: -1,
            block_size: 4096,
            block_count: ((4095 + file_size as i64) / 4096) as u64,
        })
    };
    ftp_connection.close_connection(native_context);
    stat_result
}

/// The time of an `MDTM` reply (`YYYYMMDDhhmmss`, in UTC).
fn parse_modify_time(reply_text: &[u8]) -> Option<i64> {
    let digit_start = reply_text.iter().position(u8::is_ascii_digit)?;
    let mut field_items = [0i32; 6];
    let mut text_index = digit_start;
    for (field_index, field_width) in [4usize, 2, 2, 2, 2, 2].into_iter().enumerate() {
        let field_end = (text_index + field_width).min(reply_text.len());
        let field_bytes = &reply_text[text_index..field_end];
        let digit_count = field_bytes
            .iter()
            .take_while(|field_byte| field_byte.is_ascii_digit())
            .count();
        if digit_count == 0 {
            return None;
        }
        field_items[field_index] = std::str::from_utf8(&field_bytes[..digit_count])
            .ok()?
            .parse()
            .ok()?;
        text_index += digit_count;
    }
    // SAFETY: a zeroed tm is a valid starting point for timegm().
    let mut time_parts: libc::tm = unsafe { std::mem::zeroed() };
    time_parts.tm_year = field_items[0] - 1900;
    time_parts.tm_mon = field_items[1] - 1;
    time_parts.tm_mday = field_items[2];
    time_parts.tm_hour = field_items[3];
    time_parts.tm_min = field_items[4];
    time_parts.tm_sec = field_items[5];
    // SAFETY: timegm reads and normalizes the struct.
    Some(unsafe { libc::timegm(&mut time_parts) })
}

/// php-src's `php_stream_ftp_unlink()`.
fn unlink_ftp_url(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    unlink_options: i64,
    stream_context: Option<ResourceHandle>,
) -> bool {
    let reports_errors = unlink_options & REPORT_ERRORS_OPTION != 0;
    let Some(ftp_connection) =
        connect_ftp_server(native_context, path_bytes, stream_context.as_ref())
    else {
        if reports_errors {
            native_context.report_warning(&format!(
                "Unable to connect to {}",
                String::from_utf8_lossy(path_bytes)
            ));
        }
        return false;
    };
    ftp_connection.send_path_command(native_context, b"DELE");
    let (reply_code, reply_line) = ftp_connection.read_result(native_context);
    let is_deleted = is_success_code(reply_code);
    if !is_deleted && reports_errors {
        native_context.report_warning(&format!(
            "Error Deleting file: {}",
            describe_reply(&reply_line)
        ));
    }
    ftp_connection.close_connection(native_context);
    is_deleted
}

/// php-src's `php_stream_ftp_rename()`.
fn rename_ftp_url(
    native_context: &mut dyn NativeContext,
    from_path: &[u8],
    to_path: &[u8],
    rename_options: i64,
    stream_context: Option<ResourceHandle>,
) -> bool {
    let reports_errors = rename_options & REPORT_ERRORS_OPTION != 0;
    let (Some(from_parts), Some(to_parts)) = (parse_url_bytes(from_path), parse_url_bytes(to_path))
    else {
        return false;
    };
    let from_port = i64::from(from_parts.port_part.unwrap_or(0));
    let to_port = i64::from(to_parts.port_part.unwrap_or(0));
    if from_parts.scheme_part.is_none()
        || from_parts.scheme_part != to_parts.scheme_part
        || from_parts.host_part.is_none()
        || from_parts.host_part != to_parts.host_part
        || (from_port != to_port && from_port * to_port != 0 && from_port + to_port != 21)
        || from_parts.path_part.is_none()
        || to_parts.path_part.is_none()
    {
        return false;
    }
    let Some(ftp_connection) =
        connect_ftp_server(native_context, from_path, stream_context.as_ref())
    else {
        if reports_errors {
            native_context.report_warning(&format!(
                "Unable to connect to {}",
                String::from_utf8_lossy(from_parts.host_part.as_deref().unwrap_or_default())
            ));
        }
        return false;
    };
    let mut command_bytes = b"RNFR ".to_vec();
    command_bytes.extend_from_slice(from_parts.path_part.as_deref().unwrap_or_default());
    ftp_connection.send_command(native_context, &command_bytes);
    let (reply_code, reply_line) = ftp_connection.read_result(native_context);
    let is_renamed = if (300..=399).contains(&reply_code) {
        let mut command_bytes = b"RNTO ".to_vec();
        command_bytes.extend_from_slice(to_parts.path_part.as_deref().unwrap_or_default());
        ftp_connection.send_command(native_context, &command_bytes);
        let (reply_code, reply_line) = ftp_connection.read_result(native_context);
        if !is_success_code(reply_code) && reports_errors {
            native_context.report_warning(&format!(
                "Error Renaming file: {}",
                describe_reply(&reply_line)
            ));
        }
        is_success_code(reply_code)
    } else {
        if reports_errors {
            native_context.report_warning(&format!(
                "Error Renaming file: {}",
                describe_reply(&reply_line)
            ));
        }
        false
    };
    ftp_connection.close_connection(native_context);
    is_renamed
}

/// php-src's `php_stream_ftp_mkdir()`.
fn make_ftp_directory(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    _directory_mode: u32,
    mkdir_options: i64,
    stream_context: Option<ResourceHandle>,
) -> bool {
    let reports_errors = mkdir_options & REPORT_ERRORS_OPTION != 0;
    let Some(ftp_connection) =
        connect_ftp_server(native_context, path_bytes, stream_context.as_ref())
    else {
        if reports_errors {
            native_context.report_warning(&format!(
                "Unable to connect to {}",
                String::from_utf8_lossy(path_bytes)
            ));
        }
        return false;
    };
    let directory_path = ftp_connection.get_path().to_vec();
    let mut reply_code;
    if mkdir_options & MKDIR_RECURSIVE_OPTION == 0 {
        ftp_connection.send_path_command(native_context, b"MKD");
        (reply_code, _) = ftp_connection.read_result(native_context);
    } else {
        // The deepest folder that exists, then each one below it.
        let mut cut_index = directory_path.len();
        let mut found_existing = false;
        while let Some(slash_index) = directory_path[..cut_index]
            .iter()
            .rposition(|path_byte| *path_byte == b'/')
        {
            cut_index = slash_index;
            let parent_path: &[u8] = if slash_index == 0 {
                b"/"
            } else {
                &directory_path[..slash_index]
            };
            let mut command_bytes = b"CWD ".to_vec();
            command_bytes.extend_from_slice(parent_path);
            ftp_connection.send_command(native_context, &command_bytes);
            (reply_code, _) = ftp_connection.read_result(native_context);
            if is_success_code(reply_code) {
                found_existing = true;
                break;
            }
        }
        let first_end = if found_existing {
            directory_path[cut_index + 1..]
                .iter()
                .position(|path_byte| *path_byte == b'/')
                .map_or(directory_path.len(), |slash_offset| {
                    cut_index + 1 + slash_offset
                })
        } else {
            cut_index
        };
        let first_path: &[u8] = if first_end == 0 {
            b"/"
        } else {
            &directory_path[..first_end]
        };
        let mut command_bytes = b"MKD ".to_vec();
        command_bytes.extend_from_slice(first_path);
        ftp_connection.send_command(native_context, &command_bytes);
        let reply_line;
        (reply_code, reply_line) = ftp_connection.read_result(native_context);
        let _ = reply_line;
        if is_success_code(reply_code) {
            let mut next_index = first_end;
            while next_index < directory_path.len() {
                let segment_end = directory_path[next_index + 1..]
                    .iter()
                    .position(|path_byte| *path_byte == b'/')
                    .map_or(directory_path.len(), |slash_offset| {
                        next_index + 1 + slash_offset
                    });
                if segment_end > next_index + 1 {
                    let mut command_bytes = b"MKD ".to_vec();
                    command_bytes.extend_from_slice(&directory_path[..segment_end]);
                    ftp_connection.send_command(native_context, &command_bytes);
                    let (segment_code, segment_line) = ftp_connection.read_result(native_context);
                    reply_code = segment_code;
                    if !is_success_code(segment_code) {
                        if reports_errors {
                            native_context.report_warning(&describe_reply(&segment_line));
                        }
                        break;
                    }
                }
                next_index = segment_end;
            }
        }
    }
    ftp_connection.close_connection(native_context);
    is_success_code(reply_code)
}

/// php-src's `php_stream_ftp_rmdir()`.
fn remove_ftp_directory(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    rmdir_options: i64,
    stream_context: Option<ResourceHandle>,
) -> bool {
    let reports_errors = rmdir_options & REPORT_ERRORS_OPTION != 0;
    let Some(ftp_connection) =
        connect_ftp_server(native_context, path_bytes, stream_context.as_ref())
    else {
        if reports_errors {
            native_context.report_warning(&format!(
                "Unable to connect to {}",
                String::from_utf8_lossy(path_bytes)
            ));
        }
        return false;
    };
    ftp_connection.send_path_command(native_context, b"RMD");
    let (reply_code, reply_line) = ftp_connection.read_result(native_context);
    let is_removed = is_success_code(reply_code);
    if !is_removed && reports_errors {
        native_context.report_warning(&describe_reply(&reply_line));
    }
    ftp_connection.close_connection(native_context);
    is_removed
}
