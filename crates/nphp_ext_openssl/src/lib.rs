//! PHP's `openssl` extension, ported from php-src's `ext/openssl` (PHP
//! 8.5.13: `openssl.c`, `openssl_backend_common.c` and
//! `openssl_backend_v3.c`) on the bundled OpenSSL 3 (`nphp_openssl_sys`):
//!
//! - certificates (`certificate_function`): `openssl_x509_*()` and the
//!   `OpenSSLCertificate` class;
//! - certificate signing requests and the `openssl.cnf` settings they
//!   read (`request_function`): `openssl_csr_*()`;
//! - keys (`key_function`): `openssl_pkey_*()`, `OpenSSLAsymmetricKey`;
//! - ciphers, digests and signatures (`crypto_function`);
//! - PKCS#7, CMS, PKCS#12 and SPKAC (`smime_function`).
//!
//! As in php-src, the functions work in a library context of their own
//! (`openssl.libctx`, `custom` by default) that loads the system's
//! `openssl.cnf`, keep OpenSSL's errors for `openssl_error_string()`, and
//! read and write `file://` paths and the S/MIME files, here through
//! nphp's file access. The CA lists of `openssl_x509_checkpurpose()` and
//! the `*_verify()` functions are read by OpenSSL itself, as in php-src.
//!
//! TLS stream sockets (`tls_socket`, php-src's `xp_ssl.c`): the `ssl://`,
//! `tls://` and `tlsv1.x://` transports and `tcp://`, and the `https://`
//! and `ftps://` wrappers (the standard extension's `http://` and `ftp://`
//! wrappers over TLS).

mod certificate_function;
mod crypto_function;
mod key_function;
mod openssl_state;
mod openssl_support;
mod request_function;
mod smime_function;
mod tls_socket;

use nphp_ext_api::{
    ExtensionModule, IniEntry, NativeClass, NativeHandler, PhpString, PhpValue, make_string_value,
};
use nphp_openssl_sys as ssl;

/// The `openssl` extension.
pub static OPENSSL_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "openssl",
    extension_version: PHP_OPENSSL_VERSION,
    stub_source: include_str!("openssl.stub.php"),
    function_items: OPENSSL_FUNCTION_ITEMS,
    method_items: &[],
    class_items: OPENSSL_CLASS_ITEMS,
    constant_items: Some(add_openssl_constants),
    ini_items: OPENSSL_INI_ITEMS,
    stream_wrapper_items: &[
        nphp_ext_standard::http_wrapper::HTTPS_WRAPPER_ENTRY,
        nphp_ext_standard::ftp_wrapper::FTPS_WRAPPER_ENTRY,
    ],
    stream_filter_items: &[],
    socket_transport_items: tls_socket::TLS_TRANSPORT_ITEMS,
};

/// `PHP_OPENSSL_VERSION`: the PHP version, as for every bundled extension.
const PHP_OPENSSL_VERSION: &str = "8.5.13";

const OPENSSL_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    (
        "openssl_x509_export_to_file",
        certificate_function::run_openssl_x509_export_to_file,
    ),
    (
        "openssl_x509_export",
        certificate_function::run_openssl_x509_export,
    ),
    (
        "openssl_x509_fingerprint",
        certificate_function::run_openssl_x509_fingerprint,
    ),
    (
        "openssl_x509_check_private_key",
        certificate_function::run_openssl_x509_check_private_key,
    ),
    (
        "openssl_x509_verify",
        certificate_function::run_openssl_x509_verify,
    ),
    (
        "openssl_x509_parse",
        certificate_function::run_openssl_x509_parse,
    ),
    (
        "openssl_x509_checkpurpose",
        certificate_function::run_openssl_x509_checkpurpose,
    ),
    (
        "openssl_x509_read",
        certificate_function::run_openssl_x509_read,
    ),
    (
        "openssl_x509_free",
        certificate_function::run_openssl_x509_free,
    ),
    (
        "openssl_get_cert_locations",
        certificate_function::run_openssl_get_cert_locations,
    ),
    (
        "openssl_pkcs12_export_to_file",
        smime_function::run_openssl_pkcs12_export_to_file,
    ),
    (
        "openssl_pkcs12_export",
        smime_function::run_openssl_pkcs12_export,
    ),
    (
        "openssl_pkcs12_read",
        smime_function::run_openssl_pkcs12_read,
    ),
    (
        "openssl_csr_export_to_file",
        request_function::run_openssl_csr_export_to_file,
    ),
    (
        "openssl_csr_export",
        request_function::run_openssl_csr_export,
    ),
    ("openssl_csr_sign", request_function::run_openssl_csr_sign),
    ("openssl_csr_new", request_function::run_openssl_csr_new),
    (
        "openssl_csr_get_subject",
        request_function::run_openssl_csr_get_subject,
    ),
    (
        "openssl_csr_get_public_key",
        request_function::run_openssl_csr_get_public_key,
    ),
    ("openssl_pkey_new", key_function::run_openssl_pkey_new),
    (
        "openssl_pkey_export_to_file",
        key_function::run_openssl_pkey_export_to_file,
    ),
    ("openssl_pkey_export", key_function::run_openssl_pkey_export),
    (
        "openssl_pkey_get_public",
        key_function::run_openssl_pkey_get_public,
    ),
    (
        "openssl_get_publickey",
        key_function::run_openssl_pkey_get_public,
    ),
    ("openssl_pkey_free", key_function::run_openssl_pkey_free),
    ("openssl_free_key", key_function::run_openssl_pkey_free),
    (
        "openssl_pkey_get_private",
        key_function::run_openssl_pkey_get_private,
    ),
    (
        "openssl_get_privatekey",
        key_function::run_openssl_pkey_get_private,
    ),
    (
        "openssl_pkey_get_details",
        key_function::run_openssl_pkey_get_details,
    ),
    (
        "openssl_dh_compute_key",
        key_function::run_openssl_dh_compute_key,
    ),
    ("openssl_pkey_derive", key_function::run_openssl_pkey_derive),
    ("openssl_pbkdf2", crypto_function::run_openssl_pbkdf2),
    (
        "openssl_pkcs7_verify",
        smime_function::run_openssl_pkcs7_verify,
    ),
    (
        "openssl_pkcs7_encrypt",
        smime_function::run_openssl_pkcs7_encrypt,
    ),
    ("openssl_pkcs7_sign", smime_function::run_openssl_pkcs7_sign),
    (
        "openssl_pkcs7_decrypt",
        smime_function::run_openssl_pkcs7_decrypt,
    ),
    ("openssl_pkcs7_read", smime_function::run_openssl_pkcs7_read),
    ("openssl_cms_verify", smime_function::run_openssl_cms_verify),
    (
        "openssl_cms_encrypt",
        smime_function::run_openssl_cms_encrypt,
    ),
    ("openssl_cms_sign", smime_function::run_openssl_cms_sign),
    (
        "openssl_cms_decrypt",
        smime_function::run_openssl_cms_decrypt,
    ),
    ("openssl_cms_read", smime_function::run_openssl_cms_read),
    (
        "openssl_private_encrypt",
        crypto_function::run_openssl_private_encrypt,
    ),
    (
        "openssl_private_decrypt",
        crypto_function::run_openssl_private_decrypt,
    ),
    (
        "openssl_public_encrypt",
        crypto_function::run_openssl_public_encrypt,
    ),
    (
        "openssl_public_decrypt",
        crypto_function::run_openssl_public_decrypt,
    ),
    (
        "openssl_error_string",
        crypto_function::run_openssl_error_string,
    ),
    ("openssl_sign", crypto_function::run_openssl_sign),
    ("openssl_verify", crypto_function::run_openssl_verify),
    ("openssl_seal", crypto_function::run_openssl_seal),
    ("openssl_open", crypto_function::run_openssl_open),
    (
        "openssl_get_md_methods",
        crypto_function::run_openssl_get_md_methods,
    ),
    (
        "openssl_get_cipher_methods",
        crypto_function::run_openssl_get_cipher_methods,
    ),
    (
        "openssl_get_curve_names",
        crypto_function::run_openssl_get_curve_names,
    ),
    ("openssl_digest", crypto_function::run_openssl_digest),
    ("openssl_encrypt", crypto_function::run_openssl_encrypt),
    ("openssl_decrypt", crypto_function::run_openssl_decrypt),
    (
        "openssl_cipher_iv_length",
        crypto_function::run_openssl_cipher_iv_length,
    ),
    (
        "openssl_cipher_key_length",
        crypto_function::run_openssl_cipher_key_length,
    ),
    (
        "openssl_random_pseudo_bytes",
        crypto_function::run_openssl_random_pseudo_bytes,
    ),
    ("openssl_spki_new", smime_function::run_openssl_spki_new),
    (
        "openssl_spki_verify",
        smime_function::run_openssl_spki_verify,
    ),
    (
        "openssl_spki_export",
        smime_function::run_openssl_spki_export,
    ),
    (
        "openssl_spki_export_challenge",
        smime_function::run_openssl_spki_export_challenge,
    ),
];

const OPENSSL_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "OpenSSLCertificate",
        create_payload: Some(openssl_support::create_unset_certificate_payload),
    },
    NativeClass {
        class_name: "OpenSSLCertificateSigningRequest",
        create_payload: Some(openssl_support::create_unset_request_payload),
    },
    NativeClass {
        class_name: "OpenSSLAsymmetricKey",
        create_payload: Some(openssl_support::create_unset_key_payload),
    },
];

const OPENSSL_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "openssl.cafile",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "openssl.capath",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "openssl.libctx",
        default_value: "custom",
        check_value: Some(check_library_context_setting),
        setting_deprecation: None,
    },
];

/// php-src's `OnUpdateLibCtx`: `default` (OpenSSL's global context) or
/// `custom` (the extension's own).
fn check_library_context_setting(
    new_value: &PhpString,
    _current_value: &PhpString,
) -> Result<(), String> {
    match new_value.get_byte_slice() {
        b"default" | b"custom" => Ok(()),
        other_value => Err(format!(
            "OpenSSL libctx \"{}\" cannot be found",
            String::from_utf8_lossy(other_value)
        )),
    }
}

/// The constants whose values come from the bundled OpenSSL.
fn add_openssl_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    constant_items.push((
        "OPENSSL_VERSION_TEXT".to_string(),
        make_string_value(ssl::OPENSSL_VERSION_TEXT.as_bytes()),
    ));
    constant_items.push((
        "OPENSSL_VERSION_NUMBER".to_string(),
        PhpValue::Int(ssl::OPENSSL_VERSION_NUMBER),
    ));
}
