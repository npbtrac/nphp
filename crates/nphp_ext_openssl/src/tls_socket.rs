//! TLS socket streams, ported from php-src's `ext/openssl/xp_ssl.c` on the
//! bundled libssl: the `ssl://`, `tls://` and `tlsv1.x://` transports (and
//! `tcp://`, which php-src's openssl takes over so any TCP socket can turn
//! TLS on), `stream_socket_enable_crypto()` for clients and servers, the
//! `ssl` context options, peer verification with PHP's warnings, SNI,
//! ALPN, the renegotiation limit of servers, and the `crypto` entry of
//! `stream_get_meta_data()`.
//!
//! A socket stream holds a [`TlsSocketLayer`] as its crypto layer
//! (`nphp_ext_api::php_stream::socket_crypto`): the layer reads and
//! writes the socket while TLS is on, with php-src's timeouts, blocking
//! switches and error handling (`php_openssl_sockop_io()`).

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uchar, c_uint, c_void};
use std::io;
use std::time::{Duration, Instant};

use nphp_ext_api::php_stream::socket_crypto::{
    CRYPTO_CLIENT_FLAG, CryptoSessionSource, CryptoSocketState, NativeTransportEntry,
    SocketCryptoLayer,
};
use nphp_ext_api::php_stream::{self, PhpStream, StreamContext, StreamOpenFlag};
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, PhpArray, PhpString, PhpValue, ResourceHandle,
};
use nphp_openssl_sys as ssl;

use crate::certificate_function::make_certificate_fingerprint;
use crate::openssl_support::{OwnedCertificate, check_file_path, make_certificate_object};

/// `STREAM_CRYPTO_METHOD_*` bits of the protocol versions.
/// `NID_commonName`.
const COMMON_NAME_NID: c_int = 13;
const METHOD_TLSV1_0_FLAG: i64 = 1 << 3;
const METHOD_TLSV1_1_FLAG: i64 = 1 << 4;
const METHOD_TLSV1_2_FLAG: i64 = 1 << 5;
const METHOD_TLSV1_3_FLAG: i64 = 1 << 6;
/// `PHP_OPENSSL_MIN_PROTO_VERSION` and `_MAX_`: the bundled OpenSSL has
/// no SSLv3 (as the reference PHP's Debian OpenSSL).
const MIN_PROTO_FLAG: i64 = METHOD_TLSV1_0_FLAG;
const MAX_PROTO_FLAG: i64 = METHOD_TLSV1_3_FLAG;
/// `STREAM_CRYPTO_METHOD_TLS_ANY_CLIENT`.
const TLS_ANY_CLIENT_METHOD: i64 = 121;

/// `OPENSSL_DEFAULT_STREAM_VERIFY_DEPTH`.
const DEFAULT_VERIFY_DEPTH: i64 = 9;
/// `OPENSSL_DEFAULT_RENEG_LIMIT` and `_WINDOW`.
const DEFAULT_RENEG_LIMIT: i64 = 2;
const DEFAULT_RENEG_WINDOW: i64 = 300;
/// `OPENSSL_DEFAULT_STREAM_CIPHERS`.
const DEFAULT_STREAM_CIPHERS: &CStr = c"ECDHE-RSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES128-GCM-SHA256:ECDHE-RSA-AES256-GCM-SHA384:ECDHE-ECDSA-AES256-GCM-SHA384:DHE-RSA-AES128-GCM-SHA256:DHE-DSS-AES128-GCM-SHA256:kEDH+AESGCM:ECDHE-RSA-AES128-SHA256:ECDHE-ECDSA-AES128-SHA256:ECDHE-RSA-AES128-SHA:ECDHE-ECDSA-AES128-SHA:ECDHE-RSA-AES256-SHA384:ECDHE-ECDSA-AES256-SHA384:ECDHE-RSA-AES256-SHA:ECDHE-ECDSA-AES256-SHA:DHE-RSA-AES128-SHA256:DHE-RSA-AES128-SHA:DHE-DSS-AES128-SHA256:DHE-RSA-AES256-SHA256:DHE-DSS-AES256-SHA:DHE-RSA-AES256-SHA:AES128-GCM-SHA256:AES256-GCM-SHA384:AES128:AES256:HIGH:!SSLv2:!aNULL:!eNULL:!EXPORT:!DES:!MD5:!RC4:!ADH";

/// The transports php-src's openssl registers, in its order; `tcp` last,
/// taking over the core's.
pub(crate) const TLS_TRANSPORT_ITEMS: &[NativeTransportEntry] = &[
    NativeTransportEntry {
        transport_name: "ssl",
        create_crypto_layer: create_tls_layer,
    },
    NativeTransportEntry {
        transport_name: "tls",
        create_crypto_layer: create_tls_layer,
    },
    NativeTransportEntry {
        transport_name: "tlsv1.0",
        create_crypto_layer: create_tls_layer,
    },
    NativeTransportEntry {
        transport_name: "tlsv1.1",
        create_crypto_layer: create_tls_layer,
    },
    NativeTransportEntry {
        transport_name: "tlsv1.2",
        create_crypto_layer: create_tls_layer,
    },
    NativeTransportEntry {
        transport_name: "tlsv1.3",
        create_crypto_layer: create_tls_layer,
    },
    NativeTransportEntry {
        transport_name: "tcp",
        create_crypto_layer: create_tls_layer,
    },
];

/// What libssl's callbacks read (php-src finds the stream through the
/// `SSL`'s ex data and reads its context): the options they need, kept
/// at a fixed address for as long as the `SSL` lives.
#[derive(Default)]
struct CallbackState {
    /// `allow_self_signed`.
    allows_self_signed: Cell<bool>,
    /// `verify_depth`.
    verify_depth: Cell<i64>,
    /// The `passphrase` option, for the key's password callback.
    passphrase_text: RefCell<Option<CString>>,
    /// The server's SNI certificates: host name pattern and context.
    sni_cert_items: RefCell<Vec<(CString, *mut ssl::SSL_CTX)>>,
    /// The server's ALPN protocols (length-prefixed).
    alpn_protocol_bytes: RefCell<Vec<u8>>,
    /// The renegotiation limit (php-src's `php_openssl_handshake_bucket_t`).
    reneg_bucket: RefCell<Option<RenegBucket>>,
    /// A warning a callback left for the stream to report.
    pending_warning_items: RefCell<Vec<String>>,
}

/// php-src's `php_openssl_handshake_bucket_t`.
struct RenegBucket {
    previous_handshake: i64,
    reneg_limit: i64,
    reneg_window: i64,
    token_count: f32,
    should_close: bool,
    has_callback: bool,
    /// The limit was exceeded and `reneg_limit_callback` has yet to run.
    is_callback_due: bool,
}

/// php-src's `php_openssl_netstream_data_t`, past the socket itself.
pub(crate) struct TlsSocketLayer {
    ssl_handle: *mut ssl::SSL,
    ssl_context: *mut ssl::SSL_CTX,
    /// The timeout of `stream_socket_client()`, for a client's handshake.
    connect_timeout: Option<Duration>,
    /// Whether the transport turns TLS on once connected (`ssl://`).
    is_enabled_on_connect: bool,
    is_client: bool,
    is_active: bool,
    crypto_method: i64,
    /// The host the address names (php-src's `url_name`), for SNI and
    /// the peer name check.
    url_name: Option<Vec<u8>>,
    is_state_set: bool,
    callback_state: Box<CallbackState>,
    /// php-src's `errno` after an SSL error (`EAGAIN` for a retry).
    last_error_number: i32,
}

impl Drop for TlsSocketLayer {
    fn drop(&mut self) {
        self.free_tls_handles();
    }
}

/// php-src's `php_openssl_ssl_socket_factory()`.
fn create_tls_layer(
    native_context: &mut dyn NativeContext,
    transport_name: &[u8],
    resource_name: &[u8],
    stream_context: Option<&ResourceHandle>,
    connect_timeout: Option<Duration>,
) -> Option<Box<dyn SocketCryptoLayer>> {
    crate::openssl_state::ensure_library_ready();
    let (is_enabled_on_connect, crypto_method) = match transport_name {
        b"ssl" | b"tls" => (
            true,
            find_crypto_method(native_context, stream_context, TLS_ANY_CLIENT_METHOD),
        ),
        b"sslv2" => {
            native_context.report_warning("SSLv2 unavailable in this PHP version");
            return None;
        }
        b"sslv3" => {
            native_context.report_warning(
                "SSLv3 support is not compiled into the OpenSSL library against which PHP is linked",
            );
            return None;
        }
        b"tlsv1.0" => (true, METHOD_TLSV1_0_FLAG | CRYPTO_CLIENT_FLAG),
        b"tlsv1.1" => (true, METHOD_TLSV1_1_FLAG | CRYPTO_CLIENT_FLAG),
        b"tlsv1.2" => (true, METHOD_TLSV1_2_FLAG | CRYPTO_CLIENT_FLAG),
        b"tlsv1.3" => (true, METHOD_TLSV1_3_FLAG | CRYPTO_CLIENT_FLAG),
        _ => (false, 0),
    };
    Some(Box::new(TlsSocketLayer {
        ssl_handle: std::ptr::null_mut(),
        ssl_context: std::ptr::null_mut(),
        connect_timeout,
        is_enabled_on_connect,
        is_client: false,
        is_active: false,
        crypto_method,
        url_name: find_url_name(resource_name),
        is_state_set: false,
        callback_state: Box::default(),
        last_error_number: 0,
    }))
}

/// php-src's `php_openssl_get_crypto_method()`: the context's
/// `crypto_method` (as a client's) in place of the transport's.
fn find_crypto_method(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    default_method: i64,
) -> i64 {
    match php_stream::find_context_option(stream_context, b"ssl", b"crypto_method") {
        Some(method_value) => native_context.convert_to_int(&method_value) | CRYPTO_CLIENT_FLAG,
        None => default_method,
    }
}

/// php-src's `php_openssl_get_url_name()`: the host of `host:port`, as
/// `parse_url()` reads it, without trailing dots.
fn find_url_name(resource_name: &[u8]) -> Option<Vec<u8>> {
    let host_bytes = if resource_name.starts_with(b"[") {
        let bracket_end = resource_name
            .iter()
            .position(|name_byte| *name_byte == b']')?;
        &resource_name[..=bracket_end]
    } else {
        let colon_index = resource_name
            .iter()
            .rposition(|name_byte| *name_byte == b':')?;
        let port_bytes = &resource_name[colon_index + 1..];
        if port_bytes.is_empty() || !port_bytes.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let host_bytes = &resource_name[..colon_index];
        match host_bytes.iter().rposition(|name_byte| *name_byte == b'@') {
            Some(at_index) => &host_bytes[at_index + 1..],
            None => host_bytes,
        }
    };
    let mut host_length = host_bytes.len();
    while host_length > 0 && host_bytes[host_length - 1] == b'.' {
        host_length -= 1;
    }
    (host_length > 0).then(|| host_bytes[..host_length].to_vec())
}

/// The `ssl` option of a context.
fn find_ssl_option(stream_context: Option<&ResourceHandle>, option_name: &str) -> Option<PhpValue> {
    php_stream::find_context_option(stream_context, b"ssl", option_name.as_bytes())
}

/// `GET_VER_OPT_STRING`: the option converted to a string.
fn find_string_option(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    option_name: &str,
) -> Option<Vec<u8>> {
    let option_value = find_ssl_option(stream_context, option_name)?;
    native_context
        .convert_to_string(&option_value)
        .ok()
        .map(|option_text| option_text.get_byte_slice().to_vec())
}

/// Whether an option is set and true (`GET_VER_OPT(x) && zend_is_true()`).
fn is_option_true(
    native_context: &mut dyn NativeContext,
    stream_context: Option<&ResourceHandle>,
    option_name: &str,
) -> Option<bool> {
    find_ssl_option(stream_context, option_name)
        .map(|option_value| native_context.convert_to_bool(&option_value))
}

/// Sets an `ssl` option of a context (the captured peer certificates).
fn set_ssl_option(stream_context: &ResourceHandle, option_name: &str, option_value: PhpValue) {
    if let Some(context_payload) = stream_context.get_payload::<StreamContext>() {
        context_payload.set_option(b"ssl", option_name.as_bytes(), option_value);
    }
}

/// A C string of option bytes, cut at a NUL as C reads it.
fn make_c_string(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

/// `fcntl()`'s `O_NONBLOCK` (php-src's `php_set_sock_blocking()`):
/// whether it changed.
fn set_socket_blocking(socket_state: &mut CryptoSocketState, is_blocking: bool) -> bool {
    // SAFETY: fcntl only reads and changes the descriptor's flags.
    let is_changed = unsafe {
        let mut status_flags = libc::fcntl(socket_state.file_descriptor, libc::F_GETFL, 0);
        if status_flags == -1 {
            false
        } else {
            if is_blocking {
                status_flags &= !libc::O_NONBLOCK;
            } else {
                status_flags |= libc::O_NONBLOCK;
            }
            libc::fcntl(socket_state.file_descriptor, libc::F_SETFL, status_flags) != -1
        }
    };
    if is_changed {
        socket_state.is_blocking = is_blocking;
    }
    is_changed
}

/// php-src's `php_pollfd_for()`: waits for the socket, at most
/// `wait_duration` (`None`: forever); the number of ready descriptors.
fn wait_for_socket(file_descriptor: i32, poll_events: i16, wait_duration: Option<Duration>) -> i32 {
    let timeout_millis = wait_duration.map_or(-1, |wait_duration| {
        i32::try_from(wait_duration.as_millis()).unwrap_or(i32::MAX)
    });
    let mut poll_entry = libc::pollfd {
        fd: file_descriptor,
        events: poll_events,
        revents: 0,
    };
    loop {
        // SAFETY: polls one entry we own.
        let poll_status = unsafe { libc::poll(&mut poll_entry, 1, timeout_millis) };
        if poll_status < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        return poll_status;
    }
}

/// Whether a timeout counts as one (php-src's `tv_sec > 0 || (tv_sec ==
/// 0 && tv_usec)`).
fn has_positive_timeout(wait_timeout: Option<Duration>) -> bool {
    wait_timeout.is_some_and(|wait_timeout| !wait_timeout.is_zero())
}

/// `strerror()` of an error number.
fn describe_error_number(error_number: i32) -> String {
    // SAFETY: strerror gives a valid string for any number.
    unsafe { CStr::from_ptr(libc::strerror(error_number)) }
        .to_string_lossy()
        .into_owned()
}

/// php-src's `php_openssl_get_min_proto_version_flag()`.
fn find_min_proto_flag(method_flags: i64) -> i64 {
    let mut version_flag = MIN_PROTO_FLAG;
    while version_flag <= MAX_PROTO_FLAG {
        if method_flags & version_flag != 0 {
            return version_flag;
        }
        version_flag <<= 1;
    }
    MAX_PROTO_FLAG
}

/// php-src's `php_openssl_get_max_proto_version_flag()`.
fn find_max_proto_flag(method_flags: i64) -> i64 {
    let mut version_flag = MAX_PROTO_FLAG;
    while version_flag >= MIN_PROTO_FLAG {
        if method_flags & version_flag != 0 {
            return version_flag;
        }
        version_flag >>= 1;
    }
    METHOD_TLSV1_3_FLAG
}

/// php-src's `php_openssl_map_proto_version()`.
fn map_proto_version(version_flag: i64) -> c_int {
    match version_flag {
        METHOD_TLSV1_3_FLAG => ssl::TLS1_3_VERSION,
        METHOD_TLSV1_2_FLAG => ssl::TLS1_2_VERSION,
        METHOD_TLSV1_1_FLAG => ssl::TLS1_1_VERSION,
        METHOD_TLSV1_0_FLAG => ssl::TLS1_VERSION,
        _ => ssl::TLS1_2_VERSION,
    }
}

/// php-src's `php_openssl_get_proto_version_flags()`: the method's
/// versions within `min_proto_version` and `max_proto_version`.
fn limit_proto_flags(mut method_flags: i64, mut min_flag: i64, mut max_flag: i64) -> i64 {
    if min_flag == 0 {
        min_flag = find_min_proto_flag(method_flags);
    }
    if max_flag == 0 {
        max_flag = find_max_proto_flag(method_flags);
    }
    let mut version_flag = MIN_PROTO_FLAG;
    while version_flag <= MAX_PROTO_FLAG {
        if version_flag >= min_flag && version_flag <= max_flag {
            method_flags |= version_flag;
        } else {
            method_flags &= !version_flag;
        }
        version_flag <<= 1;
    }
    method_flags
}

/// php-src's `php_openssl_matches_wildcard_name()`.
fn matches_wildcard_name(subject_name: &[u8], cert_name: &[u8]) -> bool {
    if subject_name.eq_ignore_ascii_case(cert_name) {
        return true;
    }
    let Some(wildcard_index) = cert_name.iter().position(|name_byte| *name_byte == b'*') else {
        return false;
    };
    if cert_name[..wildcard_index].contains(&b'.') {
        return false;
    }
    let prefix_length = wildcard_index;
    if prefix_length > 0
        && (subject_name.len() < prefix_length
            || !subject_name[..prefix_length].eq_ignore_ascii_case(&cert_name[..prefix_length]))
    {
        return false;
    }
    let suffix_bytes = &cert_name[wildcard_index + 1..];
    let suffix_length = suffix_bytes.len();
    let subject_length = subject_name.len();
    if suffix_length + prefix_length <= subject_length {
        return subject_name[subject_length - suffix_length..].eq_ignore_ascii_case(suffix_bytes)
            && !subject_name[prefix_length..subject_length - suffix_length].contains(&b'.');
    }
    false
}

/// php-src's `EXPAND_IPV6_ADDRESS()`.
fn expand_ipv6_address(address_bytes: &[u8]) -> String {
    address_bytes
        .chunks(2)
        .map(|pair_bytes| {
            format!(
                "{:X}",
                u16::from(pair_bytes[0]) << 8 | u16::from(pair_bytes[1])
            )
        })
        .collect::<Vec<_>>()
        .join(":")
}

/// Option bytes as php-src prints them: a C string, up to a NUL.
fn show_c_text(text_bytes: &[u8]) -> String {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    String::from_utf8_lossy(&text_bytes[..text_end]).into_owned()
}

/// The text of a NUL-terminated C string.
fn read_c_text(text_pointer: *const c_char) -> String {
    if text_pointer.is_null() {
        return String::new();
    }
    // SAFETY: OpenSSL gives NUL-terminated strings.
    unsafe { CStr::from_ptr(text_pointer) }
        .to_string_lossy()
        .into_owned()
}

/// php-src's `php_openssl_matches_san_list()`: whether a subjectAltName
/// matches, and whether the certificate has a service identity (a DNS
/// name, URI or SRV name), which rules the CN out.
fn matches_san_list(peer_certificate: *mut ssl::X509, subject_name: &[u8]) -> (bool, bool) {
    let mut has_service_id = false;
    // SAFETY: the certificate is live; the names are freed below.
    let alt_names = unsafe {
        ssl::X509_get_ext_d2i(
            peer_certificate,
            ssl::NID_subject_alt_name,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    }
    .cast::<ssl::OPENSSL_STACK>();
    let subject_ipv6 = std::str::from_utf8(subject_name)
        .ok()
        .and_then(|subject_text| subject_text.parse::<std::net::Ipv6Addr>().ok())
        .map(|ipv6_address| expand_ipv6_address(&ipv6_address.octets()));
    // SAFETY: a null stack has 0 names (OpenSSL returns -1).
    let name_count = if alt_names.is_null() {
        0
    } else {
        unsafe { ssl::OPENSSL_sk_num(alt_names) }
    };
    let mut is_match = false;
    for name_index in 0..name_count {
        // SAFETY: the index is in the stack.
        let general_name =
            unsafe { ssl::OPENSSL_sk_value(alt_names, name_index) }.cast::<ssl::GENERAL_NAME>();
        if general_name.is_null() {
            continue;
        }
        // SAFETY: a GENERAL_NAME of the stack.
        let (name_type, name_value) =
            unsafe { ((*general_name).name_type, (*general_name).name_value) };
        match name_type {
            ssl::GEN_DNS => {
                has_service_id = true;
                let asn1_string = name_value.cast::<ssl::ASN1_STRING>();
                let mut utf8_pointer: *mut c_uchar = std::ptr::null_mut();
                // SAFETY: the name's string; the copy is freed below.
                let utf8_length =
                    unsafe { ssl::ASN1_STRING_to_UTF8(&mut utf8_pointer, asn1_string) };
                if utf8_length < 0 {
                    continue;
                }
                // SAFETY: OpenSSL gave utf8_length bytes.
                let mut cert_name =
                    unsafe { std::slice::from_raw_parts(utf8_pointer, utf8_length as usize) }
                        .to_vec();
                // SAFETY: allocated by OpenSSL.
                unsafe { ssl::OPENSSL_free(utf8_pointer.cast()) };
                // SAFETY: the name's string.
                let raw_length = unsafe { ssl::ASN1_STRING_length(asn1_string) };
                if raw_length as usize != cert_name.len() || cert_name.contains(&0) {
                    continue;
                }
                if cert_name.last() == Some(&b'.') {
                    cert_name.pop();
                }
                if matches_wildcard_name(subject_name, &cert_name) {
                    is_match = true;
                    break;
                }
            }
            ssl::GEN_IPADD => {
                let asn1_string = name_value.cast::<ssl::ASN1_STRING>();
                // SAFETY: the address's string.
                let (address_length, address_pointer) = unsafe {
                    (
                        ssl::ASN1_STRING_length(asn1_string),
                        ssl::ASN1_STRING_get0_data(asn1_string),
                    )
                };
                if address_pointer.is_null() {
                    continue;
                }
                // SAFETY: the string holds address_length bytes.
                let address_bytes = unsafe {
                    std::slice::from_raw_parts(address_pointer, address_length.max(0) as usize)
                };
                if address_length == 4 {
                    let address_text = format!(
                        "{}.{}.{}.{}",
                        address_bytes[0], address_bytes[1], address_bytes[2], address_bytes[3]
                    );
                    if address_text.as_bytes().eq_ignore_ascii_case(subject_name) {
                        is_match = true;
                        break;
                    }
                } else if address_length == 16
                    && let Some(subject_ipv6) = &subject_ipv6
                    && expand_ipv6_address(address_bytes).eq_ignore_ascii_case(subject_ipv6)
                {
                    is_match = true;
                    break;
                }
            }
            ssl::GEN_URI => has_service_id = true,
            ssl::GEN_OTHERNAME => {
                // SAFETY: an OTHERNAME starts with its type's ASN1_OBJECT.
                let type_object = unsafe { *name_value.cast::<*const ssl::ASN1_OBJECT>() };
                let mut oid_buffer = [0 as c_char; 32];
                // SAFETY: the buffer holds 32 bytes.
                let oid_length =
                    unsafe { ssl::OBJ_obj2txt(oid_buffer.as_mut_ptr(), 32, type_object, 1) };
                if oid_length > 0 && read_c_text(oid_buffer.as_ptr()) == "1.3.6.1.5.5.7.8.7" {
                    has_service_id = true;
                }
            }
            _ => {}
        }
    }
    if !alt_names.is_null() {
        // SAFETY: the stack and its names are ours.
        unsafe { ssl::OPENSSL_sk_pop_free(alt_names, Some(ssl::GENERAL_NAME_free)) };
    }
    (is_match, has_service_id)
}

/// php-src's `php_openssl_matches_common_name()`, with its warnings.
fn matches_common_name(
    native_context: &mut dyn NativeContext,
    peer_certificate: *mut ssl::X509,
    subject_name: &[u8],
) -> bool {
    // SAFETY: the certificate is live; the name entry belongs to it.
    let name_bytes = unsafe {
        let subject_entries = ssl::X509_get_subject_name(peer_certificate);
        let name_index = ssl::X509_NAME_get_index_by_NID(subject_entries, COMMON_NAME_NID, -1);
        let name_entry = if name_index == -1 {
            std::ptr::null_mut()
        } else {
            ssl::X509_NAME_get_entry(subject_entries, name_index)
        };
        if name_entry.is_null() {
            None
        } else {
            let name_string = ssl::X509_NAME_ENTRY_get_data(name_entry);
            let name_length = ssl::ASN1_STRING_length(name_string).max(0) as usize;
            let name_pointer = ssl::ASN1_STRING_get0_data(name_string);
            Some(std::slice::from_raw_parts(name_pointer, name_length).to_vec())
        }
    };
    let Some(cert_name) = name_bytes else {
        native_context.report_warning("Unable to locate peer certificate CN");
        return false;
    };
    let cert_text = String::from_utf8_lossy(&cert_name).into_owned();
    if cert_name.contains(&0) {
        let shown_name = &cert_name[..cert_name
            .iter()
            .position(|name_byte| *name_byte == 0)
            .unwrap_or(0)];
        native_context.report_warning(&format!(
            "Peer certificate CN=`{}' is malformed",
            String::from_utf8_lossy(shown_name)
        ));
        return false;
    }
    if matches_wildcard_name(subject_name, &cert_name) {
        return true;
    }
    native_context.report_warning(&format!(
        "Peer certificate CN=`{cert_text}' did not match expected CN=`{}'",
        String::from_utf8_lossy(subject_name)
    ));
    false
}

/// php-src's `verify_callback()`: `allow_self_signed` and `verify_depth`.
unsafe extern "C" fn check_verify_result(
    preverify_status: c_int,
    store_context: *mut ssl::X509_STORE_CTX,
) -> c_int {
    let mut verify_status = preverify_status;
    // SAFETY: libssl calls with a live store context of an SSL whose ex
    // data 0 is its layer's callback state.
    unsafe {
        let error_code = ssl::X509_STORE_CTX_get_error(store_context);
        let error_depth = ssl::X509_STORE_CTX_get_error_depth(store_context);
        let ssl_handle = ssl::X509_STORE_CTX_get_ex_data(
            store_context,
            ssl::SSL_get_ex_data_X509_STORE_CTX_idx(),
        )
        .cast::<ssl::SSL>();
        let callback_state = ssl::SSL_get_ex_data(ssl_handle, 0).cast::<CallbackState>();
        if callback_state.is_null() {
            return verify_status;
        }
        let callback_state = &*callback_state;
        if error_code == ssl::X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT
            && callback_state.allows_self_signed.get()
        {
            verify_status = 1;
        }
        // php-src compares as unsigned numbers.
        if (error_depth as u64) > (callback_state.verify_depth.get() as u64) {
            verify_status = 0;
            ssl::X509_STORE_CTX_set_error(store_context, ssl::X509_V_ERR_CERT_CHAIN_TOO_LONG);
        }
    }
    verify_status
}

/// php-src's `php_openssl_passwd_callback()`: the `passphrase` option.
unsafe extern "C" fn copy_passphrase(
    password_buffer: *mut c_char,
    buffer_size: c_int,
    _is_verify: c_int,
    callback_data: *mut c_void,
) -> c_int {
    // SAFETY: the data is the layer's callback state.
    let callback_state = unsafe { &*callback_data.cast::<CallbackState>() };
    let passphrase_text = callback_state.passphrase_text.borrow();
    let Some(passphrase_text) = passphrase_text.as_ref() else {
        return 0;
    };
    let passphrase_bytes = passphrase_text.as_bytes_with_nul();
    if passphrase_bytes.len() - 1 < (buffer_size as usize).saturating_sub(1) {
        // SAFETY: the buffer holds buffer_size bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(
                passphrase_bytes.as_ptr().cast(),
                password_buffer,
                passphrase_bytes.len(),
            );
        }
        return (passphrase_bytes.len() - 1) as c_int;
    }
    0
}

/// php-src's `php_openssl_server_sni_callback()`.
unsafe extern "C" fn select_sni_context(
    ssl_handle: *mut ssl::SSL,
    _alert_code: *mut c_int,
    _callback_data: *mut c_void,
) -> c_int {
    // SAFETY: libssl calls with a live SSL whose ex data 0 is its layer's
    // callback state.
    unsafe {
        let server_name = ssl::SSL_get_servername(ssl_handle, ssl::TLSEXT_NAMETYPE_host_name);
        if server_name.is_null() {
            return ssl::SSL_TLSEXT_ERR_NOACK;
        }
        let callback_state = ssl::SSL_get_ex_data(ssl_handle, 0).cast::<CallbackState>();
        if callback_state.is_null() {
            return ssl::SSL_TLSEXT_ERR_NOACK;
        }
        let server_name = CStr::from_ptr(server_name).to_bytes();
        for (cert_name, sni_context) in (*callback_state).sni_cert_items.borrow().iter() {
            if matches_wildcard_name(server_name, cert_name.as_bytes()) {
                ssl::SSL_set_SSL_CTX(ssl_handle, *sni_context);
                return ssl::SSL_TLSEXT_ERR_OK;
            }
        }
    }
    ssl::SSL_TLSEXT_ERR_NOACK
}

/// php-src's `php_openssl_server_alpn_callback()`.
unsafe extern "C" fn select_alpn_protocol(
    _ssl_handle: *mut ssl::SSL,
    output_data: *mut *const c_uchar,
    output_length: *mut c_uchar,
    client_list: *const c_uchar,
    client_length: c_uint,
    callback_data: *mut c_void,
) -> c_int {
    // SAFETY: the data is the layer's callback state; libssl gives the
    // client's list.
    unsafe {
        let callback_state = &*callback_data.cast::<CallbackState>();
        let server_list = callback_state.alpn_protocol_bytes.borrow();
        if ssl::SSL_select_next_proto(
            output_data.cast(),
            output_length,
            server_list.as_ptr(),
            server_list.len() as c_uint,
            client_list,
            client_length,
        ) != ssl::OPENSSL_NPN_NEGOTIATED
        {
            return ssl::SSL_TLSEXT_ERR_NOACK;
        }
    }
    ssl::SSL_TLSEXT_ERR_OK
}

/// php-src's `php_openssl_info_callback()`: rate-limits handshakes a
/// client starts (`php_openssl_limit_handshake_reneg()`).
unsafe extern "C" fn watch_handshake_start(
    ssl_handle: *const ssl::SSL,
    callback_where: c_int,
    _callback_result: c_int,
) {
    if callback_where & ssl::SSL_CB_HANDSHAKE_START == 0 {
        return;
    }
    // SAFETY: the SSL's ex data 0 is its layer's callback state.
    let callback_state = unsafe { ssl::SSL_get_ex_data(ssl_handle, 0) }.cast::<CallbackState>();
    if callback_state.is_null() {
        return;
    }
    // SAFETY: as above.
    let callback_state = unsafe { &*callback_state };
    let mut reneg_bucket = callback_state.reneg_bucket.borrow_mut();
    let Some(reneg_bucket) = reneg_bucket.as_mut() else {
        return;
    };
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64);
    if reneg_bucket.previous_handshake == 0 {
        reneg_bucket.previous_handshake = now_seconds;
        return;
    }
    let elapsed_seconds = now_seconds - reneg_bucket.previous_handshake;
    reneg_bucket.previous_handshake = now_seconds;
    let window_rate = if reneg_bucket.reneg_window == 0 {
        0
    } else {
        reneg_bucket.reneg_limit / reneg_bucket.reneg_window
    };
    reneg_bucket.token_count -= (elapsed_seconds * window_rate) as f32;
    if reneg_bucket.token_count < 0.0 {
        reneg_bucket.token_count = 0.0;
    }
    reneg_bucket.token_count += 1.0;
    if reneg_bucket.token_count > reneg_bucket.reneg_limit as f32 {
        reneg_bucket.should_close = true;
        reneg_bucket.is_callback_due = reneg_bucket.has_callback;
        if !reneg_bucket.has_callback {
            callback_state
                .pending_warning_items
                .borrow_mut()
                .push("SSL: client-initiated handshake rate limit exceeded by peer".to_string());
        }
    }
}

/// php-src's `php_openssl_alpn_protos_parse()`: `a,b` as length-prefixed
/// names; `None` when a name is too long.
fn parse_alpn_protocols(protocol_text: &[u8]) -> Option<Vec<u8>> {
    if protocol_text.len() >= 65535 {
        return None;
    }
    let mut output_bytes = vec![0u8; protocol_text.len() + 1];
    let mut start_index = 0;
    for byte_index in 0..=protocol_text.len() {
        if byte_index == protocol_text.len() || protocol_text[byte_index] == b',' {
            if byte_index - start_index > 255 {
                return None;
            }
            output_bytes[start_index] = (byte_index - start_index) as u8;
            start_index = byte_index + 1;
        } else {
            output_bytes[byte_index + 1] = protocol_text[byte_index];
        }
    }
    Some(output_bytes)
}

/// php-src's `php_openssl_load_stream_cafile()`: the certificates of a CA
/// file OpenSSL couldn't load, read through PHP's streams; how many.
fn load_stream_ca_file(
    native_context: &mut dyn NativeContext,
    certificate_store: *mut ssl::X509_STORE,
    ca_file: &[u8],
) -> usize {
    let shown_file = String::from_utf8_lossy(ca_file).into_owned();
    let open_result = php_stream::open_stream(
        native_context,
        ca_file,
        b"rb",
        StreamOpenFlag::default(),
        None,
    );
    let Ok(Some(resource_handle)) = open_result else {
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Warning,
            format!("failed loading cafile stream: `{shown_file}'"),
        );
        return 0;
    };
    let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) else {
        return 0;
    };
    if !php_stream.is_local_stream() || php_stream::is_url_path(native_context, ca_file) {
        php_stream::close_stream_resource(native_context, &resource_handle);
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Warning,
            "remote cafile streams are disabled for security purposes".to_string(),
        );
        return 0;
    }
    let mut added_count = 0;
    let mut block_bytes: Option<Vec<u8>> = None;
    while let Some(line_bytes) = php_stream.read_line(native_context, None) {
        match &mut block_bytes {
            None => {
                if line_bytes == b"-----BEGIN CERTIFICATE-----\n"
                    || line_bytes == b"-----BEGIN CERTIFICATE-----\r\n"
                {
                    block_bytes = Some(line_bytes);
                }
            }
            Some(current_block) => {
                current_block.extend_from_slice(&line_bytes);
                if line_bytes == b"-----END CERTIFICATE-----"
                    || line_bytes == b"-----END CERTIFICATE-----\n"
                    || line_bytes == b"-----END CERTIFICATE-----\r\n"
                {
                    let certificate_bytes = block_bytes.take().unwrap_or_default();
                    if add_pem_certificate(certificate_store, &certificate_bytes) {
                        added_count += 1;
                    }
                }
            }
        }
    }
    php_stream::close_stream_resource(native_context, &resource_handle);
    if added_count == 0 {
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Warning,
            format!("no valid certs found cafile stream: `{shown_file}'"),
        );
    }
    added_count
}

/// Adds one PEM certificate to a store.
fn add_pem_certificate(certificate_store: *mut ssl::X509_STORE, pem_bytes: &[u8]) -> bool {
    // SAFETY: the BIO reads the bytes, which outlive it; the certificate
    // is freed after the store took its own reference.
    unsafe {
        let memory_bio = ssl::BIO_new_mem_buf(pem_bytes.as_ptr().cast(), pem_bytes.len() as c_int);
        if memory_bio.is_null() {
            return false;
        }
        let pem_certificate =
            ssl::PEM_read_bio_X509(memory_bio, std::ptr::null_mut(), None, std::ptr::null_mut());
        ssl::BIO_free(memory_bio);
        if pem_certificate.is_null() {
            return false;
        }
        let is_added = ssl::X509_STORE_add_cert(certificate_store, pem_certificate) != 0;
        ssl::X509_free(pem_certificate);
        is_added
    }
}

/// The error texts OpenSSL queued, each on its line (php-src's loop in
/// `php_openssl_handle_ssl_error()`, which starts with the code it took).
fn collect_error_texts(mut error_code: std::ffi::c_ulong) -> String {
    let mut error_lines = Vec::new();
    loop {
        let mut text_buffer = [0 as c_char; 512];
        // SAFETY: the buffer holds 512 bytes.
        unsafe { ssl::ERR_error_string_n(error_code, text_buffer.as_mut_ptr(), 512) };
        error_lines.push(read_c_text(text_buffer.as_ptr()));
        // SAFETY: reads the thread's error queue.
        error_code = unsafe { ssl::ERR_get_error() };
        if error_code == 0 {
            break;
        }
    }
    error_lines.join("\n")
}

impl TlsSocketLayer {
    /// php-src's `php_openssl_handle_ssl_error()`: whether to retry; the
    /// warnings go to `warning_items`.
    fn handle_ssl_error(
        &mut self,
        socket_state: &mut CryptoSocketState,
        call_result: c_int,
        is_init: bool,
        warning_items: &mut Vec<String>,
    ) -> bool {
        let os_error = io::Error::last_os_error().raw_os_error().unwrap_or(0);
        // SAFETY: the handle is live.
        let error_kind = unsafe { ssl::SSL_get_error(self.ssl_handle, call_result) };
        match error_kind {
            ssl::SSL_ERROR_ZERO_RETURN => false,
            ssl::SSL_ERROR_WANT_READ | ssl::SSL_ERROR_WANT_WRITE => {
                self.last_error_number = libc::EAGAIN;
                if is_init {
                    true
                } else {
                    socket_state.is_blocking
                }
            }
            // SAFETY: reads the thread's error queue.
            ssl::SSL_ERROR_SYSCALL if unsafe { ssl::ERR_peek_error() } == 0 => {
                self.last_error_number = os_error;
                if call_result == 0 {
                    // SAFETY: the handle is live.
                    unsafe {
                        ssl::SSL_set_shutdown(
                            self.ssl_handle,
                            ssl::SSL_SENT_SHUTDOWN | ssl::SSL_RECEIVED_SHUTDOWN,
                        );
                    }
                    socket_state.is_eof = true;
                } else {
                    warning_items.push(format!("SSL: {}", describe_error_number(os_error)));
                }
                false
            }
            _ => {
                // SAFETY: reads the thread's error queue.
                let error_code = unsafe { ssl::ERR_get_error() };
                if ssl::ERR_GET_REASON(error_code) == ssl::SSL_R_NO_SHARED_CIPHER {
                    warning_items.push(
                        "SSL_R_NO_SHARED_CIPHER: no suitable shared cipher could be used.  This could be because the server is missing an SSL certificate (local_cert context option)".to_string(),
                    );
                } else {
                    warning_items.push(format!(
                        "SSL operation failed with code {error_kind}. OpenSSL Error messages:\n{}",
                        collect_error_texts(error_code)
                    ));
                }
                self.last_error_number = 0;
                false
            }
        }
    }

    /// Frees the `SSL` and its contexts.
    fn free_tls_handles(&mut self) {
        // SAFETY: the layer owns its handles.
        unsafe {
            if !self.ssl_handle.is_null() {
                ssl::SSL_free(self.ssl_handle);
                self.ssl_handle = std::ptr::null_mut();
            }
            if !self.ssl_context.is_null() {
                ssl::SSL_CTX_free(self.ssl_context);
                self.ssl_context = std::ptr::null_mut();
            }
            for (_, sni_context) in self.callback_state.sni_cert_items.borrow_mut().drain(..) {
                ssl::SSL_CTX_free(sni_context);
            }
        }
    }

    /// Takes the warnings libssl's callbacks left.
    fn take_callback_warnings(&self, warning_items: &mut Vec<String>) {
        warning_items.append(&mut self.callback_state.pending_warning_items.borrow_mut());
    }

    /// php-src's `php_openssl_enable_peer_verification()`.
    fn enable_peer_verification(
        &self,
        native_context: &mut dyn NativeContext,
        ssl_context: *mut ssl::SSL_CTX,
        stream_context: Option<&ResourceHandle>,
    ) -> bool {
        let mut ca_file = find_string_option(native_context, stream_context, "cafile");
        let mut ca_path = find_string_option(native_context, stream_context, "capath");
        match &ca_file {
            None => {
                ca_file = native_context
                    .read_ini_value("openssl.cafile")
                    .map(|setting_value| setting_value.get_byte_slice().to_vec())
                    .filter(|setting_bytes| !setting_bytes.is_empty());
            }
            Some(ca_file) if !self.is_client => {
                let file_text = make_c_string(ca_file);
                // SAFETY: the name list goes to the context.
                let name_stack = unsafe { ssl::SSL_load_client_CA_file(file_text.as_ptr()) };
                if name_stack.is_null() {
                    native_context.report_diagnostic(
                        nphp_ext_api::DiagnosticLevel::Warning,
                        "SSL: failed loading CA names from cafile".to_string(),
                    );
                    return false;
                }
                // SAFETY: the context takes the list.
                unsafe { ssl::SSL_CTX_set_client_CA_list(ssl_context, name_stack) };
            }
            Some(_) => {}
        }
        if ca_path.is_none() {
            ca_path = native_context
                .read_ini_value("openssl.capath")
                .map(|setting_value| setting_value.get_byte_slice().to_vec())
                .filter(|setting_bytes| !setting_bytes.is_empty());
        }
        if ca_file.is_some() || ca_path.is_some() {
            let file_text = ca_file.as_deref().map(make_c_string);
            let path_text = ca_path.as_deref().map(make_c_string);
            // SAFETY: the context is live; the names are NUL-terminated.
            let is_loaded = unsafe {
                ssl::SSL_CTX_load_verify_locations(
                    ssl_context,
                    file_text
                        .as_ref()
                        .map_or(std::ptr::null(), |file_text| file_text.as_ptr()),
                    path_text
                        .as_ref()
                        .map_or(std::ptr::null(), |path_text| path_text.as_ptr()),
                )
            } != 0;
            if !is_loaded {
                // SAFETY: clears the thread's error queue.
                unsafe { ssl::ERR_clear_error() };
                if let Some(ca_file) = &ca_file
                    && load_stream_ca_file(
                        native_context,
                        // SAFETY: the context is live.
                        unsafe { ssl::SSL_CTX_get_cert_store(ssl_context) },
                        ca_file,
                    ) == 0
                {
                    return false;
                }
            }
        } else if self.is_client
            // SAFETY: the context is live.
            && unsafe { ssl::SSL_CTX_set_default_verify_paths(ssl_context) } == 0
        {
            native_context.report_warning(
                "Unable to set default verify locations and no CA settings specified",
            );
            return false;
        }
        // SAFETY: the context is live.
        unsafe {
            ssl::SSL_CTX_set_verify(ssl_context, ssl::SSL_VERIFY_PEER, Some(check_verify_result))
        };
        true
    }

    /// php-src's `php_openssl_set_local_cert()`.
    fn set_local_cert(
        &self,
        native_context: &mut dyn NativeContext,
        ssl_context: *mut ssl::SSL_CTX,
        stream_context: Option<&ResourceHandle>,
    ) -> bool {
        let Some(cert_file) = find_string_option(native_context, stream_context, "local_cert")
        else {
            return true;
        };
        let shown_cert = show_c_text(&cert_file);
        let Ok(Some(mut resolved_path)) = check_file_path(
            native_context,
            &cert_file,
            0,
            false,
            false,
            Some("local_cert in ssl stream context"),
        ) else {
            native_context.report_warning(&format!(
                "Unable to get real path of certificate file `{shown_cert}'"
            ));
            return false;
        };
        let path_text = make_c_string(&resolved_path);
        // SAFETY: the context is live; the path is NUL-terminated.
        if unsafe { ssl::SSL_CTX_use_certificate_chain_file(ssl_context, path_text.as_ptr()) } != 1
        {
            native_context.report_warning(&format!(
                "Unable to set local cert chain file `{shown_cert}'; Check that your cafile/capath settings include details of your certificate and its issuer"
            ));
            return false;
        }
        if let Some(private_key) = find_string_option(native_context, stream_context, "local_pk") {
            match check_file_path(
                native_context,
                &private_key,
                0,
                false,
                false,
                Some("local_pk in ssl stream context"),
            ) {
                Ok(Some(key_path)) => resolved_path = key_path,
                _ => {
                    native_context.report_warning(&format!(
                        "Unable to get real path of private key file `{}'",
                        show_c_text(&private_key)
                    ));
                    return false;
                }
            }
        }
        let key_text = make_c_string(&resolved_path);
        // SAFETY: the context is live; the path is NUL-terminated.
        if unsafe {
            ssl::SSL_CTX_use_PrivateKey_file(ssl_context, key_text.as_ptr(), ssl::SSL_FILETYPE_PEM)
        } != 1
        {
            native_context.report_warning(&format!(
                "Unable to set private key file `{}'",
                String::from_utf8_lossy(&resolved_path)
            ));
            return false;
        }
        // SAFETY: the context is live.
        if unsafe { ssl::SSL_CTX_check_private_key(ssl_context) } == 0 {
            native_context.report_warning("Private key does not match certificate!");
        }
        true
    }

    /// php-src's `php_openssl_set_server_specific_opts()` and
    /// `php_openssl_set_server_dh_param()`.
    fn set_server_options(
        &self,
        native_context: &mut dyn NativeContext,
        ssl_context: *mut ssl::SSL_CTX,
        stream_context: Option<&ResourceHandle>,
    ) -> bool {
        // SAFETY: the context is live.
        let mut option_bits = unsafe { ssl::SSL_CTX_get_options(ssl_context) };
        if find_ssl_option(stream_context, "rsa_key_size").is_some() {
            native_context.report_warning("rsa_key_size context option has been removed");
        }
        if let Some(dh_value) = find_ssl_option(stream_context, "dh_param") {
            let Ok(dh_path) = native_context.convert_to_string(&dh_value) else {
                return false;
            };
            let path_text = make_c_string(dh_path.get_byte_slice());
            // SAFETY: the BIO is freed below; the key goes to the context.
            unsafe {
                let file_bio = ssl::BIO_new_file(path_text.as_ptr(), c"rb".as_ptr());
                if file_bio.is_null() {
                    native_context.report_warning("Invalid dh_param");
                    return false;
                }
                let dh_key = ssl::PEM_read_bio_Parameters(file_bio, std::ptr::null_mut());
                ssl::BIO_free(file_bio);
                if dh_key.is_null() {
                    native_context.report_warning("Failed reading DH params");
                    return false;
                }
                if ssl::SSL_CTX_set0_tmp_dh_pkey(ssl_context, dh_key) == 0 {
                    native_context.report_warning("Failed assigning DH params");
                    ssl::EVP_PKEY_free(dh_key);
                    return false;
                }
            }
        }
        // `single_dh_use`: SSL_OP_SINGLE_DH_USE is 0 in OpenSSL 3.
        if is_option_true(native_context, stream_context, "honor_cipher_order").unwrap_or(true) {
            option_bits |= ssl::SSL_OP_CIPHER_SERVER_PREFERENCE;
        }
        // SAFETY: the context is live.
        unsafe { ssl::SSL_CTX_set_options(ssl_context, option_bits) };
        true
    }

    /// php-src's `php_openssl_create_sni_server_ctx()`.
    fn create_sni_context(
        native_context: &mut dyn NativeContext,
        cert_path: &[u8],
        key_path: &[u8],
    ) -> Option<*mut ssl::SSL_CTX> {
        // SAFETY: a new context, freed on failure.
        unsafe {
            let sni_context = ssl::SSL_CTX_new(ssl::TLS_server_method());
            if sni_context.is_null() {
                native_context.report_warning("Failed to create the SSL context");
                return None;
            }
            let cert_text = make_c_string(cert_path);
            if ssl::SSL_CTX_use_certificate_chain_file(sni_context, cert_text.as_ptr()) != 1 {
                native_context.report_warning(&format!(
                    "Failed setting local cert chain file `{}'; check that your cafile/capath settings include details of your certificate and its issuer",
                    String::from_utf8_lossy(cert_path)
                ));
                ssl::SSL_CTX_free(sni_context);
                return None;
            }
            let key_text = make_c_string(key_path);
            if ssl::SSL_CTX_use_PrivateKey_file(
                sni_context,
                key_text.as_ptr(),
                ssl::SSL_FILETYPE_PEM,
            ) != 1
            {
                native_context.report_warning(&format!(
                    "Failed setting private key from file `{}'",
                    String::from_utf8_lossy(key_path)
                ));
                ssl::SSL_CTX_free(sni_context);
                return None;
            }
            Some(sni_context)
        }
    }

    /// php-src's `php_openssl_enable_server_sni()`.
    fn enable_server_sni(
        &mut self,
        native_context: &mut dyn NativeContext,
        stream_context: Option<&ResourceHandle>,
        must_verify_peer: bool,
    ) -> bool {
        if is_option_true(native_context, stream_context, "SNI_enabled") == Some(false) {
            return true;
        }
        let Some(certs_value) = find_ssl_option(stream_context, "SNI_server_certs") else {
            return true;
        };
        let PhpValue::Array(cert_array) = certs_value else {
            native_context.report_warning(
                "SNI_server_certs requires an array mapping host names to cert paths",
            );
            return false;
        };
        if cert_array.is_empty() {
            native_context.report_warning("SNI_server_certs host cert array must not be empty");
            return false;
        }
        for (array_key, cert_value) in cert_array.iterate_entry_items() {
            let ArrayKey::String(host_name) = array_key else {
                native_context
                    .report_warning("SNI_server_certs array requires string host name keys");
                return false;
            };
            let sni_context = match cert_value.resolve_reference() {
                PhpValue::Array(path_array) => {
                    let Some(local_cert) =
                        path_array.get_value(&ArrayKey::String(PhpString::from("local_cert")))
                    else {
                        native_context.report_warning("local_cert not present in the array");
                        return false;
                    };
                    let Ok(cert_text) = native_context.convert_to_string(&local_cert.clone())
                    else {
                        return false;
                    };
                    let Ok(Some(cert_path)) = check_file_path(
                        native_context,
                        cert_text.get_byte_slice(),
                        0,
                        false,
                        false,
                        Some("SNI_server_certs local_cert in ssl stream context"),
                    ) else {
                        native_context.report_warning(&format!(
                            "Failed setting local cert chain file `{}'; could not open file",
                            cert_text.convert_to_lossy_text()
                        ));
                        return false;
                    };
                    let Some(local_pk) =
                        path_array.get_value(&ArrayKey::String(PhpString::from("local_pk")))
                    else {
                        native_context.report_warning("local_pk not present in the array");
                        return false;
                    };
                    let Ok(key_text) = native_context.convert_to_string(&local_pk.clone()) else {
                        return false;
                    };
                    let Ok(Some(key_path)) = check_file_path(
                        native_context,
                        key_text.get_byte_slice(),
                        0,
                        false,
                        false,
                        Some("SNI_server_certs local_pk in ssl stream context"),
                    ) else {
                        native_context.report_warning(&format!(
                            "Failed setting local private key file `{}';  could not open file",
                            key_text.convert_to_lossy_text()
                        ));
                        return false;
                    };
                    Self::create_sni_context(native_context, &cert_path, &key_path)
                }
                PhpValue::String(cert_text) => {
                    match check_file_path(
                        native_context,
                        cert_text.get_byte_slice(),
                        0,
                        false,
                        false,
                        Some("SNI_server_certs in ssl stream context"),
                    ) {
                        Ok(Some(cert_path)) => {
                            Self::create_sni_context(native_context, &cert_path, &cert_path)
                        }
                        _ => {
                            native_context.report_warning(&format!(
                                "Failed setting local cert chain file `{}'; file not found",
                                cert_text.convert_to_lossy_text()
                            ));
                            None
                        }
                    }
                }
                _ => {
                    native_context.report_warning(
                        "SNI_server_certs options values must be of type array|string",
                    );
                    None
                }
            };
            let Some(sni_context) = sni_context else {
                return false;
            };
            self.callback_state
                .sni_cert_items
                .borrow_mut()
                .push((make_c_string(host_name.get_byte_slice()), sni_context));
            if !must_verify_peer {
                // SAFETY: the context is live.
                unsafe { ssl::SSL_CTX_set_verify(sni_context, ssl::SSL_VERIFY_NONE, None) };
            } else if !self.enable_peer_verification(native_context, sni_context, stream_context) {
                return false;
            }
        }
        // SAFETY: the context is live; the callback has libssl's type.
        unsafe {
            let callback_function: ssl::SSL_servername_cb = select_sni_context;
            ssl::SSL_CTX_callback_ctrl(
                self.ssl_context,
                ssl::SSL_CTRL_SET_TLSEXT_SERVERNAME_CB,
                Some(std::mem::transmute::<
                    ssl::SSL_servername_cb,
                    unsafe extern "C" fn(),
                >(callback_function)),
            );
        }
        true
    }

    /// php-src's `php_openssl_init_server_reneg_limit()`.
    fn init_reneg_limit(
        &mut self,
        native_context: &mut dyn NativeContext,
        stream_context: Option<&ResourceHandle>,
    ) {
        let reneg_limit = find_ssl_option(stream_context, "reneg_limit")
            .map_or(DEFAULT_RENEG_LIMIT, |limit_value| {
                native_context.convert_to_int(&limit_value)
            });
        if reneg_limit < 0 {
            return;
        }
        let reneg_window = find_ssl_option(stream_context, "reneg_window")
            .map_or(DEFAULT_RENEG_WINDOW, |window_value| {
                native_context.convert_to_int(&window_value)
            });
        *self.callback_state.reneg_bucket.borrow_mut() = Some(RenegBucket {
            previous_handshake: 0,
            reneg_limit,
            reneg_window,
            token_count: 0.0,
            should_close: false,
            has_callback: find_ssl_option(stream_context, "reneg_limit_callback").is_some(),
            is_callback_due: false,
        });
        // SAFETY: the handle is live.
        unsafe { ssl::SSL_set_info_callback(self.ssl_handle, Some(watch_handshake_start)) };
    }

    /// php-src's `php_openssl_setup_crypto()`.
    fn setup_tls(
        &mut self,
        native_context: &mut dyn NativeContext,
        socket_state: &mut CryptoSocketState,
        stream_context: Option<&ResourceHandle>,
        crypto_method: i64,
        session_source: Option<CryptoSessionSource>,
    ) -> bool {
        if !self.ssl_handle.is_null() {
            if socket_state.is_blocking {
                native_context.report_warning("SSL/TLS already set-up for this stream");
                return false;
            }
            return true;
        }
        // SAFETY: clears the thread's error queue.
        unsafe { ssl::ERR_clear_error() };
        self.is_client = crypto_method & CRYPTO_CLIENT_FLAG != 0;
        let mut method_flags = crypto_method & !CRYPTO_CLIENT_FLAG;
        // SAFETY: a new context, which the layer owns.
        self.ssl_context = unsafe {
            ssl::SSL_CTX_new(if self.is_client {
                ssl::TLS_client_method()
            } else {
                ssl::TLS_server_method()
            })
        };
        if self.ssl_context.is_null() {
            native_context.report_warning("SSL context creation failure");
            return false;
        }
        let ssl_context = self.ssl_context;
        let min_version = find_ssl_option(stream_context, "min_proto_version")
            .map_or(0, |version_value| {
                native_context.convert_to_int(&version_value)
            });
        let max_version = find_ssl_option(stream_context, "max_proto_version")
            .map_or(0, |version_value| {
                native_context.convert_to_int(&version_value)
            });
        method_flags = limit_proto_flags(method_flags, min_version, max_version);
        let mut option_bits = ssl::SSL_OP_ALL;
        if is_option_true(native_context, stream_context, "no_ticket") == Some(true) {
            option_bits |= ssl::SSL_OP_NO_TICKET;
        }
        option_bits &= !ssl::SSL_OP_DONT_INSERT_EMPTY_FRAGMENTS;
        option_bits |= ssl::SSL_OP_IGNORE_UNEXPECTED_EOF;
        if is_option_true(native_context, stream_context, "disable_compression") != Some(false) {
            option_bits |= ssl::SSL_OP_NO_COMPRESSION;
        }
        let must_verify_peer =
            is_option_true(native_context, stream_context, "verify_peer") != Some(false);
        self.callback_state
            .allows_self_signed
            .set(is_option_true(native_context, stream_context, "allow_self_signed") == Some(true));
        self.callback_state.verify_depth.set(
            find_ssl_option(stream_context, "verify_depth")
                .map_or(DEFAULT_VERIFY_DEPTH, |depth_value| {
                    native_context.convert_to_int(&depth_value)
                }),
        );
        if !must_verify_peer {
            // SAFETY: the context is live.
            unsafe { ssl::SSL_CTX_set_verify(ssl_context, ssl::SSL_VERIFY_NONE, None) };
        } else if !self.enable_peer_verification(native_context, ssl_context, stream_context) {
            return false;
        }
        if let Some(passphrase_bytes) =
            find_string_option(native_context, stream_context, "passphrase")
        {
            *self.callback_state.passphrase_text.borrow_mut() =
                Some(make_c_string(&passphrase_bytes));
            let state_pointer: *const CallbackState = &*self.callback_state;
            // SAFETY: the state lives as long as the layer and its context.
            unsafe {
                ssl::SSL_CTX_set_default_passwd_cb_userdata(
                    ssl_context,
                    state_pointer.cast_mut().cast(),
                );
                ssl::SSL_CTX_set_default_passwd_cb(ssl_context, Some(copy_passphrase));
            }
        }
        let cipher_list = find_string_option(native_context, stream_context, "ciphers")
            .map_or_else(
                || DEFAULT_STREAM_CIPHERS.to_owned(),
                |cipher_bytes| make_c_string(&cipher_bytes),
            );
        // SAFETY: the context is live; the list is NUL-terminated.
        if unsafe { ssl::SSL_CTX_set_cipher_list(ssl_context, cipher_list.as_ptr()) } != 1 {
            return false;
        }
        if let Some(level_value) = find_ssl_option(stream_context, "security_level") {
            let security_level = native_context.convert_to_int(&level_value);
            if !(0..=5).contains(&security_level) {
                native_context.report_warning("Security level must be between 0 and 5");
            }
            // SAFETY: the context is live.
            unsafe { ssl::SSL_CTX_set_security_level(ssl_context, security_level as c_int) };
        }
        if let Some(alpn_text) =
            find_string_option(native_context, stream_context, "alpn_protocols")
        {
            let Some(alpn_bytes) = parse_alpn_protocols(&alpn_text) else {
                native_context
                    .report_warning("Failed parsing comma-separated TLS ALPN protocol string");
                // SAFETY: the context is ours.
                unsafe { ssl::SSL_CTX_free(ssl_context) };
                self.ssl_context = std::ptr::null_mut();
                return false;
            };
            if self.is_client {
                // SAFETY: the context copies the list.
                let alpn_status = unsafe {
                    ssl::SSL_CTX_set_alpn_protos(
                        ssl_context,
                        alpn_bytes.as_ptr(),
                        alpn_bytes.len() as c_uint,
                    )
                };
                if alpn_status != 0 {
                    native_context.report_warning(
                        "Failed setting TLS ALPN protocols, protocol names must not be empty",
                    );
                    // SAFETY: the context is ours.
                    unsafe { ssl::SSL_CTX_free(ssl_context) };
                    self.ssl_context = std::ptr::null_mut();
                    return false;
                }
            } else {
                *self.callback_state.alpn_protocol_bytes.borrow_mut() = alpn_bytes;
                let state_pointer: *const CallbackState = &*self.callback_state;
                // SAFETY: the state lives as long as the context.
                unsafe {
                    ssl::SSL_CTX_set_alpn_select_cb(
                        ssl_context,
                        Some(select_alpn_protocol),
                        state_pointer.cast_mut().cast(),
                    );
                }
            }
        }
        if !self.set_local_cert(native_context, ssl_context, stream_context) {
            return false;
        }
        // SAFETY: the context is live.
        unsafe {
            ssl::SSL_CTX_set_options(ssl_context, option_bits);
            ssl::nphp_openssl_set_proto_versions(
                ssl_context,
                map_proto_version(find_min_proto_flag(method_flags)),
                map_proto_version(find_max_proto_flag(method_flags)),
            );
        }
        if !self.is_client
            && stream_context.is_some()
            && !self.set_server_options(native_context, ssl_context, stream_context)
        {
            return false;
        }
        // SAFETY: a new handle, which the layer owns.
        self.ssl_handle = unsafe { ssl::SSL_new(ssl_context) };
        let state_pointer: *const CallbackState = &*self.callback_state;
        if self.ssl_handle.is_null()
            // SAFETY: the handle is live; the state outlives it.
            || unsafe { ssl::SSL_set_ex_data(self.ssl_handle, 0, state_pointer.cast_mut().cast()) }
                == 0
        {
            native_context.report_warning("SSL handle creation failure");
            // SAFETY: the context is ours.
            unsafe { ssl::SSL_CTX_free(ssl_context) };
            self.ssl_context = std::ptr::null_mut();
            return false;
        }
        // SAFETY: the handle is live.
        if unsafe { ssl::SSL_set_fd(self.ssl_handle, socket_state.file_descriptor) } == 0 {
            let mut warning_items = Vec::new();
            self.handle_ssl_error(socket_state, 0, true, &mut warning_items);
            for warning_text in warning_items {
                native_context.report_warning(&warning_text);
            }
        }
        if !self.is_client
            && !self.enable_server_sni(native_context, stream_context, must_verify_peer)
        {
            return false;
        }
        if !self.is_client {
            self.init_reneg_limit(native_context, stream_context);
        }
        // SAFETY: the handle is live.
        unsafe {
            ssl::SSL_ctrl(
                self.ssl_handle,
                ssl::SSL_CTRL_MODE,
                ssl::SSL_MODE_RELEASE_BUFFERS,
                std::ptr::null_mut(),
            );
        }
        match session_source {
            None => {}
            Some(CryptoSessionSource::PlainStream) => {
                native_context
                    .report_warning("Supplied session stream must be an SSL enabled stream");
            }
            Some(CryptoSessionSource::SessionPointer(0)) => {
                native_context.report_warning("Supplied SSL session stream is not initialized");
            }
            Some(CryptoSessionSource::SessionPointer(session_pointer)) => {
                // SAFETY: the session stream's live handle.
                unsafe {
                    ssl::SSL_copy_session_id(self.ssl_handle, session_pointer as *const ssl::SSL);
                }
            }
        }
        true
    }

    /// php-src's `php_openssl_enable_client_sni()`.
    fn enable_client_sni(
        &self,
        native_context: &mut dyn NativeContext,
        stream_context: Option<&ResourceHandle>,
    ) {
        if is_option_true(native_context, stream_context, "SNI_enabled") == Some(false) {
            return;
        }
        let server_name = find_string_option(native_context, stream_context, "peer_name")
            .or_else(|| self.url_name.clone());
        if let Some(server_name) = server_name {
            let name_text = make_c_string(&server_name);
            // SAFETY: the handle is live; libssl copies the name.
            unsafe { ssl::nphp_openssl_set_server_name(self.ssl_handle, name_text.as_ptr()) };
        }
    }

    /// php-src's `php_openssl_capture_peer_certs()`: whether the context
    /// took the certificate.
    fn capture_peer_certs(
        &self,
        native_context: &mut dyn NativeContext,
        stream_context: &ResourceHandle,
        peer_certificate: &mut OwnedCertificate,
    ) -> bool {
        let mut is_captured = false;
        let context_handle = Some(stream_context);
        if is_option_true(native_context, context_handle, "capture_peer_cert") == Some(true) {
            let owned_certificate = OwnedCertificate::create_from(peer_certificate.take_pointer());
            if let Ok(certificate_value) =
                make_certificate_object(native_context, owned_certificate)
            {
                set_ssl_option(stream_context, "peer_certificate", certificate_value);
            }
            is_captured = true;
        }
        if is_option_true(native_context, context_handle, "capture_peer_cert_chain") == Some(true) {
            // SAFETY: the handle is live; the chain belongs to it.
            let peer_chain = unsafe { ssl::SSL_get_peer_cert_chain(self.ssl_handle) };
            // SAFETY: as above.
            let chain_count = if peer_chain.is_null() {
                0
            } else {
                unsafe { ssl::OPENSSL_sk_num(peer_chain) }
            };
            let chain_value = if chain_count > 0 {
                let mut chain_items = Vec::new();
                for chain_index in 0..chain_count {
                    // SAFETY: the index is in the chain; the copy is the
                    // object's.
                    let certificate_copy = unsafe {
                        ssl::X509_dup(ssl::OPENSSL_sk_value(peer_chain, chain_index).cast())
                    };
                    if let Ok(certificate_value) = make_certificate_object(
                        native_context,
                        OwnedCertificate::create_from(certificate_copy),
                    ) {
                        chain_items.push(certificate_value);
                    }
                }
                PhpValue::Array(PhpArray::create_list(chain_items))
            } else {
                PhpValue::Null
            };
            set_ssl_option(stream_context, "peer_certificate_chain", chain_value);
        }
        is_captured
    }

    /// php-src's `php_openssl_x509_fingerprint_match()`.
    fn matches_fingerprint(
        native_context: &mut dyn NativeContext,
        peer_certificate: *mut ssl::X509,
        fingerprint_value: &PhpValue,
    ) -> bool {
        let compare_fingerprint =
            |native_context: &mut dyn NativeContext, digest_name: &[u8], expected_text: &[u8]| {
                make_certificate_fingerprint(native_context, peer_certificate, digest_name, false)
                    .is_some_and(|fingerprint_text| {
                        let expected_end = expected_text
                            .iter()
                            .position(|text_byte| *text_byte == 0)
                            .unwrap_or(expected_text.len());
                        fingerprint_text.eq_ignore_ascii_case(&expected_text[..expected_end])
                    })
            };
        match fingerprint_value {
            PhpValue::String(expected_text) => {
                let digest_name: &[u8] = match expected_text.get_byte_slice().len() {
                    32 => b"md5",
                    40 => b"sha1",
                    _ => return false,
                };
                compare_fingerprint(native_context, digest_name, expected_text.get_byte_slice())
            }
            PhpValue::Array(fingerprint_array) => {
                if fingerprint_array.is_empty() {
                    native_context.report_warning(
                        "Invalid peer_fingerprint array; [algo => fingerprint] form required",
                    );
                    return false;
                }
                for (array_key, expected_value) in fingerprint_array.iterate_entry_items() {
                    let (ArrayKey::String(digest_name), PhpValue::String(expected_text)) =
                        (array_key, expected_value.resolve_reference())
                    else {
                        native_context.report_warning(
                            "Invalid peer_fingerprint array; [algo => fingerprint] form required",
                        );
                        return false;
                    };
                    if !compare_fingerprint(
                        native_context,
                        digest_name.get_byte_slice(),
                        expected_text.get_byte_slice(),
                    ) {
                        return false;
                    }
                }
                true
            }
            _ => {
                native_context.report_warning(
                    "Invalid peer_fingerprint value; fingerprint string or array of the form [algo => fingerprint] required",
                );
                false
            }
        }
    }

    /// php-src's `php_openssl_apply_peer_verification_policy()`.
    fn apply_verification_policy(
        &self,
        native_context: &mut dyn NativeContext,
        stream_context: Option<&ResourceHandle>,
        peer_certificate: *mut ssl::X509,
    ) -> bool {
        let must_verify_peer =
            is_option_true(native_context, stream_context, "verify_peer").unwrap_or(self.is_client);
        let must_verify_name = is_option_true(native_context, stream_context, "verify_peer_name")
            .unwrap_or(self.is_client);
        let fingerprint_value = find_ssl_option(stream_context, "peer_fingerprint");
        if (must_verify_peer || must_verify_name || fingerprint_value.is_some())
            && peer_certificate.is_null()
        {
            native_context.report_warning("Could not get peer certificate");
            return false;
        }
        if must_verify_peer {
            // SAFETY: the handle is live.
            let verify_result = unsafe { ssl::SSL_get_verify_result(self.ssl_handle) };
            let is_allowed = verify_result == ssl::X509_V_OK
                || (verify_result == c_long::from(ssl::X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT)
                    && is_option_true(native_context, stream_context, "allow_self_signed")
                        == Some(true));
            if !is_allowed {
                // SAFETY: OpenSSL gives a static string.
                let error_text =
                    read_c_text(unsafe { ssl::X509_verify_cert_error_string(verify_result) });
                native_context.report_warning(&format!(
                    "Could not verify peer: code:{verify_result} {error_text}"
                ));
                return false;
            }
        }
        if let Some(fingerprint_value) = fingerprint_value {
            if matches!(fingerprint_value, PhpValue::String(_) | PhpValue::Array(_)) {
                if !Self::matches_fingerprint(native_context, peer_certificate, &fingerprint_value)
                {
                    native_context.report_warning("peer_fingerprint match failure");
                    return false;
                }
            } else {
                native_context
                    .report_warning("Expected peer fingerprint must be a string or an array");
                return false;
            }
        }
        if must_verify_name {
            let mut peer_name = find_string_option(native_context, stream_context, "peer_name");
            if peer_name.is_none() && self.is_client {
                peer_name = self.url_name.clone();
            }
            let Some(peer_name) = peer_name else {
                return false;
            };
            let peer_name_end = peer_name
                .iter()
                .position(|name_byte| *name_byte == 0)
                .unwrap_or(peer_name.len());
            let peer_name = &peer_name[..peer_name_end];
            let (is_san_match, has_service_id) = matches_san_list(peer_certificate, peer_name);
            if is_san_match {
                return true;
            }
            if has_service_id {
                native_context.report_warning(&format!(
                    "Peer certificate subjectAltName did not match expected name `{}'",
                    String::from_utf8_lossy(peer_name)
                ));
                return false;
            }
            return matches_common_name(native_context, peer_certificate, peer_name);
        }
        true
    }

    /// php-src's `php_openssl_enable_crypto()`.
    fn enable_tls(
        &mut self,
        native_context: &mut dyn NativeContext,
        socket_state: &mut CryptoSocketState,
        stream_context: Option<&ResourceHandle>,
        is_activated: bool,
    ) -> i64 {
        if is_activated && !self.is_active {
            if self.ssl_handle.is_null() {
                return -1;
            }
            let was_blocking = socket_state.is_blocking;
            if self.is_client {
                self.enable_client_sni(native_context, stream_context);
            }
            if !self.is_state_set {
                // SAFETY: the handle is live.
                unsafe {
                    if self.is_client {
                        ssl::SSL_set_connect_state(self.ssl_handle);
                    } else {
                        ssl::SSL_set_accept_state(self.ssl_handle);
                    }
                }
                self.is_state_set = true;
            }
            if set_socket_blocking(socket_state, false) {
                // SAFETY: the handle is live.
                unsafe {
                    ssl::SSL_ctrl(
                        self.ssl_handle,
                        ssl::SSL_CTRL_MODE,
                        ssl::SSL_MODE_ENABLE_PARTIAL_WRITE
                            | ssl::SSL_MODE_ACCEPT_MOVING_WRITE_BUFFER,
                        std::ptr::null_mut(),
                    );
                }
            }
            let handshake_timeout = if self.is_client {
                self.connect_timeout
            } else {
                socket_state.timeout_duration
            };
            let has_timeout = !socket_state.is_blocking && has_positive_timeout(handshake_timeout);
            let start_time = Instant::now();
            let mut call_result;
            let mut warning_items = Vec::new();
            loop {
                // SAFETY: the handle is live.
                call_result = unsafe {
                    ssl::ERR_clear_error();
                    if self.is_client {
                        ssl::SSL_connect(self.ssl_handle)
                    } else {
                        ssl::SSL_accept(self.ssl_handle)
                    }
                };
                let elapsed_time = start_time.elapsed();
                if has_timeout
                    && let Some(handshake_timeout) = handshake_timeout
                    && elapsed_time > handshake_timeout
                {
                    set_socket_blocking(socket_state, was_blocking);
                    self.take_callback_warnings(&mut warning_items);
                    for warning_text in warning_items {
                        native_context.report_warning(&warning_text);
                    }
                    native_context.report_warning("SSL: Handshake timed out");
                    return -1;
                }
                if call_result > 0 {
                    break;
                }
                let should_retry = self.handle_ssl_error(
                    socket_state,
                    call_result,
                    was_blocking,
                    &mut warning_items,
                );
                if !should_retry {
                    break;
                }
                // SAFETY: the handle is live.
                let error_kind = unsafe { ssl::SSL_get_error(self.ssl_handle, call_result) };
                let left_time = handshake_timeout
                    .filter(|_| has_timeout)
                    .map(|handshake_timeout| handshake_timeout.saturating_sub(elapsed_time));
                wait_for_socket(
                    socket_state.file_descriptor,
                    if error_kind == ssl::SSL_ERROR_WANT_READ {
                        libc::POLLIN | libc::POLLPRI
                    } else {
                        libc::POLLOUT
                    },
                    left_time,
                );
            }
            self.take_callback_warnings(&mut warning_items);
            for warning_text in warning_items {
                native_context.report_warning(&warning_text);
            }
            if socket_state.is_blocking != was_blocking {
                set_socket_blocking(socket_state, was_blocking);
            }
            // SAFETY: the handle is live; the certificate is ours.
            let mut peer_certificate = OwnedCertificate::create_from(if call_result == 1 {
                unsafe { ssl::SSL_get1_peer_certificate(self.ssl_handle) }
            } else {
                std::ptr::null_mut()
            });
            let enable_status = if call_result == 1 {
                let peer_pointer = peer_certificate.get_pointer();
                if !peer_pointer.is_null()
                    && let Some(stream_context) = stream_context
                {
                    self.capture_peer_certs(native_context, stream_context, &mut peer_certificate);
                }
                if self.apply_verification_policy(native_context, stream_context, peer_pointer) {
                    self.is_active = true;
                    1
                } else {
                    // SAFETY: the handle is live.
                    unsafe { ssl::SSL_shutdown(self.ssl_handle) };
                    -1
                }
            } else if self.last_error_number == libc::EAGAIN {
                0
            } else {
                // php-src captures the peer's certificate even when the
                // handshake failed.
                // SAFETY: the handle is live; the certificate is ours.
                let mut failed_certificate = OwnedCertificate::create_from(unsafe {
                    ssl::SSL_get1_peer_certificate(self.ssl_handle)
                });
                if !failed_certificate.is_null()
                    && let Some(stream_context) = stream_context
                {
                    self.capture_peer_certs(
                        native_context,
                        stream_context,
                        &mut failed_certificate,
                    );
                }
                -1
            };
            return enable_status;
        }
        if !is_activated && self.is_active {
            // SAFETY: the handle is live.
            unsafe { ssl::SSL_shutdown(self.ssl_handle) };
            self.is_active = false;
        }
        -1
    }

    /// php-src's `php_openssl_sockop_io()`.
    fn transfer_tls(
        &mut self,
        is_read: bool,
        socket_state: &mut CryptoSocketState,
        data_pointer: *mut u8,
        data_length: usize,
        warning_items: &mut Vec<String>,
    ) -> Option<usize> {
        let is_supplemental = socket_state.has_buffered_data;
        let began_blocking = socket_state.is_blocking;
        let byte_count = data_length.min(c_int::MAX as usize) as c_int;
        // Never a timeout for a non-blocking socket.
        let io_timeout =
            (began_blocking && !is_supplemental).then_some(socket_state.timeout_duration);
        if io_timeout.is_some() || is_supplemental {
            set_socket_blocking(socket_state, false);
        }
        let wait_timeout = io_timeout.flatten();
        let has_timeout = !socket_state.is_blocking && has_positive_timeout(wait_timeout);
        let start_time = Instant::now();
        let mut transferred_count;
        loop {
            let elapsed_time = start_time.elapsed();
            if has_timeout
                && let Some(wait_timeout) = wait_timeout
                && elapsed_time > wait_timeout
            {
                if began_blocking {
                    set_socket_blocking(socket_state, true);
                }
                socket_state.is_timed_out = true;
                return None;
            }
            // SAFETY: the handle is live; the buffer holds byte_count bytes.
            transferred_count = unsafe {
                ssl::ERR_clear_error();
                if is_read {
                    ssl::SSL_read(self.ssl_handle, data_pointer.cast(), byte_count)
                } else {
                    ssl::SSL_write(self.ssl_handle, data_pointer.cast(), byte_count)
                }
            };
            self.take_callback_warnings(warning_items);
            let reneg_state = self
                .callback_state
                .reneg_bucket
                .borrow()
                .as_ref()
                .map(|reneg_bucket| (reneg_bucket.should_close, reneg_bucket.is_callback_due));
            if is_read && let Some((true, is_callback_due)) = reneg_state {
                transferred_count = 0;
                // With a `reneg_limit_callback`, the stream runs it and
                // shuts the socket down unless it returns true.
                if !is_callback_due {
                    // SAFETY: shuts the socket down.
                    unsafe { libc::shutdown(socket_state.file_descriptor, libc::SHUT_RDWR) };
                    socket_state.is_eof = true;
                }
                break;
            }
            let left_time = wait_timeout
                .filter(|_| has_timeout)
                .map(|wait_timeout| wait_timeout.saturating_sub(elapsed_time));
            // SAFETY: the handle is live.
            let error_kind = unsafe { ssl::SSL_get_error(self.ssl_handle, transferred_count) };
            if transferred_count <= 0 {
                let mut should_retry =
                    self.handle_ssl_error(socket_state, transferred_count, false, warning_items);
                if self.last_error_number == libc::EAGAIN
                    && ((error_kind == ssl::SSL_ERROR_WANT_READ && is_read)
                        || (error_kind == ssl::SSL_ERROR_WANT_WRITE && !is_read))
                {
                    should_retry = true;
                }
                if is_read {
                    socket_state.is_eof = !should_retry
                        && error_kind != ssl::SSL_ERROR_WANT_READ
                        && error_kind != ssl::SSL_ERROR_WANT_WRITE
                        // SAFETY: the handle is live.
                        && unsafe { ssl::SSL_pending(self.ssl_handle) } == 0;
                }
                if !began_blocking || is_supplemental {
                    break;
                }
                if should_retry {
                    self.wait_for_transfer(is_read, error_kind, socket_state, left_time);
                } else {
                    break;
                }
            } else {
                if error_kind == ssl::SSL_ERROR_NONE {
                    break;
                }
                if began_blocking {
                    self.wait_for_transfer(is_read, error_kind, socket_state, left_time);
                }
            }
        }
        if began_blocking {
            set_socket_blocking(socket_state, true);
        }
        Some(transferred_count.max(0) as usize)
    }

    /// The wait of `php_openssl_sockop_io()`: for what libssl wants.
    fn wait_for_transfer(
        &self,
        is_read: bool,
        error_kind: c_int,
        socket_state: &CryptoSocketState,
        left_time: Option<Duration>,
    ) {
        let poll_events = if is_read {
            if error_kind == ssl::SSL_ERROR_WANT_WRITE {
                libc::POLLOUT | libc::POLLPRI
            } else {
                libc::POLLIN | libc::POLLPRI
            }
        } else if error_kind == ssl::SSL_ERROR_WANT_READ {
            libc::POLLIN | libc::POLLPRI
        } else {
            libc::POLLOUT | libc::POLLPRI
        };
        wait_for_socket(socket_state.file_descriptor, poll_events, left_time);
    }
}

impl SocketCryptoLayer for TlsSocketLayer {
    fn setup_crypto(
        &mut self,
        native_context: &mut dyn NativeContext,
        socket_state: &mut CryptoSocketState,
        stream_context: Option<&ResourceHandle>,
        crypto_method: i64,
        session_source: Option<CryptoSessionSource>,
    ) -> bool {
        crate::openssl_state::ensure_library_ready();
        self.setup_tls(
            native_context,
            socket_state,
            stream_context,
            crypto_method,
            session_source,
        )
    }

    fn enable_crypto(
        &mut self,
        native_context: &mut dyn NativeContext,
        socket_state: &mut CryptoSocketState,
        stream_context: Option<&ResourceHandle>,
        is_activated: bool,
    ) -> i64 {
        self.enable_tls(native_context, socket_state, stream_context, is_activated)
    }

    fn is_crypto_active(&self) -> bool {
        self.is_active
    }

    fn read_crypto(
        &mut self,
        socket_state: &mut CryptoSocketState,
        read_buffer: &mut [u8],
        warning_items: &mut Vec<String>,
    ) -> Option<usize> {
        self.transfer_tls(
            true,
            socket_state,
            read_buffer.as_mut_ptr(),
            read_buffer.len(),
            warning_items,
        )
    }

    fn write_crypto(
        &mut self,
        socket_state: &mut CryptoSocketState,
        written_bytes: &[u8],
        warning_items: &mut Vec<String>,
    ) -> Option<usize> {
        // SSL_write only reads the buffer.
        self.transfer_tls(
            false,
            socket_state,
            written_bytes.as_ptr().cast_mut(),
            written_bytes.len(),
            warning_items,
        )
    }

    fn take_reneg_callback_due(&mut self) -> bool {
        self.callback_state
            .reneg_bucket
            .borrow_mut()
            .as_mut()
            .is_some_and(|reneg_bucket| std::mem::take(&mut reneg_bucket.is_callback_due))
    }

    fn finish_reneg_callback(&mut self, keeps_connection: bool) {
        if let Some(reneg_bucket) = self.callback_state.reneg_bucket.borrow_mut().as_mut() {
            reneg_bucket.should_close = !keeps_connection;
        }
    }

    fn count_pending_bytes(&self) -> usize {
        if self.ssl_handle.is_null() {
            return 0;
        }
        // SAFETY: the handle is live.
        unsafe { ssl::SSL_pending(self.ssl_handle) }.max(0) as usize
    }

    fn check_crypto_liveness(&mut self, socket_state: &mut CryptoSocketState) -> bool {
        if wait_for_socket(
            socket_state.file_descriptor,
            libc::POLLIN | libc::POLLPRI,
            Some(Duration::ZERO),
        ) <= 0
        {
            return true;
        }
        let began_blocking = socket_state.is_blocking;
        if began_blocking {
            set_socket_blocking(socket_state, false);
        }
        let mut peek_byte = 0u8;
        // SAFETY: the handle is live; peeks into one local byte.
        let peek_result = unsafe { ssl::SSL_peek(self.ssl_handle, (&raw mut peek_byte).cast(), 1) };
        let is_alive = if peek_result > 0 {
            true
        } else {
            // SAFETY: the handle is live.
            match unsafe { ssl::SSL_get_error(self.ssl_handle, peek_result) } {
                ssl::SSL_ERROR_SYSCALL => {
                    io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN)
                }
                ssl::SSL_ERROR_WANT_READ | ssl::SSL_ERROR_WANT_WRITE => true,
                _ => false,
            }
        };
        if began_blocking && !socket_state.is_blocking {
            set_socket_blocking(socket_state, true);
        }
        is_alive
    }

    fn describe_crypto_meta(&self) -> Option<PhpArray> {
        if self.ssl_handle.is_null() {
            return None;
        }
        let mut crypto_array = PhpArray::create_empty();
        let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
            crypto_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
        };
        // SAFETY: the handle is live; the cipher and texts belong to it.
        unsafe {
            let protocol_name = match ssl::SSL_version(self.ssl_handle) {
                ssl::TLS1_3_VERSION => "TLSv1.3",
                ssl::TLS1_2_VERSION => "TLSv1.2",
                ssl::TLS1_1_VERSION => "TLSv1.1",
                ssl::TLS1_VERSION => "TLSv1",
                _ => "UNKNOWN",
            };
            set_entry("protocol", PhpValue::from(protocol_name));
            let current_cipher = ssl::SSL_get_current_cipher(self.ssl_handle);
            set_entry(
                "cipher_name",
                PhpValue::from(read_c_text(ssl::SSL_CIPHER_get_name(current_cipher)).as_str()),
            );
            set_entry(
                "cipher_bits",
                PhpValue::Int(i64::from(ssl::SSL_CIPHER_get_bits(
                    current_cipher,
                    std::ptr::null_mut(),
                ))),
            );
            set_entry(
                "cipher_version",
                PhpValue::from(read_c_text(ssl::SSL_CIPHER_get_version(current_cipher)).as_str()),
            );
            let mut protocol_pointer: *const c_uchar = std::ptr::null();
            let mut protocol_length: c_uint = 0;
            ssl::SSL_get0_alpn_selected(
                self.ssl_handle,
                &mut protocol_pointer,
                &mut protocol_length,
            );
            if !protocol_pointer.is_null() {
                let protocol_bytes =
                    std::slice::from_raw_parts(protocol_pointer, protocol_length as usize);
                set_entry(
                    "alpn_protocol",
                    PhpValue::String(PhpString::from(protocol_bytes)),
                );
            }
        }
        Some(crypto_array)
    }

    fn get_session_pointer(&self) -> usize {
        self.ssl_handle as usize
    }

    fn find_connect_method(&self) -> Option<i64> {
        self.is_enabled_on_connect.then_some(self.crypto_method)
    }

    fn create_accepted_layer(&mut self) -> Box<dyn SocketCryptoLayer> {
        // php-src removes the client bit from the server's own method too.
        self.crypto_method &= !CRYPTO_CLIENT_FLAG;
        Box::new(TlsSocketLayer {
            ssl_handle: std::ptr::null_mut(),
            ssl_context: std::ptr::null_mut(),
            connect_timeout: self.connect_timeout,
            is_enabled_on_connect: self.is_enabled_on_connect,
            is_client: false,
            is_active: false,
            crypto_method: self.crypto_method,
            url_name: None,
            is_state_set: false,
            callback_state: Box::default(),
            last_error_number: 0,
        })
    }

    fn close_crypto(&mut self) {
        if self.is_active {
            // SAFETY: the handle is live.
            unsafe { ssl::SSL_shutdown(self.ssl_handle) };
            self.is_active = false;
        }
        self.free_tls_handles();
    }
}
