//! Socket streams (php-src's `fsock.c`, `streamsfuncs.c` and
//! `main/streams/xp_socket.c`): `fsockopen()`, `pfsockopen()`,
//! `stream_socket_client()`, `stream_socket_server()`,
//! `stream_socket_accept()`, `stream_socket_get_name()` and
//! `stream_socket_shutdown()`, for the `tcp`, `udp` and `unix`
//! transports.
//!
//! A socket is a stream over its descriptor
//! (`php_stream::create_socket_stream`), so the stream functions and
//! `stream_select()` work on it. The `ssl` and `tls` transports are not
//! there yet.

use std::ffi::{CStr, CString};
use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

use nphp_ext_api::php_stream::{self, PhpStream};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeResult, PhpString, PhpValue, make_string_value,
};

/// `STREAM_SERVER_BIND` and `STREAM_SERVER_LISTEN`.
const SERVER_BIND_FLAG: i64 = 4;
const SERVER_LISTEN_FLAG: i64 = 8;

/// The transports nphp has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SocketTransport {
    TcpSocket,
    UdpSocket,
    UnixStream,
    /// `udg://`: a Unix datagram socket.
    UnixDatagram,
}

/// Why a socket couldn't be made: php-src's `error_code` and
/// `error_string` (the code is 0 when no system call failed).
struct SocketFailure {
    error_code: i64,
    error_text: String,
}

impl SocketFailure {
    fn create_message(error_text: String) -> Self {
        Self {
            error_code: 0,
            error_text,
        }
    }

    fn create_from_io(io_error: &io::Error) -> Self {
        let error_code = match (io_error.raw_os_error(), io_error.kind()) {
            (Some(error_code), _) => error_code,
            (None, io::ErrorKind::TimedOut) => libc::ETIMEDOUT,
            (None, _) => libc::EINVAL,
        };
        Self {
            error_code: i64::from(error_code),
            error_text: describe_error_number(error_code),
        }
    }
}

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
    let connect_result = connect_socket(native_context, &address_bytes, timeout_seconds);
    write_failure_arguments(native_context, connect_result.as_ref().err(), 2);
    match connect_result {
        Ok(resource_value) => Ok(resource_value),
        Err(socket_failure) => {
            native_context.report_warning(&format!(
                "Unable to connect to {}:{port_number} ({})",
                host_text.convert_to_lossy_text(),
                socket_failure.error_text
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
    let connect_result = connect_socket(
        native_context,
        address_text.get_byte_slice(),
        timeout_seconds,
    );
    write_failure_arguments(native_context, connect_result.as_ref().err(), 1);
    match connect_result {
        Ok(resource_value) => Ok(resource_value),
        Err(socket_failure) => {
            native_context.report_warning(&format!(
                "Unable to connect to {} ({})",
                address_text.convert_to_lossy_text(),
                socket_failure.error_text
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
        SERVER_BIND_FLAG | SERVER_LISTEN_FLAG
    };
    let listen_result = listen_socket(address_text.get_byte_slice(), server_flags);
    write_failure_arguments(native_context, listen_result.as_ref().err(), 1);
    match listen_result {
        Ok((file_descriptor, stream_type)) => {
            Ok(PhpValue::Resource(php_stream::create_socket_stream(
                file_descriptor,
                stream_type,
                Some(address_text.get_byte_slice().to_vec()),
                read_socket_timeout(native_context),
            )))
        }
        Err(socket_failure) => {
            native_context.report_warning(&format!(
                "Unable to connect to {} ({})",
                address_text.convert_to_lossy_text(),
                socket_failure.error_text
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
    let Some(server_descriptor) = php_stream.cast_to_descriptor(native_context, true, true) else {
        native_context.report_warning("Accept failed: Invalid argument");
        return Ok(PhpValue::Bool(false));
    };
    if !wait_for_descriptor(server_descriptor, libc::POLLIN, timeout_seconds) {
        native_context.report_warning(&format!(
            "Accept failed: {}",
            describe_error_number(libc::ETIMEDOUT)
        ));
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: accepts on the stream's own descriptor; the new descriptor
    // goes to the new stream.
    let client_descriptor = unsafe {
        libc::accept4(
            server_descriptor,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            libc::SOCK_CLOEXEC,
        )
    };
    if client_descriptor < 0 {
        let io_error = io::Error::last_os_error();
        native_context.report_warning(&format!(
            "Accept failed: {}",
            SocketFailure::create_from_io(&io_error).error_text
        ));
        return Ok(PhpValue::Bool(false));
    }
    if native_context.get_argument_count() > 2 {
        let peer_value = match read_socket_name(client_descriptor, true) {
            Some(peer_name) => PhpValue::String(PhpString::from(peer_name)),
            None => PhpValue::Null,
        };
        native_context.write_reference_argument(2, peer_value);
    }
    let stream_type = read_stream_type(&php_stream);
    Ok(PhpValue::Resource(php_stream::create_socket_stream(
        client_descriptor,
        stream_type,
        None,
        read_socket_timeout(native_context),
    )))
}

/// `stream_socket_get_name($socket, bool $remote): string|false`.
pub fn run_stream_socket_get_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, php_stream) = php_stream::read_stream_argument(native_context, 0, "socket")?;
    let is_remote = native_context.read_bool_argument(1);
    let Some(file_descriptor) = php_stream.cast_to_descriptor(native_context, true, true) else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(match read_socket_name(file_descriptor, is_remote) {
        Some(socket_name) => make_string_value(socket_name.as_bytes()),
        None => PhpValue::Bool(false),
    })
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
    let Some(file_descriptor) = php_stream.cast_to_descriptor(native_context, false, true) else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: shuts down the stream's own descriptor.
    let shutdown_status = unsafe { libc::shutdown(file_descriptor, shutdown_mode as i32) };
    Ok(PhpValue::Bool(shutdown_status == 0))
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
    native_context
        .read_ini_value("default_socket_timeout")
        .and_then(|setting_value| setting_value.convert_to_lossy_text().trim().parse().ok())
        .unwrap_or(60.0)
}

/// A new socket's read and write timeout (php-src's `sock->timeout`):
/// `default_socket_timeout` in whole seconds, as php-src's long setting
/// reads it; below zero waits forever.
fn read_socket_timeout(native_context: &mut dyn NativeContext) -> Option<Duration> {
    let timeout_seconds = native_context
        .read_ini_value("default_socket_timeout")
        .map_or(60, |setting_value| {
            setting_value
                .convert_to_lossy_text()
                .trim()
                .parse::<f64>()
                .map_or(0, |timeout_value| timeout_value as i64)
        });
    php_stream::make_socket_duration(timeout_seconds, 0)
}

/// Sets `$error_code` and `$error_message` (the arguments at
/// `first_index` and the one after), when they were passed.
fn write_failure_arguments(
    native_context: &mut dyn NativeContext,
    socket_failure: Option<&SocketFailure>,
    first_index: usize,
) {
    let (error_code, error_text) = match socket_failure {
        Some(socket_failure) => (
            socket_failure.error_code,
            socket_failure.error_text.as_str(),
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

/// The transport an address names and the rest of it (php-src's
/// `php_stream_xport_create()`: `tcp` when it names none).
fn split_transport(address_bytes: &[u8]) -> Result<(SocketTransport, &[u8]), SocketFailure> {
    let Some(separator_index) = address_bytes
        .windows(3)
        .position(|window_bytes| window_bytes == b"://")
    else {
        return Ok((SocketTransport::TcpSocket, address_bytes));
    };
    let transport_name = &address_bytes[..separator_index];
    let rest_bytes = &address_bytes[separator_index + 3..];
    let socket_transport = match transport_name.to_ascii_lowercase().as_slice() {
        b"tcp" => SocketTransport::TcpSocket,
        b"udp" => SocketTransport::UdpSocket,
        b"unix" => SocketTransport::UnixStream,
        b"udg" => SocketTransport::UnixDatagram,
        _ => {
            return Err(SocketFailure::create_message(format!(
                "Unable to find the socket transport \"{}\" - did you forget to enable it when you configured PHP?",
                String::from_utf8_lossy(transport_name)
            )));
        }
    };
    Ok((socket_transport, rest_bytes))
}

/// php-src's `php_network_parse_network_address_with_port()`: the host
/// and the port of `host:port` or `[ipv6]:port`.
fn parse_host_port(address_bytes: &[u8]) -> Result<(String, u16), SocketFailure> {
    let address_text = String::from_utf8_lossy(address_bytes).into_owned();
    if let Some(bracket_rest) = address_text.strip_prefix('[')
        && address_text.len() > 1
    {
        let Some((host_text, port_rest)) = bracket_rest.split_once(']') else {
            return Err(SocketFailure::create_message(format!(
                "Failed to parse IPv6 address \"{address_text}\""
            )));
        };
        let Some(port_text) = port_rest.strip_prefix(':') else {
            return Err(SocketFailure::create_message(format!(
                "Failed to parse IPv6 address \"{address_text}\""
            )));
        };
        return Ok((host_text.to_string(), parse_port_number(port_text)));
    }
    // The first colon, but not as the last byte (php-src looks for it in
    // all but the last byte).
    let colon_index = address_text
        .bytes()
        .take(address_text.len().saturating_sub(1))
        .position(|address_byte| address_byte == b':');
    match colon_index {
        Some(colon_index) => Ok((
            address_text[..colon_index].to_string(),
            parse_port_number(&address_text[colon_index + 1..]),
        )),
        None => Err(SocketFailure::create_message(format!(
            "Failed to parse address \"{address_text}\""
        ))),
    }
}

/// `atoi()` of the port, as php-src reads it.
fn parse_port_number(port_text: &str) -> u16 {
    let digit_text: String = port_text
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digit_text.parse::<i64>().unwrap_or(0) as u16
}

/// The addresses a host has, or php-src's
/// "php_network_getaddresses: getaddrinfo for x failed: ..." (which it
/// also reports as a warning).
fn resolve_host_addresses(
    native_context: &mut dyn NativeContext,
    host_text: &str,
    port_number: u16,
    socket_type: i32,
) -> Result<Vec<SocketAddr>, SocketFailure> {
    if let Ok(ip_address) = host_text.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip_address, port_number)]);
    }
    if let Ok(address_iterator) = (host_text, port_number).to_socket_addrs() {
        let address_items: Vec<SocketAddr> = address_iterator.collect();
        if !address_items.is_empty() {
            return Ok(address_items);
        }
    }
    let failure_text = format!(
        "php_network_getaddresses: getaddrinfo for {host_text} failed: {}",
        describe_lookup_failure(host_text, socket_type)
    );
    native_context.report_warning(&failure_text);
    Err(SocketFailure::create_message(failure_text))
}

/// `gai_strerror()` of looking the host up again.
fn describe_lookup_failure(host_text: &str, socket_type: i32) -> String {
    let Ok(host_name) = CString::new(host_text) else {
        return "Name or service not known".to_string();
    };
    // SAFETY: a zeroed addrinfo is a valid empty hint.
    let mut lookup_hint: libc::addrinfo = unsafe { std::mem::zeroed() };
    lookup_hint.ai_family = libc::AF_UNSPEC;
    lookup_hint.ai_socktype = socket_type;
    let mut lookup_result: *mut libc::addrinfo = std::ptr::null_mut();
    // SAFETY: the name and hint are valid; the result is freed below.
    let lookup_status = unsafe {
        libc::getaddrinfo(
            host_name.as_ptr(),
            std::ptr::null(),
            &lookup_hint,
            &mut lookup_result,
        )
    };
    if lookup_status == 0 {
        // SAFETY: getaddrinfo gave this list.
        unsafe { libc::freeaddrinfo(lookup_result) };
        return "Name or service not known".to_string();
    }
    // SAFETY: gai_strerror gives a static string.
    unsafe { CStr::from_ptr(libc::gai_strerror(lookup_status)) }
        .to_string_lossy()
        .into_owned()
}

/// Connects a client socket and makes its stream.
fn connect_socket(
    native_context: &mut dyn NativeContext,
    address_bytes: &[u8],
    timeout_seconds: f64,
) -> Result<PhpValue, SocketFailure> {
    let (socket_transport, rest_bytes) = split_transport(address_bytes)?;
    let connect_timeout = make_duration(timeout_seconds);
    let (file_descriptor, stream_type) = match socket_transport {
        SocketTransport::UnixStream => {
            let unix_stream =
                UnixStream::connect(std::ffi::OsStr::new(&*String::from_utf8_lossy(rest_bytes)))
                    .map_err(|io_error| SocketFailure::create_from_io(&io_error))?;
            (unix_stream.into_raw_fd(), "unix_socket")
        }
        SocketTransport::UnixDatagram => {
            let datagram_socket = std::os::unix::net::UnixDatagram::unbound()
                .map_err(|io_error| SocketFailure::create_from_io(&io_error))?;
            datagram_socket
                .connect(std::ffi::OsStr::new(&*String::from_utf8_lossy(rest_bytes)))
                .map_err(|io_error| SocketFailure::create_from_io(&io_error))?;
            (datagram_socket.into_raw_fd(), "udg_socket")
        }
        SocketTransport::TcpSocket | SocketTransport::UdpSocket => {
            let (host_text, port_number) = parse_host_port(rest_bytes)?;
            let socket_type = if socket_transport == SocketTransport::TcpSocket {
                libc::SOCK_STREAM
            } else {
                libc::SOCK_DGRAM
            };
            let address_items =
                resolve_host_addresses(native_context, &host_text, port_number, socket_type)?;
            let mut last_failure = None;
            let mut connected_socket = None;
            for socket_address in address_items {
                let connect_result = if socket_transport == SocketTransport::TcpSocket {
                    match connect_timeout {
                        Some(connect_timeout) => {
                            TcpStream::connect_timeout(&socket_address, connect_timeout)
                        }
                        None => TcpStream::connect(socket_address),
                    }
                    .map(|tcp_stream| (tcp_stream.into_raw_fd(), "tcp_socket/ssl"))
                } else {
                    let local_address: SocketAddr = if socket_address.is_ipv4() {
                        ([0, 0, 0, 0], 0).into()
                    } else {
                        (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
                    };
                    UdpSocket::bind(local_address).and_then(|udp_socket| {
                        udp_socket.connect(socket_address)?;
                        Ok((udp_socket.into_raw_fd(), "udp_socket"))
                    })
                };
                match connect_result {
                    Ok(socket_item) => {
                        connected_socket = Some(socket_item);
                        break;
                    }
                    Err(io_error) => last_failure = Some(SocketFailure::create_from_io(&io_error)),
                }
            }
            match connected_socket {
                Some(socket_item) => socket_item,
                None => {
                    return Err(last_failure.unwrap_or_else(|| {
                        SocketFailure::create_message("Unknown error".to_string())
                    }));
                }
            }
        }
    };
    Ok(PhpValue::Resource(php_stream::create_socket_stream(
        file_descriptor,
        stream_type,
        Some(address_bytes.to_vec()),
        read_socket_timeout(native_context),
    )))
}

/// Binds (and listens on) a server socket: its descriptor and stream
/// type.
fn listen_socket(
    address_bytes: &[u8],
    server_flags: i64,
) -> Result<(i32, &'static str), SocketFailure> {
    let (socket_transport, rest_bytes) = split_transport(address_bytes)?;
    let map_io = |io_error: io::Error| SocketFailure::create_from_io(&io_error);
    match socket_transport {
        SocketTransport::UnixStream => {
            let socket_path = String::from_utf8_lossy(rest_bytes).into_owned();
            let unix_listener = UnixListener::bind(&socket_path).map_err(map_io)?;
            Ok((unix_listener.into_raw_fd(), "unix_socket"))
        }
        SocketTransport::UnixDatagram => {
            let socket_path = String::from_utf8_lossy(rest_bytes).into_owned();
            let datagram_socket =
                std::os::unix::net::UnixDatagram::bind(&socket_path).map_err(map_io)?;
            Ok((datagram_socket.into_raw_fd(), "udg_socket"))
        }
        SocketTransport::TcpSocket | SocketTransport::UdpSocket => {
            let (host_text, port_number) = parse_host_port(rest_bytes)?;
            let socket_address = match host_text.parse::<IpAddr>() {
                Ok(ip_address) => SocketAddr::new(ip_address, port_number),
                Err(_) => (host_text.as_str(), port_number)
                    .to_socket_addrs()
                    .ok()
                    .and_then(|mut address_iterator| address_iterator.next())
                    .ok_or_else(|| {
                        SocketFailure::create_message(format!(
                            "php_network_getaddresses: getaddrinfo for {host_text} failed: Name or service not known"
                        ))
                    })?,
            };
            if socket_transport == SocketTransport::UdpSocket {
                let udp_socket = UdpSocket::bind(socket_address).map_err(map_io)?;
                return Ok((udp_socket.into_raw_fd(), "udp_socket"));
            }
            let tcp_listener = TcpListener::bind(socket_address).map_err(map_io)?;
            if server_flags & SERVER_LISTEN_FLAG == 0 {
                // Bound only: php-src listens only when asked.
                let file_descriptor = tcp_listener.as_raw_fd();
                std::mem::forget(tcp_listener);
                return Ok((file_descriptor, "tcp_socket/ssl"));
            }
            Ok((tcp_listener.into_raw_fd(), "tcp_socket/ssl"))
        }
    }
}

/// Waits until the descriptor is ready for `poll_events`, at most
/// `timeout_seconds` (forever when negative).
fn wait_for_descriptor(file_descriptor: i32, poll_events: i16, timeout_seconds: f64) -> bool {
    let mut poll_entry = libc::pollfd {
        fd: file_descriptor,
        events: poll_events,
        revents: 0,
    };
    let timeout_millis = if timeout_seconds < 0.0 {
        -1
    } else {
        (timeout_seconds * 1000.0).min(f64::from(i32::MAX)) as i32
    };
    loop {
        // SAFETY: polls one valid entry.
        let poll_status = unsafe { libc::poll(&mut poll_entry, 1, timeout_millis) };
        if poll_status < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        return poll_status > 0;
    }
}

/// The local or the peer's name of a socket, as php-src writes it
/// (`127.0.0.1:80`, `[::1]:80`, or a Unix socket's path).
fn read_socket_name(file_descriptor: i32, is_remote: bool) -> Option<String> {
    // SAFETY: a zeroed sockaddr_storage is valid storage for any address.
    let mut address_storage: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut address_length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    let storage_pointer = (&raw mut address_storage).cast::<libc::sockaddr>();
    // SAFETY: the storage and its length are valid.
    let name_status = unsafe {
        if is_remote {
            libc::getpeername(file_descriptor, storage_pointer, &mut address_length)
        } else {
            libc::getsockname(file_descriptor, storage_pointer, &mut address_length)
        }
    };
    if name_status != 0 {
        return None;
    }
    match i32::from(address_storage.ss_family) {
        libc::AF_INET => {
            // SAFETY: the family says the storage holds a sockaddr_in.
            let inet_address =
                unsafe { &*(&raw const address_storage).cast::<libc::sockaddr_in>() };
            let ip_address = std::net::Ipv4Addr::from(u32::from_be(inet_address.sin_addr.s_addr));
            Some(format!(
                "{ip_address}:{}",
                u16::from_be(inet_address.sin_port)
            ))
        }
        libc::AF_INET6 => {
            // SAFETY: the family says the storage holds a sockaddr_in6.
            let inet_address =
                unsafe { &*(&raw const address_storage).cast::<libc::sockaddr_in6>() };
            let ip_address = std::net::Ipv6Addr::from(inet_address.sin6_addr.s6_addr);
            Some(format!(
                "[{ip_address}]:{}",
                u16::from_be(inet_address.sin6_port)
            ))
        }
        libc::AF_UNIX => {
            // SAFETY: the family says the storage holds a sockaddr_un.
            let unix_address =
                unsafe { &*(&raw const address_storage).cast::<libc::sockaddr_un>() };
            let path_bytes: Vec<u8> = unix_address
                .sun_path
                .iter()
                .take_while(|path_char| **path_char != 0)
                .map(|path_char| *path_char as u8)
                .collect();
            if path_bytes.is_empty() {
                return None;
            }
            Some(String::from_utf8_lossy(&path_bytes).into_owned())
        }
        _ => None,
    }
}

/// The stream type a server socket's accepted connections get.
fn read_stream_type(php_stream: &PhpStream) -> &'static str {
    php_stream.describe_meta_data().stream_type
}

/// A timeout in seconds as a duration; `None` (no limit) when negative.
fn make_duration(timeout_seconds: f64) -> Option<Duration> {
    if timeout_seconds < 0.0 || !timeout_seconds.is_finite() {
        return None;
    }
    // `connect_timeout()` refuses a zero duration.
    Some(Duration::from_secs_f64(timeout_seconds.max(0.000_001)))
}

/// `strerror()` of an error number.
fn describe_error_number(error_number: i32) -> String {
    // SAFETY: strerror gives a valid string for any number.
    unsafe { CStr::from_ptr(libc::strerror(error_number)) }
        .to_string_lossy()
        .into_owned()
}
