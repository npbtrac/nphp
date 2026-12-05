//! Socket streams (php-src's `fsock.c` and `streamsfuncs.c`):
//! `fsockopen()`, `pfsockopen()`, `stream_socket_client()`,
//! `stream_socket_server()`, `stream_socket_accept()`,
//! `stream_socket_get_name()`, `stream_socket_shutdown()`,
//! `stream_socket_enable_crypto()` and `stream_get_transports()`.
//!
//! The sockets themselves are `nphp_ext_api::php_stream::socket_transport`
//! (php-src's `transports.c` and `xp_socket.c`), with the transports the
//! extensions register (openssl's `ssl://` and `tls://`).

use nphp_ext_api::php_stream::socket_transport::{self, TransportFailure};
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
    let stream_context = php_stream::read_context_argument(native_context, 5, true)?;
    let connect_result = socket_transport::connect_transport(
        native_context,
        address_text.get_byte_slice(),
        socket_transport::make_timeout_duration(timeout_seconds),
        stream_context,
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

/// `stream_get_transports(): array`.
pub fn run_stream_get_transports(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(
        socket_transport::collect_transport_names(native_context)
            .iter()
            .map(|transport_name| make_string_value(transport_name))
            .collect(),
    )))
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
