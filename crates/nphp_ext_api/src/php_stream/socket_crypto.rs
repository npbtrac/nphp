//! The crypto layer of a socket stream: what php-src's openssl extension
//! puts between a socket and its stream (`xp_ssl.c`'s
//! `php_openssl_netstream_data_t`), reached through the stream options
//! `PHP_STREAM_OPTION_CRYPTO_API` (`stream_socket_enable_crypto()`) and
//! `PHP_STREAM_OPTION_META_DATA_API` (the `crypto` entry of
//! `stream_get_meta_data()`).
//!
//! An extension registers its transports ([`NativeTransportEntry`], php-src's
//! `php_stream_xport_register()`): each makes the layer of a new socket of
//! that transport. The openssl extension registers `ssl`, `tls`,
//! `tlsv1.0` ... `tlsv1.3`, and takes over `tcp` as php-src's does, so every
//! TCP socket can turn TLS on later. The layer reads and writes the socket
//! itself while crypto is on; until then the socket's own reads and writes
//! run.

use std::time::Duration;

use nphp_runtime::{PhpArray, ResourceHandle};

use crate::NativeContext;

/// `STREAM_CRYPTO_IS_CLIENT`: the bit of a crypto method that says the
/// stream is the client.
pub const CRYPTO_CLIENT_FLAG: i64 = 1;

/// What the crypto layer sees of its socket while it runs: the stream's
/// state (php-src's `php_netstream_data_t`), which it may change.
pub struct CryptoSocketState {
    pub file_descriptor: i32,
    /// `sock->is_blocked`.
    pub is_blocking: bool,
    /// `sock->timeout`: how long a blocking read or write waits (`None`:
    /// forever).
    pub timeout_duration: Option<Duration>,
    /// `sock->timeout_event`.
    pub is_timed_out: bool,
    /// php-src's `stream->has_buffered_data`: a read only tops the buffer
    /// up, so it doesn't wait.
    pub has_buffered_data: bool,
    /// `stream->eof`.
    pub is_eof: bool,
}

/// The `$session_stream` of `stream_socket_enable_crypto()`.
pub enum CryptoSessionSource {
    /// A stream without a crypto layer.
    PlainStream,
    /// A crypto stream's session (its `SSL *`), 0 when it has none yet.
    SessionPointer(usize),
}

/// A socket stream's crypto layer (php-src's openssl socket ops).
pub trait SocketCryptoLayer {
    /// `STREAM_XPORT_CRYPTO_OP_SETUP`: prepares the layer for
    /// `crypto_method`; false when it failed (after its warnings).
    fn setup_crypto(
        &mut self,
        native_context: &mut dyn NativeContext,
        socket_state: &mut CryptoSocketState,
        stream_context: Option<&ResourceHandle>,
        crypto_method: i64,
        session_source: Option<CryptoSessionSource>,
    ) -> bool;

    /// `STREAM_XPORT_CRYPTO_OP_ENABLE`: runs the handshake (or turns crypto
    /// off): 1 when done, 0 when a non-blocking handshake needs more, -1
    /// when it failed.
    fn enable_crypto(
        &mut self,
        native_context: &mut dyn NativeContext,
        socket_state: &mut CryptoSocketState,
        stream_context: Option<&ResourceHandle>,
        is_activated: bool,
    ) -> i64;

    /// Whether reads and writes go through the layer.
    fn is_crypto_active(&self) -> bool;

    /// Reads decrypted bytes (php-src's `php_openssl_sockop_io()`): how
    /// many, `None` for -1; the warnings to report go to `warning_items`.
    fn read_crypto(
        &mut self,
        socket_state: &mut CryptoSocketState,
        read_buffer: &mut [u8],
        warning_items: &mut Vec<String>,
    ) -> Option<usize>;

    /// Writes bytes through the layer: how many it took, `None` for -1.
    fn write_crypto(
        &mut self,
        socket_state: &mut CryptoSocketState,
        written_bytes: &[u8],
        warning_items: &mut Vec<String>,
    ) -> Option<usize>;

    /// `SSL_pending()`: decrypted bytes waiting in the layer, which count
    /// as readable for `stream_select()`.
    fn count_pending_bytes(&self) -> usize;

    /// Whether the last read went over a server's renegotiation limit and
    /// the `ssl` context's `reneg_limit_callback` must run now (php-src
    /// runs it inside the handshake): the stream calls it, then
    /// [`SocketCryptoLayer::finish_reneg_callback`].
    fn take_reneg_callback_due(&mut self) -> bool {
        false
    }

    /// What `reneg_limit_callback` returned: `true` keeps the connection,
    /// anything else closes it.
    fn finish_reneg_callback(&mut self, keeps_connection: bool) {
        let _ = keeps_connection;
    }

    /// `PHP_STREAM_OPTION_CHECK_LIVENESS` with no wait, while crypto is
    /// on: whether the peer is still there.
    fn check_crypto_liveness(&mut self, socket_state: &mut CryptoSocketState) -> bool;

    /// The `crypto` entry of `stream_get_meta_data()`, while crypto is on.
    fn describe_crypto_meta(&self) -> Option<PhpArray>;

    /// The layer's session (its `SSL *`), 0 before setup.
    fn get_session_pointer(&self) -> usize;

    /// The crypto method a transport turns on by itself once connected
    /// (php-src's `enable_on_connect` and `method`), `None` for `tcp://`.
    fn find_connect_method(&self) -> Option<i64>;

    /// The layer of a connection a server socket accepted (php-src's
    /// `php_openssl_tcp_sockop_accept()`): the server's method without
    /// the client bit.
    fn create_accepted_layer(&mut self) -> Box<dyn SocketCryptoLayer>;

    /// Shuts crypto down before the socket closes (`SSL_shutdown()`).
    fn close_crypto(&mut self);
}

/// Makes the crypto layer of a new socket of a transport: gets the
/// transport's name (`ssl`), the address after `://`, the context and
/// the connect timeout; `None` when the transport can't be made (after
/// a warning).
pub type CryptoLayerMaker = fn(
    &mut dyn NativeContext,
    &[u8],
    &[u8],
    Option<&ResourceHandle>,
    Option<Duration>,
) -> Option<Box<dyn SocketCryptoLayer>>;

/// A socket transport an extension registers (php-src's
/// `php_stream_xport_register()`): a TCP socket with a crypto layer.
pub struct NativeTransportEntry {
    pub transport_name: &'static str,
    pub create_crypto_layer: CryptoLayerMaker,
}
