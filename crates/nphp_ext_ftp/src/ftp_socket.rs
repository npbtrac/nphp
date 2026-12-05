//! The sockets under an FTP connection, ported from php-src's
//! `ext/ftp/ftp.c` and the network helpers it calls (`main/network.c`):
//! connecting with a timeout (`php_network_connect_socket_to_host()`,
//! `php_connect_nonb()`), the `poll()` before every read, write and accept
//! (`my_poll()`, `my_send()`, `my_recv()`, `my_accept()`,
//! `data_available()`, `data_writeable()`), and the TLS of `ftp_ssl_connect()`
//! (`SSL_connect()`, `SSL_read()`, `SSL_write()` and `ftp_ssl_shutdown()`)
//! on the bundled libssl, as php-src runs it: no certificate check, and the
//! control connection's session reused on the data connection.
//!
//! The sockets are plain descriptors, not streams, as in php-src: an FTP
//! connection uses up no resource ids.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_int, c_void};
use std::time::{Duration, Instant};

use nphp_ext_api::php_stream::socket_transport::describe_error_number;
use nphp_ext_api::{NativeContext, NativeContextShortcut};
use nphp_openssl_sys as ssl_sys;

/// php-src's `FTP_BUFSIZE`.
pub(crate) const FTP_BUFFER_SIZE: usize = 4096;

/// php-src's `PHP_POLLREADABLE`.
pub(crate) const READABLE_EVENTS: i16 = libc::POLLIN | libc::POLLERR | libc::POLLHUP;

/// A socket and the TLS session over it, when there is one (the `SSL *`
/// php-src's `single_send()` and `my_recv()` pick).
#[derive(Clone, Copy)]
pub(crate) struct SocketTarget {
    pub(crate) file_descriptor: i32,
    pub(crate) ssl_handle: *mut ssl_sys::SSL,
}

/// libssl functions the bindings crate doesn't declare.
mod session_binding {
    use std::ffi::{c_int, c_long, c_void};

    use nphp_openssl_sys::{SSL, SSL_CTX};

    /// `SSL_CTX_sess_set_new_cb()`'s callback.
    pub(crate) type NewSessionCallback = unsafe extern "C" fn(*mut SSL, *mut c_void) -> c_int;

    unsafe extern "C" {
        pub(crate) fn SSL_get1_session(ssl_handle: *const SSL) -> *mut c_void;
        pub(crate) fn SSL_set_session(ssl_handle: *mut SSL, ssl_session: *mut c_void) -> c_int;
        pub(crate) fn SSL_SESSION_free(ssl_session: *mut c_void);
        pub(crate) fn SSL_CTX_sess_set_new_cb(
            ssl_context: *mut SSL_CTX,
            new_session_callback: Option<NewSessionCallback>,
        );
    }

    /// `SSL_CTRL_SET_SESS_CACHE_MODE`.
    pub(crate) const SET_CACHE_MODE_COMMAND: c_int = 44;
    /// `SSL_SESS_CACHE_BOTH | SSL_SESS_CACHE_NO_INTERNAL`.
    pub(crate) const CACHE_MODE_BITS: c_long = 0x0003 | 0x0300;
}

/// The last TLS session the server gave (php-src's `last_ssl_session`),
/// which `ftp_ssl_new_session_cb()` keeps up to date.
pub(crate) type SessionSlot = Cell<*mut c_void>;

/// php-src's `my_poll()`: the poll result (0 on timeout, -1 on error) and
/// the error number. A wait cut short by a signal goes on for the time
/// left.
pub(crate) fn poll_socket(
    file_descriptor: i32,
    poll_events: i16,
    timeout_millis: i32,
) -> (i32, i32) {
    if file_descriptor < 0 {
        return (-1, libc::EBADF);
    }
    let mut remaining_millis = i64::from(timeout_millis);
    loop {
        let start_instant = Instant::now();
        let mut poll_entry = libc::pollfd {
            fd: file_descriptor,
            events: poll_events,
            revents: 0,
        };
        let wait_millis = if remaining_millis < 0 {
            -1
        } else {
            remaining_millis as c_int
        };
        // SAFETY: polls one valid entry.
        let poll_status = unsafe { libc::poll(&mut poll_entry, 1, wait_millis) };
        if poll_status == -1 {
            let error_number = read_error_number();
            if error_number == libc::EINTR {
                if remaining_millis < 0 {
                    continue;
                }
                let elapsed_millis = start_instant.elapsed().as_millis() as i64;
                if elapsed_millis > remaining_millis {
                    return (-1, libc::ETIMEDOUT);
                }
                remaining_millis -= elapsed_millis;
                continue;
            }
            return (-1, error_number);
        }
        return (poll_status, 0);
    }
}

/// php-src's warning when a poll gave nothing: the error's text,
/// "Connection timed out" for a timeout.
pub(crate) fn report_poll_failure(
    native_context: &mut dyn NativeContext,
    poll_status: i32,
    error_number: i32,
) {
    let error_number = if poll_status == 0 {
        libc::ETIMEDOUT
    } else {
        error_number
    };
    native_context.report_warning(&describe_error_number(error_number));
}

/// php-src's `timeout_sec * 1000` passed as an `int`.
pub(crate) fn convert_timeout_millis(timeout_seconds: i64) -> i32 {
    timeout_seconds.wrapping_mul(1000) as i32
}

/// php-src's `my_send()`: writes everything, waiting at most the timeout
/// before each write; the length, or -1 after a warning.
pub(crate) fn send_socket_bytes(
    native_context: &mut dyn NativeContext,
    socket_target: SocketTarget,
    timeout_seconds: i64,
    sent_bytes: &[u8],
) -> i64 {
    let mut sent_offset = 0;
    while sent_offset < sent_bytes.len() {
        let (poll_status, error_number) = poll_socket(
            socket_target.file_descriptor,
            libc::POLLOUT,
            convert_timeout_millis(timeout_seconds),
        );
        if poll_status < 1 {
            report_poll_failure(native_context, poll_status, error_number);
            return -1;
        }
        let sent_count = send_once(native_context, socket_target, &sent_bytes[sent_offset..]);
        if sent_count < 0 {
            return -1;
        }
        sent_offset += sent_count as usize;
    }
    sent_bytes.len() as i64
}

/// php-src's `my_recv()`: waits at most the timeout, then reads once; the
/// count (0 at the end), or -1 (after a warning when the wait failed).
pub(crate) fn receive_socket_bytes(
    native_context: &mut dyn NativeContext,
    socket_target: SocketTarget,
    timeout_seconds: i64,
    read_buffer: &mut [u8],
) -> i64 {
    let (poll_status, error_number) = poll_socket(
        socket_target.file_descriptor,
        READABLE_EVENTS,
        convert_timeout_millis(timeout_seconds),
    );
    if poll_status < 1 {
        report_poll_failure(native_context, poll_status, error_number);
        return -1;
    }
    if socket_target.ssl_handle.is_null() {
        loop {
            // SAFETY: reads into the buffer, at most its length.
            let read_count = unsafe {
                libc::recv(
                    socket_target.file_descriptor,
                    read_buffer.as_mut_ptr().cast::<c_void>(),
                    read_buffer.len(),
                    0,
                )
            };
            if read_count == -1 && read_error_number() == libc::EINTR {
                continue;
            }
            return read_count as i64;
        }
    }
    let read_length = read_buffer.len().min(c_int::MAX as usize) as c_int;
    loop {
        // SAFETY: the handle is live while the connection is; the buffer
        // is valid for its length.
        let (read_count, error_code) = unsafe {
            let read_count = ssl_sys::SSL_read(
                socket_target.ssl_handle,
                read_buffer.as_mut_ptr().cast::<c_void>(),
                read_length,
            );
            (
                read_count,
                ssl_sys::SSL_get_error(socket_target.ssl_handle, read_count),
            )
        };
        match error_code {
            ssl_sys::SSL_ERROR_NONE => return i64::from(read_count),
            ssl_sys::SSL_ERROR_ZERO_RETURN => {
                // SAFETY: shuts down the live handle.
                unsafe { ssl_sys::SSL_shutdown(socket_target.ssl_handle) };
                return i64::from(read_count);
            }
            // `SSL_ERROR_WANT_READ` and `SSL_ERROR_WANT_CONNECT`.
            ssl_sys::SSL_ERROR_WANT_READ | 7 => {
                let (poll_status, _) = poll_socket(
                    socket_target.file_descriptor,
                    libc::POLLIN | libc::POLLPRI,
                    300,
                );
                if poll_status <= 0 {
                    return i64::from(read_count);
                }
            }
            _ => {
                native_context.report_warning("SSL read failed");
                return -1;
            }
        }
    }
}

/// php-src's `data_available()`: whether the socket is readable within a
/// second; a timeout warns unless `is_silent`.
pub(crate) fn wait_until_readable(
    native_context: &mut dyn NativeContext,
    file_descriptor: i32,
    is_silent: bool,
) -> bool {
    let (poll_status, error_number) = poll_socket(file_descriptor, READABLE_EVENTS, 1000);
    if poll_status < 1 {
        if poll_status == 0 && is_silent {
            return false;
        }
        report_poll_failure(native_context, poll_status, error_number);
        return false;
    }
    true
}

/// php-src's `data_writeable()`: whether the socket is writable within a
/// second.
pub(crate) fn wait_until_writable(
    native_context: &mut dyn NativeContext,
    file_descriptor: i32,
) -> bool {
    let (poll_status, error_number) = poll_socket(file_descriptor, libc::POLLOUT, 1000);
    if poll_status < 1 {
        report_poll_failure(native_context, poll_status, error_number);
        return false;
    }
    true
}

/// php-src's `my_accept()`: the accepted socket, or -1.
pub(crate) fn accept_socket(
    native_context: &mut dyn NativeContext,
    listener_descriptor: i32,
    timeout_seconds: i64,
) -> i32 {
    let (poll_status, error_number) = poll_socket(
        listener_descriptor,
        READABLE_EVENTS,
        convert_timeout_millis(timeout_seconds),
    );
    if poll_status < 1 {
        report_poll_failure(native_context, poll_status, error_number);
        return -1;
    }
    // SAFETY: accepts on a valid listening socket.
    unsafe {
        libc::accept4(
            listener_descriptor,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            libc::SOCK_CLOEXEC,
        )
    }
}

/// php-src's `php_network_connect_socket_to_host()` for a TCP client:
/// tries each address of the host until one connects, all within
/// `timeout_seconds`; the socket (blocking), or `None`. A host that can't
/// be looked up warns.
pub(crate) fn connect_to_host(
    native_context: &mut dyn NativeContext,
    host_bytes: &[u8],
    port_number: u16,
    timeout_seconds: i64,
) -> Option<i32> {
    let address_items = look_up_host(native_context, host_bytes)?;
    let time_limit = Instant::now().checked_add(Duration::from_secs(timeout_seconds.max(0) as u64));
    let mut working_timeout = Duration::from_secs(timeout_seconds.max(0) as u64);
    for (mut address_storage, address_length) in address_items {
        set_address_port(&mut address_storage, port_number);
        let address_family = c_int::from(address_storage.ss_family);
        // SAFETY: creates a new socket.
        let file_descriptor =
            unsafe { libc::socket(address_family, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
        if file_descriptor < 0 {
            continue;
        }
        if connect_with_timeout(
            file_descriptor,
            &address_storage,
            address_length,
            Some(working_timeout),
        )
        .is_ok()
        {
            return Some(file_descriptor);
        }
        close_descriptor(file_descriptor);
        match time_limit {
            Some(time_limit) => {
                let now_instant = Instant::now();
                if now_instant >= time_limit {
                    break;
                }
                working_timeout = time_limit - now_instant;
            }
            None => break,
        }
    }
    None
}

/// php-src's `php_network_getaddresses()`: the addresses of a host, or a
/// warning.
fn look_up_host(
    native_context: &mut dyn NativeContext,
    host_bytes: &[u8],
) -> Option<Vec<(libc::sockaddr_storage, libc::socklen_t)>> {
    let host_text = cut_at_nul(host_bytes);
    let host_name = CString::new(host_text).ok()?;
    // SAFETY: a zeroed addrinfo is a valid empty hint.
    let mut lookup_hint: libc::addrinfo = unsafe { std::mem::zeroed() };
    lookup_hint.ai_family = if has_ipv6_support() {
        libc::AF_UNSPEC
    } else {
        libc::AF_INET
    };
    lookup_hint.ai_socktype = libc::SOCK_STREAM;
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
    if lookup_status != 0 {
        // SAFETY: gai_strerror gives a static string.
        let failure_text = unsafe { CStr::from_ptr(libc::gai_strerror(lookup_status)) }
            .to_string_lossy()
            .into_owned();
        native_context.report_warning(&format!(
            "php_network_getaddresses: getaddrinfo for {} failed: {failure_text}",
            String::from_utf8_lossy(host_text)
        ));
        return None;
    }
    let mut address_items = Vec::new();
    let mut address_entry = lookup_result;
    while !address_entry.is_null() {
        // SAFETY: getaddrinfo gave this list; each entry's address is
        // valid for its length.
        unsafe {
            let entry_value = &*address_entry;
            let entry_length = entry_value.ai_addrlen as usize;
            if !entry_value.ai_addr.is_null()
                && entry_length <= std::mem::size_of::<libc::sockaddr_storage>()
            {
                let mut address_storage: libc::sockaddr_storage = std::mem::zeroed();
                std::ptr::copy_nonoverlapping(
                    entry_value.ai_addr.cast::<u8>(),
                    (&raw mut address_storage).cast::<u8>(),
                    entry_length,
                );
                address_items.push((address_storage, entry_value.ai_addrlen));
            }
            address_entry = entry_value.ai_next;
        }
    }
    // SAFETY: frees the list getaddrinfo gave.
    unsafe { libc::freeaddrinfo(lookup_result) };
    Some(address_items)
}

/// php-src's IPv6 probe of `php_network_getaddresses()`.
fn has_ipv6_support() -> bool {
    // SAFETY: creates and closes a socket.
    let probe_descriptor = unsafe { libc::socket(libc::AF_INET6, libc::SOCK_DGRAM, 0) };
    if probe_descriptor < 0 {
        return false;
    }
    close_descriptor(probe_descriptor);
    true
}

/// Sets the port of an IPv4 or IPv6 address.
pub(crate) fn set_address_port(address_storage: &mut libc::sockaddr_storage, port_number: u16) {
    match c_int::from(address_storage.ss_family) {
        libc::AF_INET => {
            // SAFETY: the family says the storage holds a sockaddr_in.
            let inet_address =
                unsafe { &mut *(&raw mut *address_storage).cast::<libc::sockaddr_in>() };
            inet_address.sin_port = port_number.to_be();
        }
        libc::AF_INET6 => {
            // SAFETY: the family says the storage holds a sockaddr_in6.
            let inet_address =
                unsafe { &mut *(&raw mut *address_storage).cast::<libc::sockaddr_in6>() };
            inet_address.sin6_port = port_number.to_be();
        }
        _ => {}
    }
}

/// The length of an address of the storage's family (php-src's
/// `php_sockaddr_size()`).
pub(crate) fn get_address_length(address_storage: &libc::sockaddr_storage) -> libc::socklen_t {
    match c_int::from(address_storage.ss_family) {
        libc::AF_INET6 => std::mem::size_of::<libc::sockaddr_in6>() as libc::socklen_t,
        libc::AF_INET => std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        _ => 0,
    }
}

/// php-src's `php_connect_nonb()`: connects a socket, waiting at most
/// `connect_timeout`; the error number when it failed. The socket is
/// blocking again afterwards.
pub(crate) fn connect_with_timeout(
    file_descriptor: i32,
    address_storage: &libc::sockaddr_storage,
    address_length: libc::socklen_t,
    connect_timeout: Option<Duration>,
) -> Result<(), i32> {
    // SAFETY: reads and sets the flags of a valid socket.
    let original_flags = unsafe { libc::fcntl(file_descriptor, libc::F_GETFL) };
    // SAFETY: as above.
    unsafe {
        libc::fcntl(
            file_descriptor,
            libc::F_SETFL,
            original_flags | libc::O_NONBLOCK,
        )
    };
    // SAFETY: connects to an address valid for its length.
    let connect_status = unsafe {
        libc::connect(
            file_descriptor,
            (&raw const *address_storage).cast::<libc::sockaddr>(),
            address_length,
        )
    };
    let mut error_number = 0;
    if connect_status != 0 {
        let connect_error = read_error_number();
        if connect_error != libc::EINPROGRESS {
            return Err(connect_error);
        }
        let timeout_millis = connect_timeout.map_or(-1, |connect_timeout| {
            i32::try_from(connect_timeout.as_millis()).unwrap_or(i32::MAX)
        });
        let (poll_status, poll_error) = poll_socket(
            file_descriptor,
            libc::POLLOUT | libc::POLLPRI,
            timeout_millis,
        );
        if poll_status == 0 {
            error_number = libc::ETIMEDOUT;
        } else if poll_status > 0 {
            let mut socket_error: c_int = 0;
            let mut option_length = std::mem::size_of::<c_int>() as libc::socklen_t;
            // SAFETY: reads an int socket option into a valid int.
            let option_status = unsafe {
                libc::getsockopt(
                    file_descriptor,
                    libc::SOL_SOCKET,
                    libc::SO_ERROR,
                    (&raw mut socket_error).cast::<c_void>(),
                    &mut option_length,
                )
            };
            if option_status != 0 {
                error_number = read_error_number();
            } else {
                error_number = socket_error;
            }
        } else {
            error_number = poll_error;
        }
    }
    // SAFETY: restores the flags of a valid socket.
    unsafe { libc::fcntl(file_descriptor, libc::F_SETFL, original_flags) };
    if error_number != 0 {
        return Err(error_number);
    }
    Ok(())
}

/// Closes a descriptor.
pub(crate) fn close_descriptor(file_descriptor: i32) {
    if file_descriptor >= 0 {
        // SAFETY: closes a descriptor the connection owns.
        unsafe { libc::close(file_descriptor) };
    }
}

/// `strerror()` of an error number (php-src's `php_socket_strerror()`).
pub(crate) fn describe_socket_error(error_number: i32) -> String {
    describe_error_number(error_number)
}

/// `errno`.
pub(crate) fn read_error_number() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// The bytes before the first NUL, as C reads a string.
pub(crate) fn cut_at_nul(text_bytes: &[u8]) -> &[u8] {
    match text_bytes.iter().position(|text_byte| *text_byte == 0) {
        Some(nul_index) => &text_bytes[..nul_index],
        None => text_bytes,
    }
}

/// The TLS context of `ftp_login()`: `SSLv23_client_method()`, `SSL_OP_ALL`
/// but empty fragments, no certificate check, sessions kept by the
/// connection itself.
pub(crate) fn create_client_context() -> *mut ssl_sys::SSL_CTX {
    // SAFETY: plain libssl calls on a new context.
    unsafe {
        let ssl_context = ssl_sys::SSL_CTX_new(ssl_sys::TLS_client_method());
        if ssl_context.is_null() {
            return ssl_context;
        }
        ssl_sys::SSL_CTX_set_options(
            ssl_context,
            ssl_sys::SSL_OP_ALL & !ssl_sys::SSL_OP_DONT_INSERT_EMPTY_FRAGMENTS,
        );
        ssl_sys::SSL_CTX_ctrl(
            ssl_context,
            session_binding::SET_CACHE_MODE_COMMAND,
            session_binding::CACHE_MODE_BITS,
            std::ptr::null_mut(),
        );
        session_binding::SSL_CTX_sess_set_new_cb(ssl_context, Some(remember_new_session));
        ssl_context
    }
}

/// A new TLS handle on `file_descriptor` that tells its sessions to
/// `session_slot` (php-src's `SSL_set_app_data()`); null when it can't be
/// made.
pub(crate) fn create_client_handle(
    ssl_context: *mut ssl_sys::SSL_CTX,
    file_descriptor: i32,
    session_slot: &SessionSlot,
) -> *mut ssl_sys::SSL {
    if ssl_context.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the context is live; the slot outlives every handle (the
    // connection frees its handles before it).
    unsafe {
        let ssl_handle = ssl_sys::SSL_new(ssl_context);
        if ssl_handle.is_null() {
            return ssl_handle;
        }
        ssl_sys::SSL_set_ex_data(
            ssl_handle,
            0,
            (session_slot as *const SessionSlot)
                .cast_mut()
                .cast::<c_void>(),
        );
        ssl_sys::SSL_set_fd(ssl_handle, file_descriptor);
        ssl_handle
    }
}

/// `SSL_copy_session_id()` (php-src's old `AUTH SSL` mode).
pub(crate) fn copy_session_id(target_handle: *mut ssl_sys::SSL, source_handle: *mut ssl_sys::SSL) {
    if target_handle.is_null() || source_handle.is_null() {
        return;
    }
    // SAFETY: both handles are live.
    unsafe { ssl_sys::SSL_copy_session_id(target_handle, source_handle) };
}

/// `SSL_set_session()`: whether it worked.
pub(crate) fn set_handle_session(ssl_handle: *mut ssl_sys::SSL, ssl_session: *mut c_void) -> bool {
    // SAFETY: the handle and the session are live.
    unsafe { session_binding::SSL_set_session(ssl_handle, ssl_session) != 0 }
}

/// Frees a TLS session.
pub(crate) fn free_session(ssl_session: *mut c_void) {
    if !ssl_session.is_null() {
        // SAFETY: frees a session reference the connection owns.
        unsafe { session_binding::SSL_SESSION_free(ssl_session) };
    }
}

/// `SSL_shutdown()` and `SSL_free()` of a handle whose handshake failed.
pub(crate) fn shut_down_and_free(ssl_handle: *mut ssl_sys::SSL) {
    if ssl_handle.is_null() {
        return;
    }
    // SAFETY: shuts down and frees a live handle.
    unsafe {
        ssl_sys::SSL_shutdown(ssl_handle);
        ssl_sys::SSL_free(ssl_handle);
    }
}

/// `SSL_free()`.
pub(crate) fn free_handle(ssl_handle: *mut ssl_sys::SSL) {
    if !ssl_handle.is_null() {
        // SAFETY: frees a live handle.
        unsafe { ssl_sys::SSL_free(ssl_handle) };
    }
}

/// `SSL_CTX_free()`.
pub(crate) fn free_context(ssl_context: *mut ssl_sys::SSL_CTX) {
    if !ssl_context.is_null() {
        // SAFETY: frees a context reference the connection owns.
        unsafe { ssl_sys::SSL_CTX_free(ssl_context) };
    }
}

/// The handshake loop of php-src's `ftp_login()` and `data_accept()`:
/// false when it failed.
pub(crate) fn run_client_handshake(ssl_handle: *mut ssl_sys::SSL, file_descriptor: i32) -> bool {
    loop {
        // SAFETY: the handle is live.
        let error_code = unsafe {
            let connect_result = ssl_sys::SSL_connect(ssl_handle);
            ssl_sys::SSL_get_error(ssl_handle, connect_result)
        };
        match error_code {
            ssl_sys::SSL_ERROR_NONE => return true,
            ssl_sys::SSL_ERROR_ZERO_RETURN => {
                // SAFETY: as above.
                unsafe { ssl_sys::SSL_shutdown(ssl_handle) };
                return true;
            }
            ssl_sys::SSL_ERROR_WANT_READ | ssl_sys::SSL_ERROR_WANT_WRITE => {
                let poll_events = if error_code == ssl_sys::SSL_ERROR_WANT_READ {
                    libc::POLLIN | libc::POLLPRI
                } else {
                    libc::POLLOUT
                };
                let (poll_status, _) = poll_socket(file_descriptor, poll_events, 300);
                if poll_status <= 0 {
                    return true;
                }
            }
            _ => return false,
        }
    }
}

/// php-src's `ftp_ssl_shutdown()`: shuts TLS down, reading what the server
/// still sends (TLS 1.3 tickets) until its close notify, then frees the
/// handle.
pub(crate) fn shut_down_tls(
    native_context: &mut dyn NativeContext,
    file_descriptor: i32,
    ssl_handle: *mut ssl_sys::SSL,
) {
    if ssl_handle.is_null() {
        return;
    }
    let mut is_done = true;
    // SAFETY: the handle is live.
    let shutdown_result = unsafe { ssl_sys::SSL_shutdown(ssl_handle) };
    if shutdown_result < 0 {
        native_context.report_warning("SSL_shutdown failed");
    } else if shutdown_result == 0 {
        is_done = false;
    }
    let mut read_buffer = [0u8; 256];
    while !is_done && wait_until_readable(native_context, file_descriptor, true) {
        // SAFETY: the handle is live; the buffer is valid for its length.
        let (read_count, error_code) = unsafe {
            ssl_sys::ERR_clear_error();
            let read_count = ssl_sys::SSL_read(
                ssl_handle,
                read_buffer.as_mut_ptr().cast::<c_void>(),
                read_buffer.len() as c_int,
            );
            (read_count, ssl_sys::SSL_get_error(ssl_handle, read_count))
        };
        if read_count > 0 {
            continue;
        }
        match error_code {
            ssl_sys::SSL_ERROR_WANT_READ => {}
            ssl_sys::SSL_ERROR_NONE
            | ssl_sys::SSL_ERROR_ZERO_RETURN
            | ssl_sys::SSL_ERROR_WANT_WRITE
            | ssl_sys::SSL_ERROR_SYSCALL => is_done = true,
            _ => {
                // SAFETY: reads the thread's error queue.
                let ssl_error = unsafe { ssl_sys::ERR_get_error() };
                let error_number = read_error_number();
                if ssl_error != 0 {
                    let mut error_text = [0u8; 256];
                    // SAFETY: writes at most the buffer's length.
                    unsafe {
                        ssl_sys::ERR_error_string_n(
                            ssl_error,
                            error_text.as_mut_ptr().cast(),
                            error_text.len(),
                        )
                    };
                    native_context.report_warning(&format!(
                        "SSL_read on shutdown: {}",
                        String::from_utf8_lossy(cut_at_nul(&error_text))
                    ));
                } else if error_number != 0 {
                    native_context.report_warning(&format!(
                        "SSL_read on shutdown: {} ({error_number})",
                        describe_error_number(error_number)
                    ));
                }
                is_done = true;
            }
        }
    }
    free_handle(ssl_handle);
}

/// php-src's `single_send()`: one write; the count, or -1.
fn send_once(
    native_context: &mut dyn NativeContext,
    socket_target: SocketTarget,
    sent_bytes: &[u8],
) -> i64 {
    if socket_target.ssl_handle.is_null() {
        loop {
            // SAFETY: writes from the slice, at most its length.
            let sent_count = unsafe {
                libc::send(
                    socket_target.file_descriptor,
                    sent_bytes.as_ptr().cast::<c_void>(),
                    sent_bytes.len(),
                    libc::MSG_NOSIGNAL,
                )
            };
            if sent_count == -1 && read_error_number() == libc::EINTR {
                continue;
            }
            return sent_count as i64;
        }
    }
    let write_length = sent_bytes.len().min(c_int::MAX as usize) as c_int;
    loop {
        // SAFETY: the handle is live; the slice is valid for its length.
        let (sent_count, error_code) = unsafe {
            let sent_count = ssl_sys::SSL_write(
                socket_target.ssl_handle,
                sent_bytes.as_ptr().cast::<c_void>(),
                write_length,
            );
            (
                sent_count,
                ssl_sys::SSL_get_error(socket_target.ssl_handle, sent_count),
            )
        };
        match error_code {
            ssl_sys::SSL_ERROR_NONE => return i64::from(sent_count),
            ssl_sys::SSL_ERROR_ZERO_RETURN => {
                // SAFETY: shuts down the live handle.
                unsafe { ssl_sys::SSL_shutdown(socket_target.ssl_handle) };
                // php-src goes on writing; nothing more can be written.
                return -1;
            }
            // `SSL_ERROR_WANT_READ` and `SSL_ERROR_WANT_CONNECT`.
            ssl_sys::SSL_ERROR_WANT_READ | 7 => {
                let (poll_status, _) =
                    poll_socket(socket_target.file_descriptor, libc::POLLOUT, 300);
                if poll_status <= 0 {
                    return i64::from(sent_count.max(-1));
                }
            }
            _ => {
                native_context.report_warning("SSL write failed");
                return -1;
            }
        }
    }
}

/// php-src's `ftp_ssl_new_session_cb()`: keeps the newest session.
unsafe extern "C" fn remember_new_session(
    ssl_handle: *mut ssl_sys::SSL,
    _ssl_session: *mut c_void,
) -> c_int {
    // SAFETY: the handle's app data is the connection's slot, which
    // outlives its handles.
    unsafe {
        let session_slot = ssl_sys::SSL_get_ex_data(ssl_handle, 0).cast::<SessionSlot>();
        if session_slot.is_null() {
            return 0;
        }
        free_session((*session_slot).get());
        (*session_slot).set(session_binding::SSL_get1_session(ssl_handle));
    }
    0
}
