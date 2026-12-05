//! OpenSSL 3.5.10's libssl and libcrypto, the release of <https://www.openssl.org/>
//! (`openssl-3.5.10.tar.gz`, checked against its published SHA-256),
//! built by `build.rs` with OpenSSL's own `Configure` and linked
//! statically, so nphp's openssl extension has PHP's cipher names, error
//! strings and edge cases without a system OpenSSL, and pdo_mysql and
//! pdo_pgsql have TLS.
//!
//! Only the functions, types and constants nphp uses are declared, with
//! the C names and types of OpenSSL's headers (the 3.0 names: OpenSSL 1.x
//! names that are macros now, like `EVP_CIPHER_iv_length()`, are declared
//! by the function they stand for). The `nphp_openssl_*` functions are the
//! C helpers of `glue/`. To update OpenSSL, replace `openssl/` with the
//! same files of a newer release (see the README).

#![allow(non_camel_case_types, non_upper_case_globals, non_snake_case)]

use std::ffi::{c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void};

macro_rules! declare_opaque_types {
    ($($type_name:ident),* $(,)?) => {
        $(
            #[repr(C)]
            pub struct $type_name {
                _private_field: [u8; 0],
            }
        )*
    };
}

declare_opaque_types!(
    ASN1_INTEGER,
    ASN1_OBJECT,
    ASN1_STRING,
    ASN1_TIME,
    BIGNUM,
    BIO,
    BIO_METHOD,
    BN_CTX,
    CMS_ContentInfo,
    CONF,
    EC_GROUP,
    EC_POINT,
    EVP_CIPHER,
    EVP_CIPHER_CTX,
    EVP_MD,
    EVP_MD_CTX,
    EVP_PKEY,
    EVP_PKEY_CTX,
    NETSCAPE_SPKI,
    OSSL_LIB_CTX,
    OSSL_PARAM,
    OSSL_PARAM_BLD,
    OPENSSL_STACK,
    PKCS12,
    PKCS7,
    SSL,
    SSL_CTX,
    SSL_METHOD,
    SSL_CIPHER,
    X509,
    X509_CRL,
    X509_EXTENSION,
    X509_LOOKUP,
    X509_LOOKUP_METHOD,
    X509_NAME,
    X509_NAME_ENTRY,
    X509_PUBKEY,
    X509_PURPOSE,
    X509_REQ,
    X509_STORE,
    X509_STORE_CTX,
);

/// `BUF_MEM`: a memory BIO's buffer.
#[repr(C)]
pub struct BUF_MEM {
    pub length: usize,
    pub data: *mut c_char,
    pub max: usize,
    pub flags: c_ulong,
}

/// `OBJ_NAME`: an entry of `OBJ_NAME_do_all_sorted()`.
#[repr(C)]
pub struct OBJ_NAME {
    pub type_: c_int,
    pub alias: c_int,
    pub name: *const c_char,
    pub data: *const c_char,
}

/// `CONF_VALUE`: a line of a configuration section.
#[repr(C)]
pub struct CONF_VALUE {
    pub section: *mut c_char,
    pub name: *mut c_char,
    pub value: *mut c_char,
}

/// `EC_builtin_curve`.
#[repr(C)]
pub struct EC_builtin_curve {
    pub nid: c_int,
    pub comment: *const c_char,
}

/// `pem_password_cb`.
pub type pem_password_cb = unsafe extern "C" fn(*mut c_char, c_int, c_int, *mut c_void) -> c_int;

/// `d2i_of_void`.
pub type d2i_of_void =
    unsafe extern "C" fn(*mut *mut c_void, *mut *const c_uchar, c_long) -> *mut c_void;

pub const NID_undef: c_int = 0;
pub const NID_rsaEncryption: c_int = 6;
pub const NID_dhKeyAgreement: c_int = 28;
pub const NID_dsa: c_int = 116;
pub const NID_X9_62_id_ecPublicKey: c_int = 408;
pub const NID_subject_alt_name: c_int = 85;
pub const NID_pkcs7_signed: c_int = 22;
pub const NID_pkcs7_signedAndEnveloped: c_int = 24;
pub const NID_chacha20_poly1305: c_int = 1018;
pub const NID_X25519: c_int = 1034;
pub const NID_X448: c_int = 1035;
pub const NID_ED25519: c_int = 1087;
pub const NID_ED448: c_int = 1088;
pub const NID_sm2: c_int = 1172;

pub const EVP_PKEY_RSA: c_int = NID_rsaEncryption;
pub const EVP_PKEY_DSA: c_int = NID_dsa;
pub const EVP_PKEY_DH: c_int = NID_dhKeyAgreement;
pub const EVP_PKEY_EC: c_int = NID_X9_62_id_ecPublicKey;
pub const EVP_PKEY_X25519: c_int = NID_X25519;
pub const EVP_PKEY_ED25519: c_int = NID_ED25519;
pub const EVP_PKEY_X448: c_int = NID_X448;
pub const EVP_PKEY_ED448: c_int = NID_ED448;
pub const EVP_PKEY_KEYMGMT: c_int = -1;
/// `EVP_PKEY_KEYPAIR`: public and private key with every parameter.
pub const EVP_PKEY_KEYPAIR: c_int = 0x87;

pub const EVP_MAX_MD_SIZE: usize = 64;
pub const EVP_MAX_IV_LENGTH: usize = 16;
pub const EVP_CIPH_GCM_MODE: c_int = 0x6;
pub const EVP_CIPH_CCM_MODE: c_int = 0x7;
pub const EVP_CIPH_WRAP_MODE: c_int = 0x10002;
pub const EVP_CIPH_OCB_MODE: c_int = 0x10003;
pub const EVP_CTRL_AEAD_SET_IVLEN: c_int = 0x9;
pub const EVP_CTRL_AEAD_GET_TAG: c_int = 0x10;
pub const EVP_CTRL_AEAD_SET_TAG: c_int = 0x11;

pub const RSA_PKCS1_PADDING: c_int = 1;
pub const RSA_NO_PADDING: c_int = 3;
pub const RSA_PKCS1_OAEP_PADDING: c_int = 4;
pub const RSA_PKCS1_PSS_PADDING: c_int = 6;

pub const BIO_CTRL_RESET: c_int = 1;
pub const BIO_CTRL_INFO: c_int = 3;
pub const BIO_C_GET_BUF_MEM_PTR: c_int = 115;

pub const X509_FILETYPE_PEM: c_int = 1;
pub const X509_FILETYPE_DEFAULT: c_int = 3;
pub const X509_L_FILE_LOAD: c_int = 1;
pub const X509_L_ADD_DIR: c_int = 2;

pub const OBJ_NAME_TYPE_MD_METH: c_int = 0x01;
pub const OBJ_NAME_TYPE_CIPHER_METH: c_int = 0x02;

pub const V_ASN1_UTF8STRING: c_int = 12;
pub const V_ASN1_UTCTIME: c_int = 23;
pub const V_ASN1_GENERALIZEDTIME: c_int = 24;
pub const MBSTRING_UTF8: c_int = 0x1000;

pub const OPENSSL_EC_NAMED_CURVE: c_int = 0x001;
pub const POINT_CONVERSION_COMPRESSED: c_int = 2;

pub const OPENSSL_VERSION: c_int = 0;
pub const OPENSSL_INIT_LOAD_CONFIG: u64 = 0x0000_0040;
pub const OPENSSL_INIT_ADD_ALL_CIPHERS: u64 = 0x0000_0004;
pub const OPENSSL_INIT_ADD_ALL_DIGESTS: u64 = 0x0000_0008;

pub const CONF_MFLAGS_IGNORE_RETURN_CODES: c_ulong = 0x2;
pub const CONF_MFLAGS_IGNORE_MISSING_FILE: c_ulong = 0x10;
pub const CONF_MFLAGS_DEFAULT_SECTION: c_ulong = 0x20;

pub const PKCS7_DETACHED: c_int = 0x40;
pub const PKCS7_BINARY: c_int = 0x80;
pub const CMS_DETACHED: c_uint = 0x40;
pub const CMS_BINARY: c_uint = 0x80;
pub const CMS_STREAM: c_uint = 0x1000;
pub const CMS_PARTIAL: c_uint = 0x4000;

pub const BN_FLG_CONSTTIME: c_int = 0x04;

/// `SSL_OP_*`: `SSL_CTX_set_options()` bits.
pub const SSL_OP_TLSEXT_PADDING: u64 = 1 << 4;
pub const SSL_OP_SAFARI_ECDHE_ECDSA_BUG: u64 = 1 << 6;
pub const SSL_OP_IGNORE_UNEXPECTED_EOF: u64 = 1 << 7;
pub const SSL_OP_DONT_INSERT_EMPTY_FRAGMENTS: u64 = 1 << 11;
pub const SSL_OP_NO_COMPRESSION: u64 = 1 << 17;
pub const SSL_OP_CRYPTOPRO_TLSEXT_BUG: u64 = 1 << 31;
pub const SSL_OP_ALL: u64 = SSL_OP_CRYPTOPRO_TLSEXT_BUG
    | SSL_OP_DONT_INSERT_EMPTY_FRAGMENTS
    | SSL_OP_TLSEXT_PADDING
    | SSL_OP_SAFARI_ECDHE_ECDSA_BUG;
pub const SSL_VERIFY_NONE: c_int = 0;
pub const SSL_VERIFY_PEER: c_int = 1;
pub const SSL_FILETYPE_PEM: c_int = X509_FILETYPE_PEM;
pub const SSL_ERROR_NONE: c_int = 0;
pub const SSL_ERROR_SSL: c_int = 1;
pub const SSL_ERROR_WANT_READ: c_int = 2;
pub const SSL_ERROR_WANT_WRITE: c_int = 3;
pub const SSL_ERROR_SYSCALL: c_int = 5;
pub const SSL_ERROR_ZERO_RETURN: c_int = 6;
pub const TLS1_VERSION: c_int = 0x0301;
pub const TLS1_2_VERSION: c_int = 0x0303;
pub const TLS1_3_VERSION: c_int = 0x0304;
pub const X509_V_OK: c_long = 0;

/// `SSL_verify_cb`: `SSL_CTX_set_verify()`'s callback.
pub type SSL_verify_cb = unsafe extern "C" fn(c_int, *mut X509_STORE_CTX) -> c_int;
/// `SSL_set_info_callback()`'s callback.
pub type SSL_info_cb = unsafe extern "C" fn(*const SSL, c_int, c_int);
/// `SSL_CTX_set_alpn_select_cb()`'s callback.
pub type SSL_alpn_select_cb = unsafe extern "C" fn(
    *mut SSL,
    *mut *const c_uchar,
    *mut c_uchar,
    *const c_uchar,
    c_uint,
    *mut c_void,
) -> c_int;
/// The servername callback of `SSL_CTX_set_tlsext_servername_callback()`.
pub type SSL_servername_cb = unsafe extern "C" fn(*mut SSL, *mut c_int, *mut c_void) -> c_int;

/// `SSL_CTRL_*`: the `SSL_ctrl()` and `SSL_CTX_ctrl()` commands of the
/// macros nphp uses.
pub const SSL_CTRL_SET_TLSEXT_SERVERNAME_CB: c_int = 53;
pub const SSL_CTRL_MODE: c_int = 33;
/// `SSL_MODE_*`.
pub const SSL_MODE_ENABLE_PARTIAL_WRITE: c_long = 0x1;
pub const SSL_MODE_ACCEPT_MOVING_WRITE_BUFFER: c_long = 0x2;
pub const SSL_MODE_RELEASE_BUFFERS: c_long = 0x10;
pub const SSL_OP_NO_TICKET: u64 = 1 << 14;
pub const SSL_OP_CIPHER_SERVER_PREFERENCE: u64 = 1 << 22;
pub const SSL_SENT_SHUTDOWN: c_int = 1;
pub const SSL_RECEIVED_SHUTDOWN: c_int = 2;
pub const SSL_CB_HANDSHAKE_START: c_int = 0x10;
pub const SSL_TLSEXT_ERR_OK: c_int = 0;
pub const SSL_TLSEXT_ERR_NOACK: c_int = 3;
pub const TLSEXT_NAMETYPE_host_name: c_int = 0;
pub const OPENSSL_NPN_NEGOTIATED: c_int = 1;
pub const SSL_R_NO_SHARED_CIPHER: c_ulong = 193;
pub const TLS1_1_VERSION: c_int = 0x0302;
pub const X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT: c_int = 18;
pub const X509_V_ERR_CERT_CHAIN_TOO_LONG: c_int = 22;
pub const GEN_OTHERNAME: c_int = 0;
pub const GEN_DNS: c_int = 2;
pub const GEN_URI: c_int = 6;
pub const GEN_IPADD: c_int = 7;

/// `GENERAL_NAME`: its type and the pointer of its union.
#[repr(C)]
pub struct GENERAL_NAME {
    pub name_type: c_int,
    pub name_value: *mut c_void,
}

/// `ERR_GET_REASON()`, an inline function of OpenSSL 3's `err.h`.
pub fn ERR_GET_REASON(error_code: c_ulong) -> c_ulong {
    const ERR_SYSTEM_FLAG: c_ulong = (c_int::MAX as c_ulong) + 1;
    const ERR_SYSTEM_MASK: c_ulong = c_int::MAX as c_ulong;
    const ERR_REASON_MASK: c_ulong = 0x7F_FFFF;
    if error_code & ERR_SYSTEM_FLAG != 0 {
        return error_code & ERR_SYSTEM_MASK;
    }
    error_code & ERR_REASON_MASK
}

/// `OPENSSL_VERSION_NUMBER` of the bundled release.
pub const OPENSSL_VERSION_NUMBER: i64 = 0x3050_00A0;
/// `OPENSSL_VERSION_TEXT` of the bundled release.
pub const OPENSSL_VERSION_TEXT: &str = "OpenSSL 3.5.10 1 Dec 2026";

pub const OSSL_PKEY_PARAM_RSA_N: &[u8] = b"n\0";
pub const OSSL_PKEY_PARAM_RSA_E: &[u8] = b"e\0";
pub const OSSL_PKEY_PARAM_RSA_D: &[u8] = b"d\0";
pub const OSSL_PKEY_PARAM_RSA_FACTOR1: &[u8] = b"rsa-factor1\0";
pub const OSSL_PKEY_PARAM_RSA_FACTOR2: &[u8] = b"rsa-factor2\0";
pub const OSSL_PKEY_PARAM_RSA_EXPONENT1: &[u8] = b"rsa-exponent1\0";
pub const OSSL_PKEY_PARAM_RSA_EXPONENT2: &[u8] = b"rsa-exponent2\0";
pub const OSSL_PKEY_PARAM_RSA_COEFFICIENT1: &[u8] = b"rsa-coefficient1\0";
pub const OSSL_PKEY_PARAM_FFC_P: &[u8] = b"p\0";
pub const OSSL_PKEY_PARAM_FFC_Q: &[u8] = b"q\0";
pub const OSSL_PKEY_PARAM_FFC_G: &[u8] = b"g\0";
pub const OSSL_PKEY_PARAM_PRIV_KEY: &[u8] = b"priv\0";
pub const OSSL_PKEY_PARAM_PUB_KEY: &[u8] = b"pub\0";
pub const OSSL_PKEY_PARAM_GROUP_NAME: &[u8] = b"group\0";
pub const OSSL_PKEY_PARAM_EC_PUB_X: &[u8] = b"qx\0";
pub const OSSL_PKEY_PARAM_EC_PUB_Y: &[u8] = b"qy\0";
pub const OSSL_PKEY_PARAM_EC_P: &[u8] = b"p\0";
pub const OSSL_PKEY_PARAM_EC_A: &[u8] = b"a\0";
pub const OSSL_PKEY_PARAM_EC_B: &[u8] = b"b\0";
pub const OSSL_PKEY_PARAM_EC_ORDER: &[u8] = b"order\0";
pub const OSSL_PKEY_PARAM_EC_COFACTOR: &[u8] = b"cofactor\0";
pub const OSSL_PKEY_PARAM_EC_GENERATOR: &[u8] = b"generator\0";
pub const OSSL_PKEY_PARAM_EC_SEED: &[u8] = b"seed\0";
pub const OSSL_PKEY_PARAM_EC_FIELD_TYPE: &[u8] = b"field-type\0";
pub const SN_X9_62_prime_field: &[u8] = b"prime-field\0";

unsafe extern "C" {
    // Library.
    pub fn OPENSSL_init_crypto(init_options: u64, init_settings: *const c_void) -> c_int;
    pub fn OpenSSL_version(version_type: c_int) -> *const c_char;
    pub fn CRYPTO_free(memory_pointer: *mut c_void, file_name: *const c_char, line_number: c_int);
    pub fn OSSL_LIB_CTX_new() -> *mut OSSL_LIB_CTX;
    pub fn OSSL_LIB_CTX_get0_global_default() -> *mut OSSL_LIB_CTX;
    pub fn CONF_modules_load_file_ex(
        library_context: *mut OSSL_LIB_CTX,
        file_name: *const c_char,
        app_name: *const c_char,
        flag_bits: c_ulong,
    ) -> c_int;

    // Errors.
    pub fn ERR_get_error() -> c_ulong;
    pub fn ERR_error_string_n(error_code: c_ulong, buffer: *mut c_char, buffer_length: usize);
    pub fn ERR_set_mark() -> c_int;
    pub fn ERR_pop_to_mark() -> c_int;
    pub fn ERR_clear_error();

    // BIO.
    pub fn BIO_s_mem() -> *const BIO_METHOD;
    pub fn BIO_new(bio_method: *const BIO_METHOD) -> *mut BIO;
    pub fn BIO_new_mem_buf(buffer: *const c_void, buffer_length: c_int) -> *mut BIO;
    pub fn BIO_free(bio: *mut BIO) -> c_int;
    pub fn BIO_new_file(file_name: *const c_char, open_mode: *const c_char) -> *mut BIO;
    pub fn BIO_read(bio: *mut BIO, buffer: *mut c_void, buffer_length: c_int) -> c_int;
    pub fn BIO_write(bio: *mut BIO, data: *const c_void, data_length: c_int) -> c_int;
    pub fn BIO_puts(bio: *mut BIO, text: *const c_char) -> c_int;
    pub fn BIO_ctrl(
        bio: *mut BIO,
        command: c_int,
        long_argument: c_long,
        pointer_argument: *mut c_void,
    ) -> c_long;

    // Random.
    pub fn RAND_bytes(buffer: *mut c_uchar, byte_count: c_int) -> c_int;
    pub fn RAND_file_name(buffer: *mut c_char, buffer_length: usize) -> *const c_char;
    pub fn RAND_load_file(file_name: *const c_char, byte_count: c_long) -> c_int;
    pub fn RAND_write_file(file_name: *const c_char) -> c_int;
    pub fn RAND_status() -> c_int;

    // Objects.
    pub fn OBJ_obj2nid(object: *const ASN1_OBJECT) -> c_int;
    pub fn OBJ_nid2sn(nid: c_int) -> *const c_char;
    pub fn OBJ_nid2ln(nid: c_int) -> *const c_char;
    pub fn OBJ_nid2obj(nid: c_int) -> *mut ASN1_OBJECT;
    pub fn OBJ_sn2nid(short_name: *const c_char) -> c_int;
    pub fn OBJ_ln2nid(long_name: *const c_char) -> c_int;
    pub fn OBJ_txt2nid(text: *const c_char) -> c_int;
    pub fn OBJ_obj2txt(
        buffer: *mut c_char,
        buffer_length: c_int,
        object: *const ASN1_OBJECT,
        no_name: c_int,
    ) -> c_int;
    pub fn OBJ_create(
        oid: *const c_char,
        short_name: *const c_char,
        long_name: *const c_char,
    ) -> c_int;
    pub fn OBJ_create_objects(bio: *mut BIO) -> c_int;
    pub fn OBJ_NAME_get(name: *const c_char, name_type: c_int) -> *const c_char;
    pub fn OBJ_NAME_do_all_sorted(
        name_type: c_int,
        name_callback: unsafe extern "C" fn(*const OBJ_NAME, *mut c_void),
        callback_argument: *mut c_void,
    );
    pub fn ASN1_OBJECT_free(object: *mut ASN1_OBJECT);

    // ASN.1.
    pub fn ASN1_STRING_type(asn1_string: *const ASN1_STRING) -> c_int;
    pub fn ASN1_STRING_get0_data(asn1_string: *const ASN1_STRING) -> *const c_uchar;
    pub fn ASN1_STRING_length(asn1_string: *const ASN1_STRING) -> c_int;
    pub fn ASN1_STRING_to_UTF8(output: *mut *mut c_uchar, asn1_string: *const ASN1_STRING)
    -> c_int;
    pub fn ASN1_STRING_set(
        asn1_string: *mut ASN1_STRING,
        data: *const c_void,
        data_length: c_int,
    ) -> c_int;
    pub fn ASN1_STRING_set_default_mask_asc(mask_text: *const c_char) -> c_int;
    pub fn ASN1_INTEGER_to_BN(
        asn1_integer: *const ASN1_INTEGER,
        bignum: *mut BIGNUM,
    ) -> *mut BIGNUM;
    pub fn ASN1_INTEGER_set_int64(asn1_integer: *mut ASN1_INTEGER, int_value: i64) -> c_int;
    pub fn ASN1_INTEGER_set(asn1_integer: *mut ASN1_INTEGER, long_value: c_long) -> c_int;
    pub fn a2i_ASN1_INTEGER(
        bio: *mut BIO,
        asn1_integer: *mut ASN1_INTEGER,
        buffer: *mut c_char,
        buffer_size: c_int,
    ) -> c_int;
    pub fn i2s_ASN1_INTEGER(method: *mut c_void, asn1_integer: *const ASN1_INTEGER) -> *mut c_char;
    pub fn PEM_ASN1_read_bio(
        d2i_function: d2i_of_void,
        pem_name: *const c_char,
        bio: *mut BIO,
        object: *mut *mut c_void,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
    ) -> *mut c_void;

    // Big numbers.
    pub fn BN_new() -> *mut BIGNUM;
    pub fn BN_free(bignum: *mut BIGNUM);
    pub fn BN_bin2bn(data: *const c_uchar, data_length: c_int, bignum: *mut BIGNUM) -> *mut BIGNUM;
    pub fn BN_bn2bin(bignum: *const BIGNUM, output: *mut c_uchar) -> c_int;
    pub fn BN_num_bits(bignum: *const BIGNUM) -> c_int;
    pub fn BN_bn2hex(bignum: *const BIGNUM) -> *mut c_char;
    pub fn BN_with_flags(destination: *mut BIGNUM, source: *const BIGNUM, flag_bits: c_int);
    pub fn BN_mod_exp_mont(
        result: *mut BIGNUM,
        base: *const BIGNUM,
        exponent: *const BIGNUM,
        modulus: *const BIGNUM,
        bn_context: *mut BN_CTX,
        montgomery_context: *mut c_void,
    ) -> c_int;
    pub fn BN_CTX_new() -> *mut BN_CTX;
    pub fn BN_CTX_free(bn_context: *mut BN_CTX);

    // Stacks.
    pub fn OPENSSL_sk_num(stack: *const OPENSSL_STACK) -> c_int;
    pub fn OPENSSL_sk_value(stack: *const OPENSSL_STACK, item_index: c_int) -> *mut c_void;
    pub fn OPENSSL_sk_new_null() -> *mut OPENSSL_STACK;
    pub fn OPENSSL_sk_push(stack: *mut OPENSSL_STACK, item: *const c_void) -> c_int;
    pub fn OPENSSL_sk_pop(stack: *mut OPENSSL_STACK) -> *mut c_void;
    pub fn OPENSSL_sk_free(stack: *mut OPENSSL_STACK);

    // Digests and ciphers.
    pub fn EVP_MD_fetch(
        library_context: *mut OSSL_LIB_CTX,
        algorithm: *const c_char,
        properties: *const c_char,
    ) -> *mut EVP_MD;
    pub fn EVP_MD_free(digest: *mut EVP_MD);
    pub fn EVP_MD_get_size(digest: *const EVP_MD) -> c_int;
    pub fn EVP_md_null() -> *const EVP_MD;
    pub fn EVP_MD_CTX_new() -> *mut EVP_MD_CTX;
    pub fn EVP_MD_CTX_free(digest_context: *mut EVP_MD_CTX);
    pub fn EVP_DigestInit(digest_context: *mut EVP_MD_CTX, digest: *const EVP_MD) -> c_int;
    pub fn EVP_DigestUpdate(
        digest_context: *mut EVP_MD_CTX,
        data: *const c_void,
        data_length: usize,
    ) -> c_int;
    pub fn EVP_DigestFinal(
        digest_context: *mut EVP_MD_CTX,
        output: *mut c_uchar,
        output_length: *mut c_uint,
    ) -> c_int;
    pub fn EVP_DigestSignInit(
        digest_context: *mut EVP_MD_CTX,
        key_context: *mut *mut EVP_PKEY_CTX,
        digest: *const EVP_MD,
        engine: *mut c_void,
        key: *mut EVP_PKEY,
    ) -> c_int;
    pub fn EVP_DigestSign(
        digest_context: *mut EVP_MD_CTX,
        signature: *mut c_uchar,
        signature_length: *mut usize,
        data: *const c_uchar,
        data_length: usize,
    ) -> c_int;
    pub fn EVP_DigestVerifyInit(
        digest_context: *mut EVP_MD_CTX,
        key_context: *mut *mut EVP_PKEY_CTX,
        digest: *const EVP_MD,
        engine: *mut c_void,
        key: *mut EVP_PKEY,
    ) -> c_int;
    pub fn EVP_DigestVerify(
        digest_context: *mut EVP_MD_CTX,
        signature: *const c_uchar,
        signature_length: usize,
        data: *const c_uchar,
        data_length: usize,
    ) -> c_int;
    pub fn EVP_CIPHER_fetch(
        library_context: *mut OSSL_LIB_CTX,
        algorithm: *const c_char,
        properties: *const c_char,
    ) -> *mut EVP_CIPHER;
    pub fn EVP_CIPHER_free(cipher: *mut EVP_CIPHER);
    pub fn EVP_CIPHER_get_iv_length(cipher: *const EVP_CIPHER) -> c_int;
    pub fn EVP_CIPHER_get_key_length(cipher: *const EVP_CIPHER) -> c_int;
    pub fn EVP_CIPHER_get_block_size(cipher: *const EVP_CIPHER) -> c_int;
    pub fn EVP_CIPHER_get_mode(cipher: *const EVP_CIPHER) -> c_int;
    pub fn EVP_CIPHER_get_nid(cipher: *const EVP_CIPHER) -> c_int;
    pub fn EVP_CIPHER_get0_name(cipher: *const EVP_CIPHER) -> *const c_char;
    pub fn EVP_CIPHER_names_do_all(
        cipher: *const EVP_CIPHER,
        name_callback: unsafe extern "C" fn(*const c_char, *mut c_void),
        callback_argument: *mut c_void,
    ) -> c_int;
    pub fn EVP_CIPHER_do_all_provided(
        library_context: *mut OSSL_LIB_CTX,
        cipher_callback: unsafe extern "C" fn(*mut EVP_CIPHER, *mut c_void),
        callback_argument: *mut c_void,
    );
    pub fn EVP_des_ede3_cbc() -> *const EVP_CIPHER;
    pub fn EVP_CIPHER_CTX_new() -> *mut EVP_CIPHER_CTX;
    pub fn EVP_CIPHER_CTX_free(cipher_context: *mut EVP_CIPHER_CTX);
    pub fn EVP_CIPHER_CTX_reset(cipher_context: *mut EVP_CIPHER_CTX) -> c_int;
    pub fn EVP_CIPHER_CTX_ctrl(
        cipher_context: *mut EVP_CIPHER_CTX,
        control_type: c_int,
        int_argument: c_int,
        pointer_argument: *mut c_void,
    ) -> c_int;
    pub fn EVP_CIPHER_CTX_set_key_length(
        cipher_context: *mut EVP_CIPHER_CTX,
        key_length: c_int,
    ) -> c_int;
    pub fn EVP_CIPHER_CTX_set_padding(
        cipher_context: *mut EVP_CIPHER_CTX,
        padding_on: c_int,
    ) -> c_int;
    pub fn EVP_CIPHER_CTX_get_block_size(cipher_context: *const EVP_CIPHER_CTX) -> c_int;
    pub fn EVP_CipherInit_ex(
        cipher_context: *mut EVP_CIPHER_CTX,
        cipher: *const EVP_CIPHER,
        engine: *mut c_void,
        key: *const c_uchar,
        iv: *const c_uchar,
        encrypt: c_int,
    ) -> c_int;
    pub fn EVP_CipherUpdate(
        cipher_context: *mut EVP_CIPHER_CTX,
        output: *mut c_uchar,
        output_length: *mut c_int,
        input: *const c_uchar,
        input_length: c_int,
    ) -> c_int;
    pub fn EVP_EncryptFinal(
        cipher_context: *mut EVP_CIPHER_CTX,
        output: *mut c_uchar,
        output_length: *mut c_int,
    ) -> c_int;
    pub fn EVP_DecryptFinal(
        cipher_context: *mut EVP_CIPHER_CTX,
        output: *mut c_uchar,
        output_length: *mut c_int,
    ) -> c_int;
    pub fn EVP_EncryptInit(
        cipher_context: *mut EVP_CIPHER_CTX,
        cipher: *const EVP_CIPHER,
        key: *const c_uchar,
        iv: *const c_uchar,
    ) -> c_int;
    pub fn EVP_SealInit(
        cipher_context: *mut EVP_CIPHER_CTX,
        cipher: *const EVP_CIPHER,
        encrypted_keys: *mut *mut c_uchar,
        encrypted_key_lengths: *mut c_int,
        iv: *mut c_uchar,
        public_keys: *mut *mut EVP_PKEY,
        key_count: c_int,
    ) -> c_int;
    pub fn EVP_SealFinal(
        cipher_context: *mut EVP_CIPHER_CTX,
        output: *mut c_uchar,
        output_length: *mut c_int,
    ) -> c_int;
    pub fn EVP_OpenInit(
        cipher_context: *mut EVP_CIPHER_CTX,
        cipher: *const EVP_CIPHER,
        encrypted_key: *const c_uchar,
        encrypted_key_length: c_int,
        iv: *const c_uchar,
        private_key: *mut EVP_PKEY,
    ) -> c_int;
    pub fn EVP_OpenFinal(
        cipher_context: *mut EVP_CIPHER_CTX,
        output: *mut c_uchar,
        output_length: *mut c_int,
    ) -> c_int;
    pub fn PKCS5_PBKDF2_HMAC(
        password: *const c_char,
        password_length: c_int,
        salt: *const c_uchar,
        salt_length: c_int,
        iteration_count: c_int,
        digest: *const EVP_MD,
        key_length: c_int,
        output: *mut c_uchar,
    ) -> c_int;

    // Keys.
    pub fn EVP_PKEY_new() -> *mut EVP_PKEY;
    pub fn EVP_PKEY_free(key: *mut EVP_PKEY);
    pub fn EVP_PKEY_up_ref(key: *mut EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_get_id(key: *const EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_get_base_id(key: *const EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_type(nid: c_int) -> c_int;
    pub fn EVP_PKEY_get_bits(key: *const EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_get_size(key: *const EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_get0_type_name(key: *const EVP_PKEY) -> *const c_char;
    pub fn EVP_PKEY_get_bn_param(
        key: *const EVP_PKEY,
        parameter_name: *const c_char,
        bignum: *mut *mut BIGNUM,
    ) -> c_int;
    pub fn EVP_PKEY_get_utf8_string_param(
        key: *const EVP_PKEY,
        parameter_name: *const c_char,
        buffer: *mut c_char,
        buffer_size: usize,
        output_length: *mut usize,
    ) -> c_int;
    pub fn EVP_PKEY_get_octet_string_param(
        key: *const EVP_PKEY,
        parameter_name: *const c_char,
        buffer: *mut c_uchar,
        buffer_size: usize,
        output_length: *mut usize,
    ) -> c_int;
    pub fn EVP_PKEY_copy_parameters(destination: *mut EVP_PKEY, source: *const EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_set1_encoded_public_key(
        key: *mut EVP_PKEY,
        public_key: *const c_uchar,
        key_length: usize,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_new(key: *mut EVP_PKEY, engine: *mut c_void) -> *mut EVP_PKEY_CTX;
    pub fn EVP_PKEY_CTX_new_from_name(
        library_context: *mut OSSL_LIB_CTX,
        key_type: *const c_char,
        properties: *const c_char,
    ) -> *mut EVP_PKEY_CTX;
    pub fn EVP_PKEY_CTX_new_from_pkey(
        library_context: *mut OSSL_LIB_CTX,
        key: *mut EVP_PKEY,
        properties: *const c_char,
    ) -> *mut EVP_PKEY_CTX;
    pub fn EVP_PKEY_CTX_free(key_context: *mut EVP_PKEY_CTX);
    pub fn EVP_PKEY_CTX_set_params(
        key_context: *mut EVP_PKEY_CTX,
        parameter_list: *const OSSL_PARAM,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_rsa_padding(
        key_context: *mut EVP_PKEY_CTX,
        padding_mode: c_int,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_rsa_oaep_md(
        key_context: *mut EVP_PKEY_CTX,
        digest: *const EVP_MD,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_rsa_keygen_bits(
        key_context: *mut EVP_PKEY_CTX,
        bit_count: c_int,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_dsa_paramgen_bits(
        key_context: *mut EVP_PKEY_CTX,
        bit_count: c_int,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_dh_paramgen_prime_len(
        key_context: *mut EVP_PKEY_CTX,
        bit_count: c_int,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_ec_paramgen_curve_nid(
        key_context: *mut EVP_PKEY_CTX,
        nid: c_int,
    ) -> c_int;
    pub fn EVP_PKEY_CTX_set_ec_param_enc(
        key_context: *mut EVP_PKEY_CTX,
        parameter_encoding: c_int,
    ) -> c_int;
    pub fn EVP_PKEY_paramgen_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_paramgen(key_context: *mut EVP_PKEY_CTX, key: *mut *mut EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_keygen_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_keygen(key_context: *mut EVP_PKEY_CTX, key: *mut *mut EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_generate(key_context: *mut EVP_PKEY_CTX, key: *mut *mut EVP_PKEY) -> c_int;
    pub fn EVP_PKEY_fromdata_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_fromdata(
        key_context: *mut EVP_PKEY_CTX,
        key: *mut *mut EVP_PKEY,
        selection: c_int,
        parameter_list: *mut OSSL_PARAM,
    ) -> c_int;
    pub fn EVP_PKEY_check(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_public_check_quick(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_sign_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_sign(
        key_context: *mut EVP_PKEY_CTX,
        signature: *mut c_uchar,
        signature_length: *mut usize,
        data: *const c_uchar,
        data_length: usize,
    ) -> c_int;
    pub fn EVP_PKEY_verify_recover_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_verify_recover(
        key_context: *mut EVP_PKEY_CTX,
        output: *mut c_uchar,
        output_length: *mut usize,
        signature: *const c_uchar,
        signature_length: usize,
    ) -> c_int;
    pub fn EVP_PKEY_encrypt_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_encrypt(
        key_context: *mut EVP_PKEY_CTX,
        output: *mut c_uchar,
        output_length: *mut usize,
        input: *const c_uchar,
        input_length: usize,
    ) -> c_int;
    pub fn EVP_PKEY_decrypt_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_decrypt(
        key_context: *mut EVP_PKEY_CTX,
        output: *mut c_uchar,
        output_length: *mut usize,
        input: *const c_uchar,
        input_length: usize,
    ) -> c_int;
    pub fn EVP_PKEY_derive_init(key_context: *mut EVP_PKEY_CTX) -> c_int;
    pub fn EVP_PKEY_derive_set_peer(
        key_context: *mut EVP_PKEY_CTX,
        peer_key: *mut EVP_PKEY,
    ) -> c_int;
    pub fn EVP_PKEY_derive(
        key_context: *mut EVP_PKEY_CTX,
        output: *mut c_uchar,
        output_length: *mut usize,
    ) -> c_int;
    pub fn OSSL_PARAM_BLD_new() -> *mut OSSL_PARAM_BLD;
    pub fn OSSL_PARAM_BLD_free(parameter_builder: *mut OSSL_PARAM_BLD);
    pub fn OSSL_PARAM_BLD_push_BN(
        parameter_builder: *mut OSSL_PARAM_BLD,
        parameter_name: *const c_char,
        bignum: *const BIGNUM,
    ) -> c_int;
    pub fn OSSL_PARAM_BLD_push_utf8_string(
        parameter_builder: *mut OSSL_PARAM_BLD,
        parameter_name: *const c_char,
        text: *const c_char,
        text_length: usize,
    ) -> c_int;
    pub fn OSSL_PARAM_BLD_push_octet_string(
        parameter_builder: *mut OSSL_PARAM_BLD,
        parameter_name: *const c_char,
        data: *const c_void,
        data_length: usize,
    ) -> c_int;
    pub fn OSSL_PARAM_BLD_to_param(parameter_builder: *mut OSSL_PARAM_BLD) -> *mut OSSL_PARAM;
    pub fn OSSL_PARAM_free(parameter_list: *mut OSSL_PARAM);
    pub fn EC_GROUP_new_by_curve_name_ex(
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
        nid: c_int,
    ) -> *mut EC_GROUP;
    pub fn EC_GROUP_new_curve_GFp(
        p_value: *const BIGNUM,
        a_value: *const BIGNUM,
        b_value: *const BIGNUM,
        bn_context: *mut BN_CTX,
    ) -> *mut EC_GROUP;
    pub fn EC_GROUP_free(group: *mut EC_GROUP);
    pub fn EC_GROUP_set_seed(
        group: *mut EC_GROUP,
        seed: *const c_uchar,
        seed_length: usize,
    ) -> usize;
    pub fn EC_GROUP_set_generator(
        group: *mut EC_GROUP,
        generator: *const EC_POINT,
        order: *const BIGNUM,
        cofactor: *const BIGNUM,
    ) -> c_int;
    pub fn EC_GROUP_check_named_curve(
        group: *const EC_GROUP,
        nist_only: c_int,
        bn_context: *mut BN_CTX,
    ) -> c_int;
    pub fn EC_POINT_new(group: *const EC_GROUP) -> *mut EC_POINT;
    pub fn EC_POINT_free(point: *mut EC_POINT);
    pub fn EC_POINT_oct2point(
        group: *const EC_GROUP,
        point: *mut EC_POINT,
        data: *const c_uchar,
        data_length: usize,
        bn_context: *mut BN_CTX,
    ) -> c_int;
    pub fn EC_POINT_set_affine_coordinates(
        group: *const EC_GROUP,
        point: *mut EC_POINT,
        x_value: *const BIGNUM,
        y_value: *const BIGNUM,
        bn_context: *mut BN_CTX,
    ) -> c_int;
    pub fn EC_POINT_point2buf(
        group: *const EC_GROUP,
        point: *const EC_POINT,
        conversion_form: c_int,
        buffer: *mut *mut c_uchar,
        bn_context: *mut BN_CTX,
    ) -> usize;
    pub fn EC_POINT_mul(
        group: *const EC_GROUP,
        result: *mut EC_POINT,
        generator_scalar: *const BIGNUM,
        point: *const EC_POINT,
        point_scalar: *const BIGNUM,
        bn_context: *mut BN_CTX,
    ) -> c_int;
    pub fn EC_get_builtin_curves(curve_items: *mut EC_builtin_curve, curve_count: usize) -> usize;

    // PEM and DER.
    pub fn PEM_read_bio_X509(
        bio: *mut BIO,
        certificate: *mut *mut X509,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
    ) -> *mut X509;
    pub fn PEM_write_bio_X509(bio: *mut BIO, certificate: *const X509) -> c_int;
    pub fn PEM_read_bio_X509_REQ(
        bio: *mut BIO,
        request: *mut *mut X509_REQ,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
    ) -> *mut X509_REQ;
    pub fn PEM_write_bio_X509_REQ(bio: *mut BIO, request: *const X509_REQ) -> c_int;
    pub fn PEM_write_bio_X509_CRL(bio: *mut BIO, crl: *const X509_CRL) -> c_int;
    pub fn PEM_read_bio_PUBKEY_ex(
        bio: *mut BIO,
        key: *mut *mut EVP_PKEY,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
    ) -> *mut EVP_PKEY;
    pub fn PEM_read_bio_PrivateKey_ex(
        bio: *mut BIO,
        key: *mut *mut EVP_PKEY,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
    ) -> *mut EVP_PKEY;
    pub fn PEM_write_bio_PUBKEY(bio: *mut BIO, key: *const EVP_PKEY) -> c_int;
    pub fn PEM_write_bio_PrivateKey(
        bio: *mut BIO,
        key: *const EVP_PKEY,
        cipher: *const EVP_CIPHER,
        passphrase: *const c_uchar,
        passphrase_length: c_int,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
    ) -> c_int;
    pub fn PEM_X509_INFO_read_bio_ex(
        bio: *mut BIO,
        info_stack: *mut OPENSSL_STACK,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
    ) -> *mut OPENSSL_STACK;
    pub fn PEM_read_bio_PKCS7(
        bio: *mut BIO,
        pkcs7: *mut *mut PKCS7,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
    ) -> *mut PKCS7;
    pub fn PEM_write_bio_PKCS7(bio: *mut BIO, pkcs7: *const PKCS7) -> c_int;
    pub fn PEM_read_bio_CMS(
        bio: *mut BIO,
        cms: *mut *mut CMS_ContentInfo,
        password_callback: Option<pem_password_cb>,
        callback_data: *mut c_void,
    ) -> *mut CMS_ContentInfo;
    pub fn PEM_write_bio_CMS(bio: *mut BIO, cms: *const CMS_ContentInfo) -> c_int;
    pub fn PEM_write_bio_CMS_stream(
        bio: *mut BIO,
        cms: *mut CMS_ContentInfo,
        input: *mut BIO,
        flag_bits: c_int,
    ) -> c_int;
    pub fn d2i_X509(
        certificate: *mut *mut X509,
        input: *mut *const c_uchar,
        input_length: c_long,
    ) -> *mut X509;
    pub fn d2i_PKCS12_bio(bio: *mut BIO, pkcs12: *mut *mut PKCS12) -> *mut PKCS12;
    pub fn i2d_PKCS12_bio(bio: *mut BIO, pkcs12: *const PKCS12) -> c_int;
    pub fn d2i_CMS_bio(bio: *mut BIO, cms: *mut *mut CMS_ContentInfo) -> *mut CMS_ContentInfo;
    pub fn i2d_CMS_bio(bio: *mut BIO, cms: *mut CMS_ContentInfo) -> c_int;

    // X.509 certificates.
    pub fn X509_new_ex(library_context: *mut OSSL_LIB_CTX, properties: *const c_char) -> *mut X509;
    pub fn X509_new() -> *mut X509;
    pub fn X509_free(certificate: *mut X509);
    pub fn X509_dup(certificate: *const X509) -> *mut X509;
    pub fn X509_print(bio: *mut BIO, certificate: *mut X509) -> c_int;
    pub fn X509_digest(
        certificate: *const X509,
        digest: *const EVP_MD,
        output: *mut c_uchar,
        output_length: *mut c_uint,
    ) -> c_int;
    pub fn X509_check_private_key(certificate: *const X509, key: *const EVP_PKEY) -> c_int;
    pub fn X509_verify(certificate: *mut X509, key: *mut EVP_PKEY) -> c_int;
    pub fn X509_get_subject_name(certificate: *const X509) -> *mut X509_NAME;
    pub fn X509_get_issuer_name(certificate: *const X509) -> *mut X509_NAME;
    pub fn X509_subject_name_hash(certificate: *mut X509) -> c_ulong;
    pub fn X509_get_version(certificate: *const X509) -> c_long;
    pub fn X509_set_version(certificate: *mut X509, version: c_long) -> c_int;
    pub fn X509_get_serialNumber(certificate: *mut X509) -> *mut ASN1_INTEGER;
    pub fn X509_getm_notBefore(certificate: *const X509) -> *mut ASN1_TIME;
    pub fn X509_getm_notAfter(certificate: *const X509) -> *mut ASN1_TIME;
    pub fn X509_alias_get0(certificate: *mut X509, alias_length: *mut c_int) -> *mut c_uchar;
    pub fn X509_get_signature_nid(certificate: *const X509) -> c_int;
    pub fn X509_get_ext_count(certificate: *const X509) -> c_int;
    pub fn X509_get_ext(certificate: *const X509, extension_index: c_int) -> *mut X509_EXTENSION;
    pub fn X509_EXTENSION_get_object(extension: *mut X509_EXTENSION) -> *mut ASN1_OBJECT;
    pub fn X509_EXTENSION_get_data(extension: *mut X509_EXTENSION) -> *mut ASN1_STRING;
    pub fn X509V3_EXT_print(
        bio: *mut BIO,
        extension: *mut X509_EXTENSION,
        flag_bits: c_ulong,
        indent: c_int,
    ) -> c_int;
    pub fn X509_PURPOSE_get_count() -> c_int;
    pub fn X509_PURPOSE_get0(purpose_index: c_int) -> *mut X509_PURPOSE;
    pub fn X509_PURPOSE_get_id(purpose: *const X509_PURPOSE) -> c_int;
    pub fn X509_PURPOSE_get0_name(purpose: *const X509_PURPOSE) -> *mut c_char;
    pub fn X509_PURPOSE_get0_sname(purpose: *const X509_PURPOSE) -> *mut c_char;
    pub fn X509_check_purpose(certificate: *mut X509, purpose_id: c_int, is_ca: c_int) -> c_int;
    pub fn X509_get_pubkey(certificate: *mut X509) -> *mut EVP_PKEY;
    pub fn X509_set_subject_name(certificate: *mut X509, name: *const X509_NAME) -> c_int;
    pub fn X509_set_issuer_name(certificate: *mut X509, name: *const X509_NAME) -> c_int;
    pub fn X509_gmtime_adj(asn1_time: *mut ASN1_TIME, adjust_seconds: c_long) -> *mut ASN1_TIME;
    pub fn X509_set_pubkey(certificate: *mut X509, key: *mut EVP_PKEY) -> c_int;
    pub fn X509_sign(certificate: *mut X509, key: *mut EVP_PKEY, digest: *const EVP_MD) -> c_int;
    pub fn X509_get_default_cert_file() -> *const c_char;
    pub fn X509_get_default_cert_file_env() -> *const c_char;
    pub fn X509_get_default_cert_dir() -> *const c_char;
    pub fn X509_get_default_cert_dir_env() -> *const c_char;
    pub fn X509_get_default_private_dir() -> *const c_char;
    pub fn X509_get_default_cert_area() -> *const c_char;
    pub fn X509_NAME_oneline(
        name: *const X509_NAME,
        buffer: *mut c_char,
        buffer_size: c_int,
    ) -> *mut c_char;
    pub fn X509_NAME_entry_count(name: *const X509_NAME) -> c_int;
    pub fn X509_NAME_get_entry(name: *const X509_NAME, entry_index: c_int) -> *mut X509_NAME_ENTRY;
    pub fn X509_NAME_ENTRY_get_object(entry: *const X509_NAME_ENTRY) -> *mut ASN1_OBJECT;
    pub fn X509_NAME_ENTRY_get_data(entry: *const X509_NAME_ENTRY) -> *mut ASN1_STRING;
    pub fn X509_NAME_new() -> *mut X509_NAME;
    pub fn X509_NAME_free(name: *mut X509_NAME);
    pub fn X509_NAME_add_entry_by_NID(
        name: *mut X509_NAME,
        nid: c_int,
        string_type: c_int,
        data: *const c_uchar,
        data_length: c_int,
        location: c_int,
        set_value: c_int,
    ) -> c_int;
    pub fn X509_NAME_add_entry_by_txt(
        name: *mut X509_NAME,
        field: *const c_char,
        string_type: c_int,
        data: *const c_uchar,
        data_length: c_int,
        location: c_int,
        set_value: c_int,
    ) -> c_int;
    pub fn X509_NAME_get_index_by_NID(
        name: *const X509_NAME,
        nid: c_int,
        last_position: c_int,
    ) -> c_int;
    pub fn X509_PUBKEY_get(public_key: *const X509_PUBKEY) -> *mut EVP_PKEY;

    // Requests.
    pub fn X509_REQ_new_ex(
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
    ) -> *mut X509_REQ;
    pub fn X509_REQ_new() -> *mut X509_REQ;
    pub fn X509_REQ_free(request: *mut X509_REQ);
    pub fn X509_REQ_print(bio: *mut BIO, request: *mut X509_REQ) -> c_int;
    pub fn X509_REQ_get_subject_name(request: *const X509_REQ) -> *mut X509_NAME;
    pub fn X509_REQ_get_pubkey(request: *mut X509_REQ) -> *mut EVP_PKEY;
    pub fn X509_REQ_verify(request: *mut X509_REQ, key: *mut EVP_PKEY) -> c_int;
    pub fn X509_REQ_set_version(request: *mut X509_REQ, version: c_long) -> c_int;
    pub fn X509_REQ_set_subject_name(request: *mut X509_REQ, name: *const X509_NAME) -> c_int;
    pub fn X509_REQ_set_pubkey(request: *mut X509_REQ, key: *mut EVP_PKEY) -> c_int;
    pub fn X509_REQ_sign(
        request: *mut X509_REQ,
        key: *mut EVP_PKEY,
        digest: *const EVP_MD,
    ) -> c_int;
    pub fn X509_REQ_add1_attr_by_NID(
        request: *mut X509_REQ,
        nid: c_int,
        string_type: c_int,
        data: *const c_uchar,
        data_length: c_int,
    ) -> c_int;
    pub fn X509_REQ_add1_attr_by_txt(
        request: *mut X509_REQ,
        attribute_name: *const c_char,
        string_type: c_int,
        data: *const c_uchar,
        data_length: c_int,
    ) -> c_int;
    pub fn X509_REQ_get_attr_by_NID(
        request: *const X509_REQ,
        nid: c_int,
        last_position: c_int,
    ) -> c_int;

    // Verification.
    pub fn X509_STORE_new() -> *mut X509_STORE;
    pub fn X509_STORE_free(store: *mut X509_STORE);
    pub fn X509_STORE_add_lookup(
        store: *mut X509_STORE,
        lookup_method: *mut X509_LOOKUP_METHOD,
    ) -> *mut X509_LOOKUP;
    pub fn X509_LOOKUP_file() -> *mut X509_LOOKUP_METHOD;
    pub fn X509_LOOKUP_hash_dir() -> *mut X509_LOOKUP_METHOD;
    pub fn X509_LOOKUP_ctrl(
        lookup: *mut X509_LOOKUP,
        command: c_int,
        text_argument: *const c_char,
        long_argument: c_long,
        return_text: *mut *mut c_char,
    ) -> c_int;
    pub fn X509_STORE_CTX_new() -> *mut X509_STORE_CTX;
    pub fn X509_STORE_CTX_free(store_context: *mut X509_STORE_CTX);
    pub fn X509_STORE_CTX_init(
        store_context: *mut X509_STORE_CTX,
        store: *mut X509_STORE,
        certificate: *mut X509,
        untrusted_chain: *mut OPENSSL_STACK,
    ) -> c_int;
    pub fn X509_STORE_CTX_set_purpose(
        store_context: *mut X509_STORE_CTX,
        purpose_id: c_int,
    ) -> c_int;
    pub fn X509_verify_cert(store_context: *mut X509_STORE_CTX) -> c_int;

    // Configuration.
    pub fn NCONF_new_ex(library_context: *mut OSSL_LIB_CTX, method: *mut c_void) -> *mut CONF;
    pub fn NCONF_free(config: *mut CONF);
    pub fn NCONF_load(
        config: *mut CONF,
        file_name: *const c_char,
        error_line: *mut c_long,
    ) -> c_int;
    pub fn NCONF_get_string(
        config: *const CONF,
        group: *const c_char,
        name: *const c_char,
    ) -> *mut c_char;
    pub fn NCONF_get_number_e(
        config: *const CONF,
        group: *const c_char,
        name: *const c_char,
        result: *mut c_long,
    ) -> c_int;
    pub fn NCONF_get_section(config: *const CONF, section: *const c_char) -> *mut OPENSSL_STACK;

    // PKCS#12, PKCS#7, CMS, SPKI.
    pub fn PKCS12_create(
        passphrase: *const c_char,
        friendly_name: *const c_char,
        key: *mut EVP_PKEY,
        certificate: *mut X509,
        ca_stack: *mut OPENSSL_STACK,
        key_nid: c_int,
        certificate_nid: c_int,
        iteration_count: c_int,
        mac_iteration_count: c_int,
        key_type: c_int,
    ) -> *mut PKCS12;
    pub fn PKCS12_free(pkcs12: *mut PKCS12);
    pub fn PKCS12_parse(
        pkcs12: *mut PKCS12,
        passphrase: *const c_char,
        key: *mut *mut EVP_PKEY,
        certificate: *mut *mut X509,
        ca_stack: *mut *mut OPENSSL_STACK,
    ) -> c_int;
    pub fn PKCS7_new_ex(
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
    ) -> *mut PKCS7;
    pub fn PKCS7_free(pkcs7: *mut PKCS7);
    pub fn SMIME_read_PKCS7(bio: *mut BIO, content: *mut *mut BIO) -> *mut PKCS7;
    pub fn SMIME_write_PKCS7(
        bio: *mut BIO,
        pkcs7: *mut PKCS7,
        data: *mut BIO,
        flag_bits: c_int,
    ) -> c_int;
    pub fn PKCS7_verify(
        pkcs7: *mut PKCS7,
        certificates: *mut OPENSSL_STACK,
        store: *mut X509_STORE,
        input: *mut BIO,
        output: *mut BIO,
        flag_bits: c_int,
    ) -> c_int;
    pub fn PKCS7_get0_signers(
        pkcs7: *mut PKCS7,
        certificates: *mut OPENSSL_STACK,
        flag_bits: c_int,
    ) -> *mut OPENSSL_STACK;
    pub fn PKCS7_encrypt(
        certificates: *mut OPENSSL_STACK,
        input: *mut BIO,
        cipher: *const EVP_CIPHER,
        flag_bits: c_int,
    ) -> *mut PKCS7;
    pub fn PKCS7_sign(
        certificate: *mut X509,
        key: *mut EVP_PKEY,
        certificates: *mut OPENSSL_STACK,
        input: *mut BIO,
        flag_bits: c_int,
    ) -> *mut PKCS7;
    pub fn PKCS7_decrypt(
        pkcs7: *mut PKCS7,
        key: *mut EVP_PKEY,
        certificate: *mut X509,
        output: *mut BIO,
        flag_bits: c_int,
    ) -> c_int;
    pub fn CMS_ContentInfo_new_ex(
        library_context: *mut OSSL_LIB_CTX,
        properties: *const c_char,
    ) -> *mut CMS_ContentInfo;
    pub fn CMS_ContentInfo_free(cms: *mut CMS_ContentInfo);
    pub fn SMIME_read_CMS_ex(
        bio: *mut BIO,
        flag_bits: c_int,
        content: *mut *mut BIO,
        cms: *mut *mut CMS_ContentInfo,
    ) -> *mut CMS_ContentInfo;
    pub fn SMIME_write_CMS(
        bio: *mut BIO,
        cms: *mut CMS_ContentInfo,
        data: *mut BIO,
        flag_bits: c_int,
    ) -> c_int;
    pub fn CMS_verify(
        cms: *mut CMS_ContentInfo,
        certificates: *mut OPENSSL_STACK,
        store: *mut X509_STORE,
        input: *mut BIO,
        output: *mut BIO,
        flag_bits: c_uint,
    ) -> c_int;
    pub fn CMS_get0_signers(cms: *mut CMS_ContentInfo) -> *mut OPENSSL_STACK;
    pub fn CMS_encrypt(
        certificates: *mut OPENSSL_STACK,
        input: *mut BIO,
        cipher: *const EVP_CIPHER,
        flag_bits: c_uint,
    ) -> *mut CMS_ContentInfo;
    pub fn CMS_sign(
        certificate: *mut X509,
        key: *mut EVP_PKEY,
        certificates: *mut OPENSSL_STACK,
        input: *mut BIO,
        flag_bits: c_uint,
    ) -> *mut CMS_ContentInfo;
    pub fn CMS_decrypt(
        cms: *mut CMS_ContentInfo,
        key: *mut EVP_PKEY,
        certificate: *mut X509,
        content: *mut BIO,
        output: *mut BIO,
        flag_bits: c_uint,
    ) -> c_int;
    pub fn CMS_final(
        cms: *mut CMS_ContentInfo,
        data: *mut BIO,
        content: *mut BIO,
        flag_bits: c_uint,
    ) -> c_int;
    pub fn CMS_get0_type(cms: *const CMS_ContentInfo) -> *const ASN1_OBJECT;
    pub fn CMS_get1_certs(cms: *mut CMS_ContentInfo) -> *mut OPENSSL_STACK;
    pub fn CMS_get1_crls(cms: *mut CMS_ContentInfo) -> *mut OPENSSL_STACK;
    pub fn X509_CRL_free(crl: *mut X509_CRL);
    pub fn NETSCAPE_SPKI_new() -> *mut NETSCAPE_SPKI;
    pub fn NETSCAPE_SPKI_free(spki: *mut NETSCAPE_SPKI);
    pub fn NETSCAPE_SPKI_set_pubkey(spki: *mut NETSCAPE_SPKI, key: *mut EVP_PKEY) -> c_int;
    pub fn NETSCAPE_SPKI_sign(
        spki: *mut NETSCAPE_SPKI,
        key: *mut EVP_PKEY,
        digest: *const EVP_MD,
    ) -> c_int;
    pub fn NETSCAPE_SPKI_verify(spki: *mut NETSCAPE_SPKI, key: *mut EVP_PKEY) -> c_int;
    pub fn NETSCAPE_SPKI_b64_encode(spki: *mut NETSCAPE_SPKI) -> *mut c_char;
    pub fn NETSCAPE_SPKI_b64_decode(text: *const c_char, text_length: c_int) -> *mut NETSCAPE_SPKI;

    // libssl: the TLS client of pdo_mysql.
    pub fn TLS_client_method() -> *const SSL_METHOD;
    pub fn SSL_CTX_new(method: *const SSL_METHOD) -> *mut SSL_CTX;
    pub fn SSL_CTX_free(ssl_context: *mut SSL_CTX);
    pub fn SSL_CTX_set_options(ssl_context: *mut SSL_CTX, option_bits: u64) -> u64;
    pub fn SSL_CTX_set_verify(
        ssl_context: *mut SSL_CTX,
        verify_mode: c_int,
        verify_callback: Option<SSL_verify_cb>,
    );
    pub fn SSL_CTX_load_verify_locations(
        ssl_context: *mut SSL_CTX,
        ca_file: *const c_char,
        ca_path: *const c_char,
    ) -> c_int;
    pub fn SSL_CTX_set_default_verify_paths(ssl_context: *mut SSL_CTX) -> c_int;
    pub fn SSL_CTX_use_certificate_chain_file(
        ssl_context: *mut SSL_CTX,
        file_path: *const c_char,
    ) -> c_int;
    pub fn SSL_CTX_use_PrivateKey_file(
        ssl_context: *mut SSL_CTX,
        file_path: *const c_char,
        file_type: c_int,
    ) -> c_int;
    pub fn SSL_CTX_check_private_key(ssl_context: *const SSL_CTX) -> c_int;
    pub fn SSL_CTX_set_cipher_list(ssl_context: *mut SSL_CTX, cipher_list: *const c_char) -> c_int;
    pub fn SSL_CTX_get_cert_store(ssl_context: *const SSL_CTX) -> *mut X509_STORE;
    pub fn X509_STORE_add_cert(store: *mut X509_STORE, certificate: *mut X509) -> c_int;
    pub fn SSL_new(ssl_context: *mut SSL_CTX) -> *mut SSL;
    pub fn SSL_free(ssl_handle: *mut SSL);
    pub fn SSL_set_fd(ssl_handle: *mut SSL, file_descriptor: c_int) -> c_int;
    pub fn SSL_set_connect_state(ssl_handle: *mut SSL);
    pub fn SSL_connect(ssl_handle: *mut SSL) -> c_int;
    pub fn SSL_read(ssl_handle: *mut SSL, buffer: *mut c_void, buffer_length: c_int) -> c_int;
    pub fn SSL_write(ssl_handle: *mut SSL, buffer: *const c_void, buffer_length: c_int) -> c_int;
    pub fn SSL_get_error(ssl_handle: *const SSL, call_result: c_int) -> c_int;
    pub fn SSL_shutdown(ssl_handle: *mut SSL) -> c_int;
    pub fn SSL_get1_peer_certificate(ssl_handle: *const SSL) -> *mut X509;
    pub fn SSL_get_verify_result(ssl_handle: *const SSL) -> c_long;

    // libssl: the TLS socket streams of the openssl extension (php-src's
    // xp_ssl.c).
    pub fn TLS_server_method() -> *const SSL_METHOD;
    pub fn SSL_CTX_get_options(ssl_context: *const SSL_CTX) -> u64;
    pub fn SSL_CTX_ctrl(
        ssl_context: *mut SSL_CTX,
        control_command: c_int,
        long_argument: c_long,
        pointer_argument: *mut c_void,
    ) -> c_long;
    pub fn SSL_CTX_callback_ctrl(
        ssl_context: *mut SSL_CTX,
        control_command: c_int,
        callback_function: Option<unsafe extern "C" fn()>,
    ) -> c_long;
    pub fn SSL_ctrl(
        ssl_handle: *mut SSL,
        control_command: c_int,
        long_argument: c_long,
        pointer_argument: *mut c_void,
    ) -> c_long;
    pub fn SSL_CTX_set_security_level(ssl_context: *mut SSL_CTX, security_level: c_int);
    pub fn SSL_CTX_set_alpn_protos(
        ssl_context: *mut SSL_CTX,
        protocol_list: *const c_uchar,
        list_length: c_uint,
    ) -> c_int;
    pub fn SSL_CTX_set_alpn_select_cb(
        ssl_context: *mut SSL_CTX,
        select_callback: Option<SSL_alpn_select_cb>,
        callback_data: *mut c_void,
    );
    pub fn SSL_get0_alpn_selected(
        ssl_handle: *const SSL,
        protocol_data: *mut *const c_uchar,
        protocol_length: *mut c_uint,
    );
    pub fn SSL_select_next_proto(
        output_data: *mut *mut c_uchar,
        output_length: *mut c_uchar,
        server_list: *const c_uchar,
        server_length: c_uint,
        client_list: *const c_uchar,
        client_length: c_uint,
    ) -> c_int;
    pub fn SSL_CTX_set_default_passwd_cb(
        ssl_context: *mut SSL_CTX,
        password_callback: Option<pem_password_cb>,
    );
    pub fn SSL_CTX_set_default_passwd_cb_userdata(
        ssl_context: *mut SSL_CTX,
        callback_data: *mut c_void,
    );
    pub fn SSL_load_client_CA_file(file_path: *const c_char) -> *mut OPENSSL_STACK;
    pub fn SSL_CTX_set_client_CA_list(ssl_context: *mut SSL_CTX, name_stack: *mut OPENSSL_STACK);
    pub fn SSL_CTX_set0_tmp_dh_pkey(ssl_context: *mut SSL_CTX, dh_key: *mut EVP_PKEY) -> c_int;
    pub fn PEM_read_bio_Parameters(bio: *mut BIO, key_output: *mut *mut EVP_PKEY) -> *mut EVP_PKEY;
    pub fn SSL_set_ex_data(
        ssl_handle: *mut SSL,
        data_index: c_int,
        data_pointer: *mut c_void,
    ) -> c_int;
    pub fn SSL_get_ex_data(ssl_handle: *const SSL, data_index: c_int) -> *mut c_void;
    pub fn SSL_get_ex_data_X509_STORE_CTX_idx() -> c_int;
    pub fn X509_STORE_CTX_get_ex_data(
        store_context: *const X509_STORE_CTX,
        data_index: c_int,
    ) -> *mut c_void;
    pub fn X509_STORE_CTX_get_error(store_context: *const X509_STORE_CTX) -> c_int;
    pub fn X509_STORE_CTX_get_error_depth(store_context: *const X509_STORE_CTX) -> c_int;
    pub fn X509_STORE_CTX_set_error(store_context: *mut X509_STORE_CTX, error_code: c_int);
    pub fn X509_verify_cert_error_string(error_code: c_long) -> *const c_char;
    pub fn SSL_set_accept_state(ssl_handle: *mut SSL);
    pub fn SSL_accept(ssl_handle: *mut SSL) -> c_int;
    pub fn SSL_set_shutdown(ssl_handle: *mut SSL, shutdown_mode: c_int);
    pub fn SSL_pending(ssl_handle: *const SSL) -> c_int;
    pub fn SSL_peek(ssl_handle: *mut SSL, buffer: *mut c_void, buffer_length: c_int) -> c_int;
    pub fn SSL_version(ssl_handle: *const SSL) -> c_int;
    pub fn SSL_get_current_cipher(ssl_handle: *const SSL) -> *const SSL_CIPHER;
    pub fn SSL_CIPHER_get_name(cipher: *const SSL_CIPHER) -> *const c_char;
    pub fn SSL_CIPHER_get_bits(cipher: *const SSL_CIPHER, algorithm_bits: *mut c_int) -> c_int;
    pub fn SSL_CIPHER_get_version(cipher: *const SSL_CIPHER) -> *const c_char;
    pub fn SSL_get_peer_cert_chain(ssl_handle: *const SSL) -> *mut OPENSSL_STACK;
    pub fn SSL_copy_session_id(target_handle: *mut SSL, source_handle: *const SSL) -> c_int;
    pub fn SSL_set_info_callback(ssl_handle: *mut SSL, info_callback: Option<SSL_info_cb>);
    pub fn SSL_get_servername(ssl_handle: *const SSL, name_type: c_int) -> *const c_char;
    pub fn SSL_set_SSL_CTX(ssl_handle: *mut SSL, ssl_context: *mut SSL_CTX) -> *mut SSL_CTX;
    pub fn ERR_peek_error() -> c_ulong;
    pub fn X509_get_ext_d2i(
        certificate: *const X509,
        extension_nid: c_int,
        critical_output: *mut c_int,
        index_output: *mut c_int,
    ) -> *mut c_void;
    pub fn GENERAL_NAME_free(general_name: *mut c_void);
    pub fn OPENSSL_sk_pop_free(
        stack: *mut OPENSSL_STACK,
        free_function: Option<unsafe extern "C" fn(*mut c_void)>,
    );

    // glue/nphp_openssl_glue.c.
    pub fn nphp_openssl_print_subject_alt_name(
        bio: *mut BIO,
        extension: *mut X509_EXTENSION,
    ) -> c_int;
    pub fn nphp_openssl_get_spki_challenge(spki: *mut NETSCAPE_SPKI) -> *mut ASN1_STRING;
    pub fn nphp_openssl_get_spki_pubkey(spki: *mut NETSCAPE_SPKI) -> *mut X509_PUBKEY;
    pub fn nphp_openssl_get_pkcs7_certs(pkcs7: *mut PKCS7) -> *mut OPENSSL_STACK;
    pub fn nphp_openssl_get_pkcs7_crls(pkcs7: *mut PKCS7) -> *mut OPENSSL_STACK;
    pub fn nphp_openssl_take_info_certs(info_stack: *mut OPENSSL_STACK) -> *mut OPENSSL_STACK;
    pub fn nphp_openssl_check_extension_section(config: *mut CONF, section: *const c_char)
    -> c_int;
    pub fn nphp_openssl_add_certificate_extensions(
        config: *mut CONF,
        section: *const c_char,
        issuer: *mut X509,
        subject: *mut X509,
        request: *mut X509_REQ,
    ) -> c_int;
    pub fn nphp_openssl_add_request_extensions(
        config: *mut CONF,
        section: *const c_char,
        request: *mut X509_REQ,
    ) -> c_int;
    pub fn nphp_openssl_require_peer_verification(ssl_context: *mut SSL_CTX);
    pub fn nphp_openssl_set_proto_versions(
        ssl_context: *mut SSL_CTX,
        min_version: c_int,
        max_version: c_int,
    ) -> c_int;
    pub fn nphp_openssl_set_server_name(ssl_handle: *mut SSL, server_name: *const c_char) -> c_int;
    pub fn nphp_openssl_check_peer_name(certificate: *mut X509, peer_name: *const c_char) -> c_int;
}

/// `OPENSSL_free()`.
///
/// # Safety
/// `memory_pointer` was allocated by OpenSSL (or is null).
pub unsafe fn OPENSSL_free(memory_pointer: *mut c_void) {
    // SAFETY: the caller's guarantee.
    unsafe { CRYPTO_free(memory_pointer, c"nphp".as_ptr(), 0) }
}
