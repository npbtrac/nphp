//! Socket transports (php-src's `main/streams/transports.c` and
//! `xp_socket.c`): the sockets `stream_socket_client()`, `fsockopen()`,
//! `stream_socket_server()` and the `http://` and `ftp://` wrappers make,
//! for the `tcp`, `udp`, `unix` and `udg` transports and the ones an
//! extension registers ([`NativeTransportEntry`]: openssl's `ssl`, `tls`,
//! `tlsv1.x` and its `tcp`), whose sockets have a crypto layer.

use std::ffi::{CStr, CString};
use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::rc::Rc;
use std::time::Duration;

use nphp_runtime::ResourceHandle;

use super::socket_crypto::{NativeTransportEntry, SocketCryptoLayer};
use super::{PhpStream, StreamRegistry, create_crypto_socket_stream, read_stream_registry};
use crate::{NativeContext, NativeContextShortcut};

/// `STREAM_SERVER_BIND` and `STREAM_SERVER_LISTEN`.
pub const SERVER_BIND_FLAG: i64 = 4;
pub const SERVER_LISTEN_FLAG: i64 = 8;

/// The transports php-src's core registers, in its order.
const BUILTIN_TRANSPORT_ITEMS: [&str; 4] = ["tcp", "udp", "unix", "udg"];

/// Why a transport couldn't be made: php-src's `error_code` and
/// `error_string` (the code is 0 when no system call failed, and the text
/// is `None` when php-src leaves it unset: "Unknown error").
pub struct TransportFailure {
    pub error_code: i64,
    pub error_text: Option<String>,
}

impl TransportFailure {
    fn create_message(error_text: String) -> Self {
        Self {
            error_code: 0,
            error_text: Some(error_text),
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
            error_text: Some(describe_error_number(error_code)),
        }
    }

    /// The text php-src's warnings show ("Unknown error" when unset).
    pub fn describe_failure(&self) -> &str {
        self.error_text.as_deref().unwrap_or("Unknown error")
    }
}

/// The transports of nphp's core.
#[derive(Clone, Copy)]
enum SocketTransport {
    /// `tcp://` or an extension's transport (a TCP socket with a crypto
    /// layer).
    TcpSocket(Option<&'static NativeTransportEntry>),
    UdpSocket,
    UnixStream,
    /// `udg://`: a Unix datagram socket.
    UnixDatagram,
}

/// Registers an extension's transports (php-src's
/// `php_stream_xport_register()`): a name already there (`tcp`) is taken
/// over in its place.
pub(super) fn register_transport_items(
    stream_registry: &mut StreamRegistry,
    transport_entry_items: &'static [NativeTransportEntry],
) {
    for transport_entry in transport_entry_items {
        match stream_registry
            .transport_items
            .iter_mut()
            .find(|registered_entry| {
                registered_entry.transport_name == transport_entry.transport_name
            }) {
            Some(registered_entry) => *registered_entry = transport_entry,
            None => stream_registry.transport_items.push(transport_entry),
        }
    }
}

/// `stream_get_transports()`: the core's transports, then the ones the
/// extensions added.
pub fn collect_transport_names(native_context: &mut dyn NativeContext) -> Vec<Vec<u8>> {
    let mut name_items: Vec<Vec<u8>> = BUILTIN_TRANSPORT_ITEMS
        .iter()
        .map(|transport_name| transport_name.as_bytes().to_vec())
        .collect();
    for transport_entry in &read_stream_registry(native_context).transport_items {
        let transport_name = transport_entry.transport_name.as_bytes();
        if !name_items
            .iter()
            .any(|name_item| name_item == transport_name)
        {
            name_items.push(transport_name.to_vec());
        }
    }
    name_items
}

/// Whether an extension registered `transport_name` (the `https://`
/// wrapper needs `ssl`).
pub fn has_transport(native_context: &mut dyn NativeContext, transport_name: &str) -> bool {
    read_stream_registry(native_context)
        .transport_items
        .iter()
        .any(|transport_entry| transport_entry.transport_name == transport_name)
}

/// php-src's `php_stream_xport_create()` for a client
/// (`STREAM_XPORT_CLIENT | STREAM_XPORT_CONNECT`): connects to `address`
/// (`tcp://` when it names no transport), waiting at most
/// `connect_timeout` (`None`: forever), and turns crypto on when the
/// transport does (`ssl://`). The stream gets `stream_context`.
pub fn connect_transport(
    native_context: &mut dyn NativeContext,
    address_bytes: &[u8],
    connect_timeout: Option<Duration>,
    stream_context: Option<ResourceHandle>,
) -> Result<ResourceHandle, TransportFailure> {
    let (socket_transport, transport_name, rest_bytes) =
        split_transport(native_context, address_bytes)?;
    let crypto_layer = make_crypto_layer(
        native_context,
        socket_transport,
        transport_name,
        rest_bytes,
        stream_context.as_ref(),
        connect_timeout,
    )?;
    let (file_descriptor, stream_type) = connect_socket(
        native_context,
        socket_transport,
        rest_bytes,
        connect_timeout,
    )?;
    let resource_handle = create_crypto_socket_stream(
        file_descriptor,
        stream_type,
        Some(address_bytes.to_vec()),
        read_socket_timeout(native_context),
        crypto_layer,
    );
    let php_stream =
        PhpStream::find_resource_stream(&resource_handle).expect("the stream was just made");
    if let Some(stream_context) = stream_context {
        php_stream.set_context(stream_context);
    }
    // php-src's openssl `STREAM_XPORT_OP_CONNECT`: an `ssl://` socket
    // turns crypto on as soon as it is connected.
    if let Some(crypto_method) = php_stream.find_connect_method()
        && (php_stream.setup_stream_crypto(native_context, crypto_method, None) < 0
            || php_stream.enable_stream_crypto(native_context, true) < 0)
    {
        native_context.report_warning("Failed to enable crypto");
        php_stream.close_stream(native_context);
        return Err(TransportFailure {
            error_code: 0,
            error_text: None,
        });
    }
    Ok(resource_handle)
}

/// php-src's `php_stream_xport_create()` for a server: binds (and listens
/// on, with `STREAM_SERVER_LISTEN`) `address`.
pub fn listen_transport(
    native_context: &mut dyn NativeContext,
    address_bytes: &[u8],
    server_flags: i64,
    stream_context: Option<ResourceHandle>,
) -> Result<ResourceHandle, TransportFailure> {
    let (socket_transport, transport_name, rest_bytes) =
        split_transport(native_context, address_bytes)?;
    let crypto_layer = make_crypto_layer(
        native_context,
        socket_transport,
        transport_name,
        rest_bytes,
        stream_context.as_ref(),
        None,
    )?;
    let (file_descriptor, stream_type) = listen_socket(socket_transport, rest_bytes, server_flags)?;
    let resource_handle = create_crypto_socket_stream(
        file_descriptor,
        stream_type,
        Some(address_bytes.to_vec()),
        read_socket_timeout(native_context),
        crypto_layer,
    );
    if let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) {
        if let Some(stream_context) = stream_context {
            php_stream.set_context(stream_context);
        }
        if server_flags & SERVER_LISTEN_FLAG != 0 {
            php_stream.mark_listening_socket();
        }
    }
    Ok(resource_handle)
}

/// php-src's `php_stream_xport_accept()`: waits (at most
/// `accept_timeout`, `None`: forever) for a connection on a server socket;
/// the new stream and the peer's name, or why it failed ("Cannot enable
/// crypto" when a TLS server's handshake failed).
pub fn accept_transport(
    native_context: &mut dyn NativeContext,
    server_stream: &Rc<PhpStream>,
    accept_timeout: Option<Duration>,
) -> Result<(ResourceHandle, Option<String>), Option<String>> {
    let Some(server_descriptor) = server_stream.cast_to_descriptor(native_context, true, true)
    else {
        return Err(Some(describe_error_number(libc::EINVAL)));
    };
    if !wait_for_descriptor(server_descriptor, libc::POLLIN, accept_timeout) {
        return Err(Some(describe_error_number(libc::ETIMEDOUT)));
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
        return Err(TransportFailure::create_from_io(&io_error).error_text);
    }
    let peer_name = read_socket_name(client_descriptor, true);
    let meta_data = server_stream.describe_meta_data();
    let crypto_layer = server_stream.create_accepted_layer();
    let resource_handle = create_crypto_socket_stream(
        client_descriptor,
        meta_data.stream_type,
        None,
        server_stream.read_socket_timeout_setting(),
        crypto_layer,
    );
    let client_stream =
        PhpStream::find_resource_stream(&resource_handle).expect("the stream was just made");
    if let Some(stream_context) = server_stream.get_context() {
        client_stream.set_context(stream_context);
    }
    if let Some(crypto_method) = client_stream.find_connect_method()
        && (client_stream.setup_stream_crypto(native_context, crypto_method, None) < 0
            || client_stream.enable_stream_crypto(native_context, true) < 0)
    {
        native_context.report_warning("Failed to enable crypto");
        client_stream.close_stream(native_context);
        return Err(Some("Cannot enable crypto".to_string()));
    }
    Ok((resource_handle, peer_name))
}

/// The transport an address names and the rest of it (php-src's
/// `php_stream_xport_create()`: a name of letters, digits, `+`, `-` and
/// `.` before `://`, `tcp` when there is none).
fn split_transport<'address>(
    native_context: &mut dyn NativeContext,
    address_bytes: &'address [u8],
) -> Result<(SocketTransport, &'address [u8], &'address [u8]), TransportFailure> {
    let name_length = address_bytes
        .iter()
        .take_while(|address_byte| {
            address_byte.is_ascii_alphanumeric() || matches!(address_byte, b'+' | b'-' | b'.')
        })
        .count();
    let (transport_name, rest_bytes) =
        if name_length > 1 && address_bytes[name_length..].starts_with(b"://") {
            (
                &address_bytes[..name_length],
                &address_bytes[name_length + 3..],
            )
        } else {
            (&b"tcp"[..], address_bytes)
        };
    let registered_entry = read_stream_registry(native_context)
        .transport_items
        .iter()
        .copied()
        .find(|transport_entry| transport_entry.transport_name.as_bytes() == transport_name);
    let socket_transport = match (registered_entry, transport_name) {
        (Some(transport_entry), _) => SocketTransport::TcpSocket(Some(transport_entry)),
        (None, b"tcp") => SocketTransport::TcpSocket(None),
        (None, b"udp") => SocketTransport::UdpSocket,
        (None, b"unix") => SocketTransport::UnixStream,
        (None, b"udg") => SocketTransport::UnixDatagram,
        _ => {
            let shown_name = &transport_name[..transport_name.len().min(31)];
            return Err(TransportFailure::create_message(format!(
                "Unable to find the socket transport \"{}\" - did you forget to enable it when you configured PHP?",
                String::from_utf8_lossy(shown_name)
            )));
        }
    };
    Ok((socket_transport, transport_name, rest_bytes))
}

/// The crypto layer of a socket of a registered transport (php-src's
/// transport factory); a failure has no text ("Unknown error").
fn make_crypto_layer(
    native_context: &mut dyn NativeContext,
    socket_transport: SocketTransport,
    transport_name: &[u8],
    rest_bytes: &[u8],
    stream_context: Option<&ResourceHandle>,
    connect_timeout: Option<Duration>,
) -> Result<Option<Box<dyn SocketCryptoLayer>>, TransportFailure> {
    let SocketTransport::TcpSocket(Some(transport_entry)) = socket_transport else {
        return Ok(None);
    };
    match (transport_entry.create_crypto_layer)(
        native_context,
        transport_name,
        rest_bytes,
        stream_context,
        connect_timeout,
    ) {
        Some(crypto_layer) => Ok(Some(crypto_layer)),
        None => Err(TransportFailure {
            error_code: 0,
            error_text: None,
        }),
    }
}

/// php-src's `php_network_parse_network_address_with_port()`: the host
/// and the port of `host:port` or `[ipv6]:port`.
fn parse_host_port(address_bytes: &[u8]) -> Result<(String, u16), TransportFailure> {
    let address_text = String::from_utf8_lossy(address_bytes).into_owned();
    if let Some(bracket_rest) = address_text.strip_prefix('[')
        && address_text.len() > 1
    {
        let Some((host_text, port_rest)) = bracket_rest.split_once(']') else {
            return Err(TransportFailure::create_message(format!(
                "Failed to parse IPv6 address \"{address_text}\""
            )));
        };
        let Some(port_text) = port_rest.strip_prefix(':') else {
            return Err(TransportFailure::create_message(format!(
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
        None => Err(TransportFailure::create_message(format!(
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
) -> Result<Vec<SocketAddr>, TransportFailure> {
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
    Err(TransportFailure::create_message(failure_text))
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

/// Connects a client socket: its descriptor and stream type.
fn connect_socket(
    native_context: &mut dyn NativeContext,
    socket_transport: SocketTransport,
    rest_bytes: &[u8],
    connect_timeout: Option<Duration>,
) -> Result<(i32, &'static str), TransportFailure> {
    let map_io = |io_error: io::Error| TransportFailure::create_from_io(&io_error);
    match socket_transport {
        SocketTransport::UnixStream => {
            let unix_stream =
                UnixStream::connect(std::ffi::OsStr::new(&*String::from_utf8_lossy(rest_bytes)))
                    .map_err(map_io)?;
            Ok((unix_stream.into_raw_fd(), "unix_socket"))
        }
        SocketTransport::UnixDatagram => {
            let datagram_socket = std::os::unix::net::UnixDatagram::unbound().map_err(map_io)?;
            datagram_socket
                .connect(std::ffi::OsStr::new(&*String::from_utf8_lossy(rest_bytes)))
                .map_err(map_io)?;
            Ok((datagram_socket.into_raw_fd(), "udg_socket"))
        }
        SocketTransport::TcpSocket(_) | SocketTransport::UdpSocket => {
            let (host_text, port_number) = parse_host_port(rest_bytes)?;
            let is_tcp = matches!(socket_transport, SocketTransport::TcpSocket(_));
            let socket_type = if is_tcp {
                libc::SOCK_STREAM
            } else {
                libc::SOCK_DGRAM
            };
            let address_items =
                resolve_host_addresses(native_context, &host_text, port_number, socket_type)?;
            let mut last_failure = None;
            for socket_address in address_items {
                let connect_result = if is_tcp {
                    match connect_timeout {
                        // `connect_timeout()` refuses a zero duration.
                        Some(connect_timeout) => TcpStream::connect_timeout(
                            &socket_address,
                            connect_timeout.max(Duration::from_micros(1)),
                        ),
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
                    Ok(socket_item) => return Ok(socket_item),
                    Err(io_error) => {
                        last_failure = Some(TransportFailure::create_from_io(&io_error))
                    }
                }
            }
            Err(last_failure
                .unwrap_or_else(|| TransportFailure::create_message("Unknown error".to_string())))
        }
    }
}

/// Binds (and listens on) a server socket: its descriptor and stream
/// type.
fn listen_socket(
    socket_transport: SocketTransport,
    rest_bytes: &[u8],
    server_flags: i64,
) -> Result<(i32, &'static str), TransportFailure> {
    let map_io = |io_error: io::Error| TransportFailure::create_from_io(&io_error);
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
        SocketTransport::TcpSocket(_) | SocketTransport::UdpSocket => {
            let (host_text, port_number) = parse_host_port(rest_bytes)?;
            let socket_address = match host_text.parse::<IpAddr>() {
                Ok(ip_address) => SocketAddr::new(ip_address, port_number),
                Err(_) => (host_text.as_str(), port_number)
                    .to_socket_addrs()
                    .ok()
                    .and_then(|mut address_iterator| address_iterator.next())
                    .ok_or_else(|| {
                        TransportFailure::create_message(format!(
                            "php_network_getaddresses: getaddrinfo for {host_text} failed: Name or service not known"
                        ))
                    })?,
            };
            if matches!(socket_transport, SocketTransport::UdpSocket) {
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

/// A new socket's read and write timeout (php-src's `sock->timeout`):
/// `default_socket_timeout` in whole seconds, as php-src's long setting
/// reads it; below zero waits forever.
pub fn read_socket_timeout(native_context: &mut dyn NativeContext) -> Option<Duration> {
    super::make_socket_duration(read_default_timeout_seconds(native_context), 0)
}

/// `default_socket_timeout` in whole seconds (php-src's
/// `FG(default_socket_timeout)`).
pub fn read_default_timeout_seconds(native_context: &mut dyn NativeContext) -> i64 {
    native_context
        .read_ini_value("default_socket_timeout")
        .map_or(60, |setting_value| {
            setting_value
                .convert_to_lossy_text()
                .trim()
                .parse::<f64>()
                .map_or(0, |timeout_value| timeout_value as i64)
        })
}

/// Waits until the descriptor is ready for `poll_events`, at most
/// `wait_timeout` (`None`: forever).
fn wait_for_descriptor(
    file_descriptor: i32,
    poll_events: i16,
    wait_timeout: Option<Duration>,
) -> bool {
    let mut poll_entry = libc::pollfd {
        fd: file_descriptor,
        events: poll_events,
        revents: 0,
    };
    let timeout_millis = wait_timeout.map_or(-1, |wait_timeout| {
        i32::try_from(wait_timeout.as_millis()).unwrap_or(i32::MAX)
    });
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
pub fn read_socket_name(file_descriptor: i32, is_remote: bool) -> Option<String> {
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

/// A timeout in seconds as a duration (php-src's `struct timeval` of a
/// `double`); `None` (no limit) when negative or not finite.
pub fn make_timeout_duration(timeout_seconds: f64) -> Option<Duration> {
    if timeout_seconds < 0.0 || !timeout_seconds.is_finite() {
        return None;
    }
    Some(Duration::from_secs_f64(timeout_seconds.min(1e15)))
}

/// `strerror()` of an error number.
pub fn describe_error_number(error_number: i32) -> String {
    // SAFETY: strerror gives a valid string for any number.
    unsafe { CStr::from_ptr(libc::strerror(error_number)) }
        .to_string_lossy()
        .into_owned()
}
