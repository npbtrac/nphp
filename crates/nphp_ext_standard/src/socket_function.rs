//! Socket streams (php-src's `fsock.c` and `streamsfuncs.c`):
//! `fsockopen()`, `pfsockopen()`, `stream_socket_client()`,
//! `stream_socket_server()`, `stream_socket_accept()`,
//! `stream_socket_get_name()`, `stream_socket_shutdown()`,
//! `stream_socket_enable_crypto()`, `stream_socket_pair()`,
//! `stream_socket_recvfrom()`, `stream_socket_sendto()` and
//! `stream_get_transports()`.
//!
//! The sockets themselves are `nphp_ext_api::php_stream::socket_transport`
//! (php-src's `transports.c` and `xp_socket.c`), with the transports the
//! extensions register (openssl's `ssl://` and `tls://`).

use nphp_ext_api::php_stream::socket_transport::{self, TransportFailure};

/// `STREAM_CLIENT_CONNECT` and `STREAM_CLIENT_ASYNC_CONNECT`.
const CLIENT_CONNECT_FLAG: i64 = 4;
const CLIENT_ASYNC_CONNECT_FLAG: i64 = 2;
/// `STREAM_OOB` and `STREAM_PEEK`.
const STREAM_OOB_FLAG: i64 = 1;
const STREAM_PEEK_FLAG: i64 = 2;
use nphp_ext_api::php_stream::{self, PhpStream};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpString, PhpValue,
    make_string_value,
};

/// `fsockopen(string $hostname, int $port = -1, &$error_code = null,
/// &$error_message = null, ?float $timeout = null)`: connects to
/// `hostname:port` (`tcp://` unless the host names another transport).
pub fn run_fsockopen(native_context: &mut dyn NativeContext) -> NativeResult {
    let host_text = native_context.read_string_argument(0);
    let port_number = if native_context.get_argument_count() > 1 {
        native_context.read_int_argument(1)
    } else {
        -1
    };
    let timeout_seconds = read_timeout_argument(native_context, 4);
    let address_bytes = if port_number > 0 {
        let mut address_bytes = host_text.get_byte_slice().to_vec();
        address_bytes.extend_from_slice(format!(":{port_number}").as_bytes());
        address_bytes
    } else {
        host_text.get_byte_slice().to_vec()
    };
    let connect_result = socket_transport::connect_transport(
        native_context,
        &address_bytes,
        socket_transport::make_timeout_duration(timeout_seconds),
        None,
    );
    write_failure_arguments(native_context, connect_result.as_ref().err(), 2);
    match connect_result {
        Ok(resource_handle) => Ok(PhpValue::Resource(resource_handle)),
        Err(transport_failure) => {
            native_context.report_warning(&format!(
                "Unable to connect to {}:{port_number} ({})",
                host_text.convert_to_lossy_text(),
                transport_failure.describe_failure()
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `stream_socket_client(string $address, &$error_code = null,
/// &$error_message = null, ?float $timeout = null, int $flags =
/// STREAM_CLIENT_CONNECT, $context = null)`.
pub fn run_stream_socket_client(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_text = native_context.read_string_argument(0);
    let timeout_seconds = read_timeout_argument(native_context, 3);
    let client_flags = if native_context.get_argument_count() > 4 {
        native_context.read_int_argument(4)
    } else {
        CLIENT_CONNECT_FLAG
    };
    let stream_context = php_stream::read_context_argument(native_context, 5, true)?;
    let connect_result = socket_transport::connect_transport_with_mode(
        native_context,
        address_text.get_byte_slice(),
        socket_transport::make_timeout_duration(timeout_seconds),
        stream_context,
        client_flags & CLIENT_ASYNC_CONNECT_FLAG != 0,
    );
    write_failure_arguments(native_context, connect_result.as_ref().err(), 1);
    match connect_result {
        Ok(resource_handle) => Ok(PhpValue::Resource(resource_handle)),
        Err(transport_failure) => {
            native_context.report_warning(&format!(
                "Unable to connect to {} ({})",
                address_text.convert_to_lossy_text(),
                transport_failure.describe_failure()
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `stream_socket_server(string $address, &$error_code = null,
/// &$error_message = null, int $flags = STREAM_SERVER_BIND |
/// STREAM_SERVER_LISTEN, $context = null)`.
pub fn run_stream_socket_server(native_context: &mut dyn NativeContext) -> NativeResult {
    let address_text = native_context.read_string_argument(0);
    let server_flags = if native_context.get_argument_count() > 3 {
        native_context.read_int_argument(3)
    } else {
        socket_transport::SERVER_BIND_FLAG | socket_transport::SERVER_LISTEN_FLAG
    };
    let stream_context = php_stream::read_context_argument(native_context, 4, true)?;
    let listen_result = socket_transport::listen_transport(
        native_context,
        address_text.get_byte_slice(),
        server_flags,
        stream_context,
    );
    write_failure_arguments(native_context, listen_result.as_ref().err(), 1);
    match listen_result {
        Ok(resource_handle) => Ok(PhpValue::Resource(resource_handle)),
        Err(transport_failure) => {
            native_context.report_warning(&format!(
                "Unable to connect to {} ({})",
                address_text.convert_to_lossy_text(),
                transport_failure.describe_failure()
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `stream_socket_accept($socket, ?float $timeout = null, &$peer_name =
/// null)`: waits for a connection on a server socket.
pub fn run_stream_socket_accept(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "socket")?;
    let timeout_seconds = read_timeout_argument(native_context, 1);
    if !timeout_seconds.is_finite() {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "timeout",
            "must be a finite value",
        ));
    }
    match socket_transport::accept_transport(
        native_context,
        &php_stream,
        socket_transport::make_timeout_duration(timeout_seconds),
    ) {
        Ok((resource_handle, peer_name)) => {
            if native_context.get_argument_count() > 2
                && let Some(peer_name) = peer_name
            {
                native_context
                    .write_reference_argument(2, PhpValue::String(PhpString::from(peer_name)));
            }
            Ok(PhpValue::Resource(resource_handle))
        }
        Err(failure_text) => {
            native_context.report_warning(&format!(
                "Accept failed: {}",
                failure_text.as_deref().unwrap_or("Unknown error")
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `stream_socket_get_name($socket, bool $remote): string|false`.
pub fn run_stream_socket_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "socket")?;
    let is_remote = native_context.read_bool_argument(1);
    let Some(file_descriptor) = php_stream.cast_to_descriptor(native_context, true, true) else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(
        match socket_transport::read_socket_name(file_descriptor, is_remote) {
            Some(socket_name) => make_string_value(socket_name.as_bytes()),
            None => PhpValue::Bool(false),
        },
    )
}

/// `stream_socket_shutdown($stream, int $mode): bool`.
pub fn run_stream_socket_shutdown(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let shutdown_mode = native_context.read_int_argument(1);
    if !(0..=2).contains(&shutdown_mode) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "mode",
            "must be one of STREAM_SHUT_RD, STREAM_SHUT_WR, or STREAM_SHUT_RDWR",
        ));
    }
    let Some(file_descriptor) = php_stream.cast_to_descriptor(native_context, true, true) else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: shuts down the stream's own descriptor.
    let shutdown_status = unsafe { libc::shutdown(file_descriptor, shutdown_mode as i32) };
    Ok(PhpValue::Bool(shutdown_status == 0))
}

/// `stream_socket_enable_crypto($stream, bool $enable, ?int
/// $crypto_method = null, $session_stream = null): int|bool`: true when
/// crypto is on (or off), 0 when a non-blocking handshake needs more,
/// false when it failed.
pub fn run_stream_socket_enable_crypto(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "stream")?;
    let is_enabled = native_context.read_bool_argument(1);
    let method_value = if native_context.get_argument_count() > 2 {
        native_context.read_argument(2).resolve_reference()
    } else {
        PhpValue::Null
    };
    let session_value = if native_context.get_argument_count() > 3 {
        native_context.read_argument(3).resolve_reference()
    } else {
        PhpValue::Null
    };
    if is_enabled {
        let crypto_method = match method_value {
            PhpValue::Null => match find_crypto_method_option(&php_stream) {
                Some(crypto_method) => crypto_method,
                None => {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        3,
                        "crypto_method",
                        "must be specified when enabling encryption",
                    ));
                }
            },
            _ => native_context.read_int_argument(2),
        };
        let session_stream = match &session_value {
            PhpValue::Null => None,
            _ => Some(php_stream::read_stream_argument(native_context, 3, "session_stream")?.1),
        };
        if php_stream.setup_stream_crypto(native_context, crypto_method, session_stream.as_deref())
            < 0
        {
            return Ok(PhpValue::Bool(false));
        }
    }
    Ok(
        match php_stream.enable_stream_crypto(native_context, is_enabled) {
            -1 => PhpValue::Bool(false),
            0 => PhpValue::Int(0),
            _ => PhpValue::Bool(true),
        },
    )
}

/// `stream_socket_pair(int $domain, int $type, int $protocol):
/// array|false`: two connected sockets (`socketpair()`).
pub fn run_stream_socket_pair(native_context: &mut dyn NativeContext) -> NativeResult {
    let socket_domain = native_context.read_int_argument(0) as i32;
    let socket_type = native_context.read_int_argument(1) as i32;
    let socket_protocol = native_context.read_int_argument(2) as i32;
    let mut descriptor_pair = [0_i32; 2];
    // SAFETY: socketpair fills the two descriptors of a valid array.
    let pair_status = unsafe {
        libc::socketpair(
            socket_domain,
            socket_type | libc::SOCK_CLOEXEC,
            socket_protocol,
            descriptor_pair.as_mut_ptr(),
        )
    };
    if pair_status != 0 {
        let error_number = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        native_context.report_warning(&format!(
            "Failed to create sockets: [{error_number}]: {}",
            socket_transport::describe_error_number(error_number)
        ));
        return Ok(PhpValue::Bool(false));
    }
    let socket_timeout = socket_transport::read_socket_timeout(native_context);
    let stream_items = descriptor_pair
        .iter()
        .map(|file_descriptor| {
            PhpValue::Resource(php_stream::create_socket_stream(
                *file_descriptor,
                "generic_socket",
                None,
                socket_timeout,
            ))
        })
        .collect();
    Ok(PhpValue::Array(PhpArray::create_list(stream_items)))
}

/// `stream_socket_recvfrom($socket, int $length, int $flags = 0,
/// &$address = null): string|false`: reads from the socket itself,
/// bypassing the stream's read buffer (`STREAM_PEEK`, `STREAM_OOB`).
pub fn run_stream_socket_recvfrom(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "socket")?;
    let read_length = native_context.read_int_argument(1);
    let recv_flags = read_optional_int_argument(native_context, 2);
    let wants_address = native_context.get_argument_count() > 3;
    if wants_address {
        native_context.write_reference_argument(3, PhpValue::Null);
    }
    if read_length <= 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "length",
            "must be greater than 0",
        ));
    }
    let Some(file_descriptor) = find_socket_descriptor(native_context, &php_stream) else {
        return Ok(PhpValue::Bool(false));
    };
    let mut read_buffer = vec![0_u8; read_length.min(i64::from(i32::MAX)) as usize];
    // SAFETY: a zeroed sockaddr_storage is valid storage for any address.
    let mut address_storage: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut address_length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    // SAFETY: the buffer, the address storage and its length are valid.
    let received_count = unsafe {
        if wants_address {
            libc::recvfrom(
                file_descriptor,
                read_buffer.as_mut_ptr().cast(),
                read_buffer.len(),
                convert_message_flags(recv_flags),
                (&raw mut address_storage).cast::<libc::sockaddr>(),
                &mut address_length,
            )
        } else {
            libc::recv(
                file_descriptor,
                read_buffer.as_mut_ptr().cast(),
                read_buffer.len(),
                convert_message_flags(recv_flags),
            )
        }
    };
    if received_count < 0 {
        return Ok(PhpValue::Bool(false));
    }
    if wants_address {
        let address_text = if address_length == 0 {
            Some(Vec::new())
        } else {
            socket_transport::format_socket_address(&address_storage, address_length)
        };
        if let Some(address_text) = address_text {
            native_context.write_reference_argument(3, make_string_value(&address_text));
        }
    }
    read_buffer.truncate(received_count as usize);
    Ok(make_string_value(&read_buffer))
}

/// `stream_socket_sendto($socket, string $data, int $flags = 0, string
/// $address = ""): int|false`: writes to the socket itself (to
/// `$address` when given); -1 when it can't.
pub fn run_stream_socket_sendto(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "socket")?;
    let data_text = native_context.read_string_argument(1);
    let send_flags = read_optional_int_argument(native_context, 2);
    let target_text = if native_context.get_argument_count() > 3 {
        native_context.read_string_argument(3)
    } else {
        PhpString::from("")
    };
    let mut target_address = None;
    if !target_text.get_byte_slice().is_empty() {
        match socket_transport::parse_network_address(native_context, target_text.get_byte_slice())
        {
            Some(socket_address) => target_address = Some(socket_address),
            None => {
                native_context.report_warning(&format!(
                    "Failed to parse `{}' into a valid network address",
                    target_text.convert_to_lossy_text()
                ));
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    let is_out_of_band = send_flags & STREAM_OOB_FLAG != 0;
    if (is_out_of_band || target_address.is_some()) && php_stream.has_stream_filters() {
        native_context.report_warning(
            "Cannot write OOB data, or data to a targeted address on a filtered stream",
        );
        return Ok(PhpValue::Int(-1));
    }
    let Some(file_descriptor) = find_socket_descriptor(native_context, &php_stream) else {
        return Ok(PhpValue::Int(-1));
    };
    let data_bytes = data_text.get_byte_slice();
    let message_flags = convert_message_flags(send_flags) | libc::MSG_NOSIGNAL;
    // SAFETY: the data and the address are valid for their lengths.
    let sent_count = unsafe {
        match &target_address {
            Some(socket_address) => {
                let (address_storage, address_length) =
                    socket_transport::make_raw_socket_address(socket_address);
                libc::sendto(
                    file_descriptor,
                    data_bytes.as_ptr().cast(),
                    data_bytes.len(),
                    message_flags,
                    (&raw const address_storage).cast::<libc::sockaddr>(),
                    address_length,
                )
            }
            None => libc::send(
                file_descriptor,
                data_bytes.as_ptr().cast(),
                data_bytes.len(),
                message_flags,
            ),
        }
    };
    if sent_count < 0 {
        let error_number = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        native_context.report_warning(&format!(
            "{}\n",
            socket_transport::describe_error_number(error_number)
        ));
        return Ok(PhpValue::Int(-1));
    }
    Ok(PhpValue::Int(sent_count as i64))
}

/// `stream_get_transports(): array`.
pub fn run_stream_get_transports(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(
        socket_transport::collect_transport_names(native_context)
            .iter()
            .map(|transport_name| make_string_value(transport_name))
            .collect(),
    )))
}

/// The descriptor of a socket stream (php-src's socket streams answer
/// `PHP_STREAM_OPTION_XPORT_API`; other streams don't).
fn find_socket_descriptor(
    native_context: &mut dyn NativeContext,
    php_stream: &PhpStream,
) -> Option<i32> {
    if !php_stream
        .describe_meta_data()
        .stream_type
        .contains("socket")
    {
        return None;
    }
    php_stream.cast_to_descriptor(native_context, true, true)
}

/// `STREAM_OOB` and `STREAM_PEEK` as `MSG_OOB` and `MSG_PEEK`.
fn convert_message_flags(stream_flags: i64) -> i32 {
    let mut message_flags = 0;
    if stream_flags & STREAM_OOB_FLAG != 0 {
        message_flags |= libc::MSG_OOB;
    }
    if stream_flags & STREAM_PEEK_FLAG != 0 {
        message_flags |= libc::MSG_PEEK;
    }
    message_flags
}

/// An optional int argument, 0 when it isn't given.
fn read_optional_int_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> i64 {
    if native_context.get_argument_count() > parameter_index {
        native_context.read_int_argument(parameter_index)
    } else {
        0
    }
}

/// The `ssl` context option `crypto_method` of a stream (php-src reads
/// `Z_LVAL_P()` of it: an integer).
fn find_crypto_method_option(php_stream: &PhpStream) -> Option<i64> {
    let context_handle = php_stream.get_context()?;
    let stream_context = context_handle.get_payload::<php_stream::StreamContext>()?;
    match stream_context.find_option(b"ssl", b"crypto_method")? {
        PhpValue::Int(crypto_method) => Some(crypto_method),
        _ => Some(0),
    }
}

/// The timeout argument in seconds: `default_socket_timeout` when it is
/// null or not given.
fn read_timeout_argument(native_context: &mut dyn NativeContext, parameter_index: usize) -> f64 {
    if native_context.get_argument_count() > parameter_index
        && !matches!(
            native_context
                .read_argument(parameter_index)
                .resolve_reference(),
            PhpValue::Null
        )
    {
        return native_context.read_float_argument(parameter_index);
    }
    socket_transport::read_default_timeout_seconds(native_context) as f64
}

/// Sets `$error_code` and `$error_message` (the arguments at
/// `first_index` and the one after), when they were passed.
fn write_failure_arguments(
    native_context: &mut dyn NativeContext,
    transport_failure: Option<&TransportFailure>,
    first_index: usize,
) {
    let (error_code, error_text) = match transport_failure {
        Some(transport_failure) => (
            transport_failure.error_code,
            transport_failure.error_text.as_deref().unwrap_or(""),
        ),
        None => (0, ""),
    };
    if native_context.get_argument_count() > first_index {
        native_context.write_reference_argument(first_index, PhpValue::Int(error_code));
    }
    if native_context.get_argument_count() > first_index + 1 {
        native_context.write_reference_argument(first_index + 1, PhpValue::from(error_text));
    }
}
