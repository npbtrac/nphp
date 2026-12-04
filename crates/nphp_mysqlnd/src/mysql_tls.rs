//! The TLS client of pdo_mysql. mysqlnd turns on the `ssl` stream
//! transport of php-src's ext/openssl (`xp_ssl.c`) once it has sent the
//! SSL request packet (`mysqlnd_vio::enable_ssl()`); this is that
//! transport's client side with the context options mysqlnd sets, on the
//! bundled OpenSSL's libssl.
//!
//! PDO shows none of the transport's warnings: any failure is mysqlnd's
//! "Cannot connect to MySQL using SSL".

use std::ffi::{CString, c_int, c_void};
use std::io::{Error as IoError, ErrorKind};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::ptr;

use nphp_openssl_sys as ossl;

/// php-src's `OPENSSL_DEFAULT_STREAM_CIPHERS`, the cipher list of a
/// stream without a `ciphers` option.
const DEFAULT_STREAM_CIPHER_LIST: &str = "ECDHE-RSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES128-GCM-SHA256:\
ECDHE-RSA-AES256-GCM-SHA384:ECDHE-ECDSA-AES256-GCM-SHA384:DHE-RSA-AES128-GCM-SHA256:\
DHE-DSS-AES128-GCM-SHA256:kEDH+AESGCM:ECDHE-RSA-AES128-SHA256:ECDHE-ECDSA-AES128-SHA256:\
ECDHE-RSA-AES128-SHA:ECDHE-ECDSA-AES128-SHA:ECDHE-RSA-AES256-SHA384:ECDHE-ECDSA-AES256-SHA384:\
ECDHE-RSA-AES256-SHA:ECDHE-ECDSA-AES256-SHA:DHE-RSA-AES128-SHA256:DHE-RSA-AES128-SHA:\
DHE-DSS-AES128-SHA256:DHE-RSA-AES256-SHA256:DHE-DSS-AES256-SHA:DHE-RSA-AES256-SHA:AES128-GCM-SHA256:\
AES256-GCM-SHA384:AES128:AES256:HIGH:!SSLv2:!aNULL:!eNULL:!EXPORT:!DES:!MD5:!RC4:!ADH";

/// mysqlnd's `enum mysqlnd_ssl_peer`: whether the server's certificate
/// and name are checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PeerCheck {
    /// Neither flag given: checked when any TLS option is set
    /// (`MYSQLND_SSL_PEER_DEFAULT`).
    #[default]
    DefaultPolicy,
    /// `CLIENT_SSL_VERIFY_SERVER_CERT`.
    AlwaysVerify,
    /// `CLIENT_SSL_DONT_VERIFY_SERVER_CERT`.
    NeverVerify,
}

/// The TLS options of a connection (`mysql_ssl_set()`'s arguments and the
/// `openssl.cafile` and `openssl.capath` settings).
#[derive(Debug, Clone, Default)]
pub struct TlsSetting {
    pub key_path: Option<Vec<u8>>,
    pub cert_path: Option<Vec<u8>>,
    pub ca_file_path: Option<Vec<u8>>,
    pub ca_directory_path: Option<Vec<u8>>,
    pub cipher_list: Option<Vec<u8>>,
    /// `openssl.cafile`, used when no CA file is given.
    pub default_ca_file: Option<Vec<u8>>,
    /// `openssl.capath`, used when no CA folder is given.
    pub default_ca_directory: Option<Vec<u8>>,
}

impl TlsSetting {
    /// Whether any option `mysql_ssl_set()` takes is set (mysqlnd then
    /// asks the server for TLS).
    pub fn has_tls_option(&self) -> bool {
        self.key_path.is_some()
            || self.cert_path.is_some()
            || self.ca_file_path.is_some()
            || self.ca_directory_path.is_some()
            || self.cipher_list.is_some()
    }
}

/// A TCP connection with TLS on it.
pub struct TlsStream {
    tcp_stream: TcpStream,
    ssl_handle: *mut ossl::SSL,
    ssl_context: *mut ossl::SSL_CTX,
}

impl Drop for TlsStream {
    fn drop(&mut self) {
        // SAFETY: both were made by `open_tls_stream()` and are freed once.
        unsafe {
            ossl::SSL_free(self.ssl_handle);
            ossl::SSL_CTX_free(self.ssl_context);
        }
    }
}

impl TlsStream {
    /// Limits how long a read waits (`mysqlnd.net_read_timeout`).
    pub fn set_read_timeout(&self, read_timeout: Option<std::time::Duration>) {
        let _ = self.tcp_stream.set_read_timeout(read_timeout);
    }

    /// The socket's descriptor (for `poll()`).
    pub fn get_raw_descriptor(&self) -> i32 {
        self.tcp_stream.as_raw_fd()
    }

    /// `php_stream_xport_crypto_setup()` and `php_stream_xport_crypto_enable()`
    /// on mysqlnd's stream to `peer_name`: the handshake and the checks of
    /// the server's certificate. `None` when either fails.
    pub fn open_tls_stream(
        tcp_stream: TcpStream,
        tls_setting: &TlsSetting,
        peer_check: PeerCheck,
        peer_name: &[u8],
    ) -> Option<TlsStream> {
        // SAFETY: OpenSSL's functions get the handles they made and
        // NUL-terminated strings that live through the calls.
        unsafe {
            ossl::ERR_clear_error();
            let ssl_context = ossl::SSL_CTX_new(ossl::TLS_client_method());
            if ssl_context.is_null() {
                return None;
            }
            let mut tls_stream = TlsStream {
                tcp_stream,
                ssl_handle: ptr::null_mut(),
                ssl_context,
            };
            let is_verified = match peer_check {
                PeerCheck::AlwaysVerify => true,
                PeerCheck::NeverVerify => false,
                PeerCheck::DefaultPolicy => tls_setting.has_tls_option(),
            };
            if !tls_stream.set_up_context(tls_setting, is_verified) {
                return None;
            }
            tls_stream.ssl_handle = ossl::SSL_new(ssl_context);
            if tls_stream.ssl_handle.is_null()
                || ossl::SSL_set_fd(tls_stream.ssl_handle, tls_stream.tcp_stream.as_raw_fd()) != 1
            {
                return None;
            }
            // Client SNI: the host name of mysqlnd's `tcp://` address.
            if let Ok(server_name) = CString::new(peer_name) {
                ossl::nphp_openssl_set_server_name(tls_stream.ssl_handle, server_name.as_ptr());
            }
            ossl::SSL_set_connect_state(tls_stream.ssl_handle);
            loop {
                ossl::ERR_clear_error();
                let connect_result = ossl::SSL_connect(tls_stream.ssl_handle);
                if connect_result == 1 {
                    break;
                }
                let error_kind = ossl::SSL_get_error(tls_stream.ssl_handle, connect_result);
                if error_kind != ossl::SSL_ERROR_WANT_READ
                    && error_kind != ossl::SSL_ERROR_WANT_WRITE
                {
                    ossl::ERR_clear_error();
                    return None;
                }
            }
            if is_verified && !tls_stream.check_peer_certificate(peer_name) {
                ossl::SSL_shutdown(tls_stream.ssl_handle);
                ossl::ERR_clear_error();
                return None;
            }
            Some(tls_stream)
        }
    }

    pub fn read_exact_bytes(&mut self, target_buffer: &mut [u8]) -> std::io::Result<()> {
        let mut filled_length = 0;
        while filled_length < target_buffer.len() {
            let chunk_length = (target_buffer.len() - filled_length).min(c_int::MAX as usize);
            // SAFETY: the buffer has `chunk_length` writable bytes left.
            let read_count = unsafe {
                ossl::SSL_read(
                    self.ssl_handle,
                    target_buffer[filled_length..].as_mut_ptr().cast::<c_void>(),
                    chunk_length as c_int,
                )
            };
            if read_count > 0 {
                filled_length += read_count as usize;
                continue;
            }
            self.check_retry(read_count)?;
        }
        Ok(())
    }

    pub fn write_all_bytes(&mut self, source_bytes: &[u8]) -> std::io::Result<()> {
        let mut written_length = 0;
        while written_length < source_bytes.len() {
            let chunk_length = (source_bytes.len() - written_length).min(c_int::MAX as usize);
            // SAFETY: the slice has `chunk_length` readable bytes left.
            let write_count = unsafe {
                ossl::SSL_write(
                    self.ssl_handle,
                    source_bytes[written_length..].as_ptr().cast::<c_void>(),
                    chunk_length as c_int,
                )
            };
            if write_count > 0 {
                written_length += write_count as usize;
                continue;
            }
            self.check_retry(write_count)?;
        }
        Ok(())
    }

    /// Ends TLS (a close_notify), then the TCP connection.
    pub fn shut_down(&mut self) {
        // SAFETY: the handle is live until `drop()`.
        unsafe {
            ossl::SSL_shutdown(self.ssl_handle);
            ossl::ERR_clear_error();
        }
        let _ = self.tcp_stream.shutdown(std::net::Shutdown::Both);
    }

    /// Ok when a read or write that returned `call_result` is to be tried
    /// again (the TLS layer needed more data); the error otherwise.
    fn check_retry(&mut self, call_result: c_int) -> std::io::Result<()> {
        // SAFETY: the handle is live until `drop()`.
        let error_kind = unsafe { ossl::SSL_get_error(self.ssl_handle, call_result) };
        // SAFETY: as above.
        unsafe { ossl::ERR_clear_error() };
        match error_kind {
            ossl::SSL_ERROR_WANT_READ | ossl::SSL_ERROR_WANT_WRITE => Ok(()),
            ossl::SSL_ERROR_ZERO_RETURN => Err(IoError::from(ErrorKind::UnexpectedEof)),
            _ => Err(IoError::other("TLS operation failed")),
        }
    }

    /// `php_openssl_setup_crypto()`: the context's options, the peer
    /// checks, the cipher list and the client certificate.
    ///
    /// # Safety
    /// `self.ssl_context` is a live context.
    unsafe fn set_up_context(&mut self, tls_setting: &TlsSetting, is_verified: bool) -> bool {
        let ssl_context = self.ssl_context;
        let context_options = (ossl::SSL_OP_ALL & !ossl::SSL_OP_DONT_INSERT_EMPTY_FRAGMENTS)
            | ossl::SSL_OP_IGNORE_UNEXPECTED_EOF
            | ossl::SSL_OP_NO_COMPRESSION;
        // SAFETY: the caller's guarantee; the strings live through the calls.
        unsafe {
            if is_verified {
                if !enable_peer_verification(ssl_context, tls_setting) {
                    return false;
                }
            } else {
                ossl::SSL_CTX_set_verify(ssl_context, ossl::SSL_VERIFY_NONE, None);
            }
            let cipher_list = match &tls_setting.cipher_list {
                Some(cipher_list) => cipher_list.clone(),
                None => DEFAULT_STREAM_CIPHER_LIST.as_bytes().to_vec(),
            };
            let Ok(cipher_text) = CString::new(cipher_list) else {
                return false;
            };
            if ossl::SSL_CTX_set_cipher_list(ssl_context, cipher_text.as_ptr()) != 1 {
                return false;
            }
            if let Some(cert_path) = &tls_setting.cert_path {
                // mysqlnd gives the certificate's file as the key when no
                // key is set.
                let key_path = tls_setting.key_path.as_ref().unwrap_or(cert_path);
                let (Ok(cert_text), Ok(key_text)) = (
                    CString::new(cert_path.clone()),
                    CString::new(key_path.clone()),
                ) else {
                    return false;
                };
                if cert_path.is_empty()
                    || key_path.is_empty()
                    || ossl::SSL_CTX_use_certificate_chain_file(ssl_context, cert_text.as_ptr())
                        != 1
                    || ossl::SSL_CTX_use_PrivateKey_file(
                        ssl_context,
                        key_text.as_ptr(),
                        ossl::SSL_FILETYPE_PEM,
                    ) != 1
                {
                    return false;
                }
                // A key that doesn't match is only a warning in PHP.
                ossl::SSL_CTX_check_private_key(ssl_context);
            }
            ossl::SSL_CTX_set_options(ssl_context, context_options);
            // STREAM_CRYPTO_METHOD_TLS_CLIENT: TLS 1.0 to 1.3.
            ossl::nphp_openssl_set_proto_versions(
                ssl_context,
                ossl::TLS1_VERSION,
                ossl::TLS1_3_VERSION,
            );
            ossl::ERR_clear_error();
        }
        true
    }

    /// The certificate checks of `php_openssl_apply_peer_verification_policy()`
    /// when mysqlnd verifies: the chain, then the name.
    ///
    /// # Safety
    /// The handshake succeeded on `self.ssl_handle`.
    unsafe fn check_peer_certificate(&self, peer_name: &[u8]) -> bool {
        // SAFETY: the caller's guarantee; the certificate is freed here.
        unsafe {
            let peer_certificate = ossl::SSL_get1_peer_certificate(self.ssl_handle);
            if peer_certificate.is_null() {
                return false;
            }
            let is_match = ossl::SSL_get_verify_result(self.ssl_handle) == ossl::X509_V_OK
                && CString::new(peer_name).is_ok_and(|name_text| {
                    ossl::nphp_openssl_check_peer_name(peer_certificate, name_text.as_ptr()) == 1
                });
            ossl::X509_free(peer_certificate);
            is_match
        }
    }
}

/// `php_openssl_enable_peer_verification()` for a client: the CA file and
/// folder (or `openssl.cafile` and `openssl.capath`, or OpenSSL's default
/// ones), and `SSL_VERIFY_PEER`.
///
/// # Safety
/// `ssl_context` is a live context.
unsafe fn enable_peer_verification(
    ssl_context: *mut ossl::SSL_CTX,
    tls_setting: &TlsSetting,
) -> bool {
    let ca_file_path = tls_setting.ca_file_path.clone().or_else(|| {
        tls_setting
            .default_ca_file
            .clone()
            .filter(|ca_file| !ca_file.is_empty())
    });
    let ca_directory_path = tls_setting.ca_directory_path.clone().or_else(|| {
        tls_setting
            .default_ca_directory
            .clone()
            .filter(|ca_directory| !ca_directory.is_empty())
    });
    let ca_file_text = ca_file_path
        .clone()
        .and_then(|ca_file| CString::new(ca_file).ok());
    let ca_directory_text =
        ca_directory_path.and_then(|ca_directory| CString::new(ca_directory).ok());
    // SAFETY: the caller's guarantee; the strings live through the calls.
    unsafe {
        if ca_file_text.is_some() || ca_directory_text.is_some() {
            let load_result = ossl::SSL_CTX_load_verify_locations(
                ssl_context,
                ca_file_text
                    .as_ref()
                    .map_or(ptr::null(), |ca_file| ca_file.as_ptr()),
                ca_directory_text
                    .as_ref()
                    .map_or(ptr::null(), |ca_directory| ca_directory.as_ptr()),
            );
            if load_result != 1 {
                ossl::ERR_clear_error();
                if let Some(ca_file) = &ca_file_path
                    && load_stream_ca_file(ssl_context, ca_file) == 0
                {
                    return false;
                }
            }
        } else if ossl::SSL_CTX_set_default_verify_paths(ssl_context) != 1 {
            return false;
        }
        ossl::nphp_openssl_require_peer_verification(ssl_context);
    }
    true
}

/// `php_openssl_load_stream_cafile()`: the certificates of a CA file that
/// OpenSSL can't load itself (a `file://` URL), read block by block as
/// PHP reads it; how many were added.
///
/// # Safety
/// `ssl_context` is a live context.
unsafe fn load_stream_ca_file(ssl_context: *mut ossl::SSL_CTX, ca_file: &[u8]) -> usize {
    use std::os::unix::ffi::OsStrExt;
    let local_path = ca_file.strip_prefix(b"file://").unwrap_or(ca_file);
    // Other wrappers are remote (refused) or not files.
    if local_path.windows(3).any(|scheme_end| scheme_end == b"://") {
        return 0;
    }
    let Ok(file_bytes) = std::fs::read(std::ffi::OsStr::from_bytes(local_path)) else {
        return 0;
    };
    let mut added_count = 0;
    let mut block_bytes: Option<Vec<u8>> = None;
    for line_bytes in file_bytes.split_inclusive(|file_byte| *file_byte == b'\n') {
        match &mut block_bytes {
            None => {
                if line_bytes == b"-----BEGIN CERTIFICATE-----\n"
                    || line_bytes == b"-----BEGIN CERTIFICATE-----\r\n"
                {
                    block_bytes = Some(line_bytes.to_vec());
                }
            }
            Some(pem_bytes) => {
                pem_bytes.extend_from_slice(line_bytes);
                if line_bytes == b"-----END CERTIFICATE-----"
                    || line_bytes == b"-----END CERTIFICATE-----\n"
                    || line_bytes == b"-----END CERTIFICATE-----\r\n"
                {
                    // SAFETY: the BIO reads `pem_bytes`, which outlives it;
                    // the certificate is freed after the store took its own
                    // reference.
                    unsafe {
                        let pem_bio = ossl::BIO_new_mem_buf(
                            pem_bytes.as_ptr().cast::<c_void>(),
                            pem_bytes.len() as c_int,
                        );
                        if !pem_bio.is_null() {
                            let certificate = ossl::PEM_read_bio_X509(
                                pem_bio,
                                ptr::null_mut(),
                                None,
                                ptr::null_mut(),
                            );
                            ossl::BIO_free(pem_bio);
                            if !certificate.is_null() {
                                if ossl::X509_STORE_add_cert(
                                    ossl::SSL_CTX_get_cert_store(ssl_context),
                                    certificate,
                                ) == 1
                                {
                                    added_count += 1;
                                }
                                ossl::X509_free(certificate);
                            }
                        }
                    }
                    block_bytes = None;
                }
            }
        }
    }
    // SAFETY: no handle is involved.
    unsafe { ossl::ERR_clear_error() };
    added_count
}
