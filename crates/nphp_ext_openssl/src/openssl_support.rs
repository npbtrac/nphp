//! What every part of the extension shares: the objects' payloads,
//! owned OpenSSL handles, memory BIOs, the files php-src opens with
//! `BIO_new_file()` (read and written here through nphp's file access),
//! path checks, digest and cipher lookups, and php-src's helpers that
//! read a certificate, request or key from a PHP value.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::Path;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, FileAccess, FileWriteMode, FunctionTarget, NativeContext, NativeContextShortcut,
    NativeError, ObjectPayload, PhpArray, PhpString, PhpValue,
};
use nphp_openssl_sys as ssl;

use crate::openssl_state::{
    get_library_context, keep_pending_error, restore_error_mark, set_error_mark, store_errors,
};

macro_rules! define_owned_handle {
    ($(#[$handle_doc:meta])* $handle_name:ident, $c_type:ty, $release_function:path) => {
        $(#[$handle_doc])*
        pub(crate) struct $handle_name {
            handle_pointer: *mut $c_type,
        }

        #[allow(dead_code)]
        impl $handle_name {
            pub(crate) fn create_from(handle_pointer: *mut $c_type) -> Self {
                Self { handle_pointer }
            }

            pub(crate) fn get_pointer(&self) -> *mut $c_type {
                self.handle_pointer
            }

            pub(crate) fn is_null(&self) -> bool {
                self.handle_pointer.is_null()
            }

            /// Gives the pointer away: the handle no longer frees it.
            pub(crate) fn take_pointer(&mut self) -> *mut $c_type {
                std::mem::replace(&mut self.handle_pointer, std::ptr::null_mut())
            }
        }

        impl Drop for $handle_name {
            fn drop(&mut self) {
                if !self.handle_pointer.is_null() {
                    // SAFETY: the handle owns the pointer.
                    unsafe {
                        $release_function(self.handle_pointer);
                    }
                }
            }
        }
    };
}

unsafe fn release_bio(bio_pointer: *mut ssl::BIO) {
    // SAFETY: the caller's pointer.
    unsafe {
        ssl::BIO_free(bio_pointer);
    }
}

unsafe fn release_certificate_stack(stack_pointer: *mut ssl::OPENSSL_STACK) {
    // SAFETY: a stack of certificates the handle owns.
    unsafe {
        loop {
            let certificate_pointer = ssl::OPENSSL_sk_pop(stack_pointer);
            if certificate_pointer.is_null() {
                break;
            }
            ssl::X509_free(certificate_pointer.cast());
        }
        ssl::OPENSSL_sk_free(stack_pointer);
    }
}

unsafe fn release_cipher_context(context_pointer: *mut ssl::EVP_CIPHER_CTX) {
    // SAFETY: the caller's pointer.
    unsafe {
        ssl::EVP_CIPHER_CTX_reset(context_pointer);
        ssl::EVP_CIPHER_CTX_free(context_pointer);
    }
}

define_owned_handle!(
    /// A `BIO` freed with `BIO_free()`.
    OwnedBio,
    ssl::BIO,
    release_bio
);
define_owned_handle!(OwnedCertificate, ssl::X509, ssl::X509_free);
define_owned_handle!(OwnedRequest, ssl::X509_REQ, ssl::X509_REQ_free);
define_owned_handle!(OwnedKey, ssl::EVP_PKEY, ssl::EVP_PKEY_free);
define_owned_handle!(OwnedKeyContext, ssl::EVP_PKEY_CTX, ssl::EVP_PKEY_CTX_free);
define_owned_handle!(OwnedDigestContext, ssl::EVP_MD_CTX, ssl::EVP_MD_CTX_free);
define_owned_handle!(
    OwnedCipherContext,
    ssl::EVP_CIPHER_CTX,
    release_cipher_context
);
define_owned_handle!(OwnedBignum, ssl::BIGNUM, ssl::BN_free);
define_owned_handle!(OwnedStore, ssl::X509_STORE, ssl::X509_STORE_free);
define_owned_handle!(
    /// A `STACK_OF(X509)` whose certificates it frees too.
    OwnedCertificateStack,
    ssl::OPENSSL_STACK,
    release_certificate_stack
);
define_owned_handle!(OwnedConfig, ssl::CONF, ssl::NCONF_free);
define_owned_handle!(
    OwnedParameterBuilder,
    ssl::OSSL_PARAM_BLD,
    ssl::OSSL_PARAM_BLD_free
);
define_owned_handle!(OwnedParameterList, ssl::OSSL_PARAM, ssl::OSSL_PARAM_free);
define_owned_handle!(OwnedPkcs7, ssl::PKCS7, ssl::PKCS7_free);
define_owned_handle!(OwnedCms, ssl::CMS_ContentInfo, ssl::CMS_ContentInfo_free);
define_owned_handle!(OwnedPkcs12, ssl::PKCS12, ssl::PKCS12_free);
define_owned_handle!(OwnedSpki, ssl::NETSCAPE_SPKI, ssl::NETSCAPE_SPKI_free);

/// An `EVP_MD` from a lookup, released with `EVP_MD_free()` as php-src's
/// `php_openssl_release_evp_md()` does.
pub(crate) struct DigestHandle {
    digest_pointer: *const ssl::EVP_MD,
}

impl DigestHandle {
    pub(crate) fn get_pointer(&self) -> *const ssl::EVP_MD {
        self.digest_pointer
    }

    pub(crate) fn is_null(&self) -> bool {
        self.digest_pointer.is_null()
    }
}

impl Drop for DigestHandle {
    fn drop(&mut self) {
        if !self.digest_pointer.is_null() {
            // SAFETY: a fetched digest is reference counted; a built-in one
            // isn't freed.
            unsafe { ssl::EVP_MD_free(self.digest_pointer.cast_mut()) }
        }
    }
}

/// An `EVP_CIPHER` from a lookup (see [`DigestHandle`]).
pub(crate) struct CipherHandle {
    cipher_pointer: *const ssl::EVP_CIPHER,
}

impl CipherHandle {
    pub(crate) fn get_pointer(&self) -> *const ssl::EVP_CIPHER {
        self.cipher_pointer
    }

    pub(crate) fn is_null(&self) -> bool {
        self.cipher_pointer.is_null()
    }
}

impl Drop for CipherHandle {
    fn drop(&mut self) {
        if !self.cipher_pointer.is_null() {
            // SAFETY: as for digests.
            unsafe { ssl::EVP_CIPHER_free(self.cipher_pointer.cast_mut()) }
        }
    }
}

/// The data of an `OpenSSLCertificate`.
pub(crate) struct CertificatePayload {
    certificate_pointer: Cell<*mut ssl::X509>,
}

impl Drop for CertificatePayload {
    fn drop(&mut self) {
        let certificate_pointer = self.certificate_pointer.get();
        if !certificate_pointer.is_null() {
            // SAFETY: the object owns its certificate.
            unsafe { ssl::X509_free(certificate_pointer) }
        }
    }
}

impl ObjectPayload for CertificatePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some(
            "Cannot directly construct OpenSSLCertificate, use openssl_x509_read() instead"
                .to_string(),
        )
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

/// The data of an `OpenSSLCertificateSigningRequest`.
pub(crate) struct RequestPayload {
    request_pointer: Cell<*mut ssl::X509_REQ>,
}

impl Drop for RequestPayload {
    fn drop(&mut self) {
        let request_pointer = self.request_pointer.get();
        if !request_pointer.is_null() {
            // SAFETY: the object owns its request.
            unsafe { ssl::X509_REQ_free(request_pointer) }
        }
    }
}

impl ObjectPayload for RequestPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some(
            "Cannot directly construct OpenSSLCertificateSigningRequest, use openssl_csr_new() instead"
                .to_string(),
        )
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

/// The data of an `OpenSSLAsymmetricKey`.
pub(crate) struct KeyPayload {
    key_pointer: Cell<*mut ssl::EVP_PKEY>,
    is_private: Cell<bool>,
}

impl KeyPayload {
    pub(crate) fn get_key_pointer(&self) -> *mut ssl::EVP_PKEY {
        self.key_pointer.get()
    }

    pub(crate) fn is_private_key(&self) -> bool {
        self.is_private.get()
    }
}

impl Drop for KeyPayload {
    fn drop(&mut self) {
        let key_pointer = self.key_pointer.get();
        if !key_pointer.is_null() {
            // SAFETY: the object owns a reference to its key.
            unsafe { ssl::EVP_PKEY_free(key_pointer) }
        }
    }
}

impl ObjectPayload for KeyPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some(
            "Cannot directly construct OpenSSLAsymmetricKey, use openssl_pkey_new() instead"
                .to_string(),
        )
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

pub(crate) fn create_unset_certificate_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(CertificatePayload {
        certificate_pointer: Cell::new(std::ptr::null_mut()),
    })
}

pub(crate) fn create_unset_request_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(RequestPayload {
        request_pointer: Cell::new(std::ptr::null_mut()),
    })
}

pub(crate) fn create_unset_key_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(KeyPayload {
        key_pointer: Cell::new(std::ptr::null_mut()),
        is_private: Cell::new(false),
    })
}

/// An `OpenSSLCertificate` that takes ownership of the certificate.
pub(crate) fn make_certificate_object(
    native_context: &mut dyn NativeContext,
    mut certificate: OwnedCertificate,
) -> Result<PhpValue, NativeError> {
    let certificate_object = native_context.create_bare_object("OpenSSLCertificate")?;
    certificate_object.set_native_payload(Rc::new(CertificatePayload {
        certificate_pointer: Cell::new(certificate.take_pointer()),
    }));
    Ok(PhpValue::Object(certificate_object))
}

/// An `OpenSSLCertificateSigningRequest` that owns the request.
pub(crate) fn make_request_object(
    native_context: &mut dyn NativeContext,
    mut request: OwnedRequest,
) -> Result<PhpValue, NativeError> {
    let request_object = native_context.create_bare_object("OpenSSLCertificateSigningRequest")?;
    request_object.set_native_payload(Rc::new(RequestPayload {
        request_pointer: Cell::new(request.take_pointer()),
    }));
    Ok(PhpValue::Object(request_object))
}

/// php-src's `php_openssl_pkey_object_init()`.
pub(crate) fn make_key_object(
    native_context: &mut dyn NativeContext,
    mut key: OwnedKey,
    is_private: bool,
) -> Result<PhpValue, NativeError> {
    let key_object = native_context.create_bare_object("OpenSSLAsymmetricKey")?;
    key_object.set_native_payload(Rc::new(KeyPayload {
        key_pointer: Cell::new(key.take_pointer()),
        is_private: Cell::new(is_private),
    }));
    Ok(PhpValue::Object(key_object))
}

/// The certificate of an `OpenSSLCertificate` value.
pub(crate) fn find_certificate_pointer(php_value: &PhpValue) -> Option<*mut ssl::X509> {
    let PhpValue::Object(certificate_object) = php_value.resolve_reference() else {
        return None;
    };
    let object_payload = certificate_object.get_native_payload()?;
    let certificate_payload = object_payload
        .as_any()
        .downcast_ref::<CertificatePayload>()?;
    Some(certificate_payload.certificate_pointer.get())
}

/// The request of an `OpenSSLCertificateSigningRequest` value.
pub(crate) fn find_request_pointer(php_value: &PhpValue) -> Option<*mut ssl::X509_REQ> {
    let PhpValue::Object(request_object) = php_value.resolve_reference() else {
        return None;
    };
    let object_payload = request_object.get_native_payload()?;
    let request_payload = object_payload.as_any().downcast_ref::<RequestPayload>()?;
    Some(request_payload.request_pointer.get())
}

/// The key data of an `OpenSSLAsymmetricKey` value.
pub(crate) fn find_key_payload(php_value: &PhpValue) -> Option<Rc<dyn ObjectPayload>> {
    let PhpValue::Object(key_object) = php_value.resolve_reference() else {
        return None;
    };
    let object_payload = key_object.get_native_payload()?;
    object_payload.as_any().downcast_ref::<KeyPayload>()?;
    Some(object_payload)
}

/// The `(key pointer, is private)` of an `OpenSSLAsymmetricKey` value.
pub(crate) fn read_key_object(php_value: &PhpValue) -> Option<(*mut ssl::EVP_PKEY, bool)> {
    let object_payload = find_key_payload(php_value)?;
    let key_payload = object_payload.as_any().downcast_ref::<KeyPayload>()?;
    Some((key_payload.get_key_pointer(), key_payload.is_private_key()))
}

/// A C string of the bytes up to the first NUL, as C code sees a PHP
/// string.
pub(crate) fn make_c_text(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

/// The bytes of a C string OpenSSL returned; empty for null.
pub(crate) fn read_c_text(text_pointer: *const c_char) -> Vec<u8> {
    if text_pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: OpenSSL returns NUL-terminated strings; they are copied.
    unsafe { std::ffi::CStr::from_ptr(text_pointer) }
        .to_bytes()
        .to_vec()
}

/// Takes a C string OpenSSL allocated: its bytes, freed after.
pub(crate) fn take_openssl_text(text_pointer: *mut c_char) -> Option<Vec<u8>> {
    if text_pointer.is_null() {
        return None;
    }
    let text_bytes = read_c_text(text_pointer);
    // SAFETY: OpenSSL allocated it.
    unsafe { ssl::OPENSSL_free(text_pointer.cast()) }
    Some(text_bytes)
}

/// A new memory BIO.
pub(crate) fn create_memory_bio() -> OwnedBio {
    // SAFETY: plain OpenSSL calls.
    OwnedBio::create_from(unsafe { ssl::BIO_new(ssl::BIO_s_mem()) })
}

/// What a memory BIO holds (`BIO_get_mem_data()`).
pub(crate) fn read_bio_bytes(bio_pointer: *mut ssl::BIO) -> Vec<u8> {
    if bio_pointer.is_null() {
        return Vec::new();
    }
    let mut data_pointer: *mut c_char = std::ptr::null_mut();
    // SAFETY: BIO_CTRL_INFO on a memory BIO sets the data pointer and
    // returns the length.
    let data_length = unsafe {
        ssl::BIO_ctrl(
            bio_pointer,
            ssl::BIO_CTRL_INFO,
            0,
            (&raw mut data_pointer).cast(),
        )
    };
    if data_pointer.is_null() || data_length <= 0 {
        return Vec::new();
    }
    // SAFETY: the BIO holds data_length bytes there.
    unsafe { std::slice::from_raw_parts(data_pointer.cast::<u8>(), data_length as usize) }.to_vec()
}

/// A read-only memory BIO over its own copy of the bytes, which
/// `BIO_reset()` rewinds, as it does a file BIO.
pub(crate) struct InputBio {
    bio_handle: OwnedBio,
    _data_bytes: Box<[u8]>,
}

impl InputBio {
    pub(crate) fn create_from_bytes(data_bytes: &[u8]) -> Option<Self> {
        let data_bytes: Box<[u8]> = data_bytes.into();
        let data_length = c_int::try_from(data_bytes.len()).ok()?;
        // SAFETY: the bytes live as long as the BIO (both in self).
        let bio_pointer = unsafe { ssl::BIO_new_mem_buf(data_bytes.as_ptr().cast(), data_length) };
        if bio_pointer.is_null() {
            return None;
        }
        Some(Self {
            bio_handle: OwnedBio::create_from(bio_pointer),
            _data_bytes: data_bytes,
        })
    }

    pub(crate) fn get_pointer(&self) -> *mut ssl::BIO {
        self.bio_handle.get_pointer()
    }
}

/// Fails the way `BIO_new_file()` would on this path, so OpenSSL's error
/// queue gets what php-src's has; returns the BIO when it unexpectedly
/// opens.
fn open_file_bio(file_path: &[u8], open_mode: &std::ffi::CStr) -> OwnedBio {
    let path_text = make_c_text(file_path);
    // SAFETY: plain OpenSSL call.
    OwnedBio::create_from(unsafe { ssl::BIO_new_file(path_text.as_ptr(), open_mode.as_ptr()) })
}

/// php-src's `BIO_new_file(path, "r")`, the file read through nphp's
/// file access: `None` (with OpenSSL's errors queued) when it can't be
/// read.
pub(crate) fn open_input_file(
    native_context: &dyn NativeContext,
    file_path: &[u8],
) -> Option<InputBio> {
    use std::os::unix::ffi::OsStrExt;
    let file_access = native_context.get_file_access();
    match file_access.read_file_bytes(Path::new(std::ffi::OsStr::from_bytes(file_path))) {
        Ok(file_bytes) if !file_path.is_empty() => InputBio::create_from_bytes(&file_bytes),
        _ => {
            let bio_handle = open_file_bio(file_path, c"r");
            if bio_handle.is_null() {
                return None;
            }
            // The file opened after all: read it through the BIO.
            let file_bytes = read_whole_bio(bio_handle.get_pointer());
            InputBio::create_from_bytes(&file_bytes)
        }
    }
}

fn read_whole_bio(bio_pointer: *mut ssl::BIO) -> Vec<u8> {
    let mut file_bytes = Vec::new();
    let mut read_buffer = [0u8; 8192];
    loop {
        // SAFETY: reads into the buffer.
        let read_count = unsafe {
            ssl::BIO_read(
                bio_pointer,
                read_buffer.as_mut_ptr().cast(),
                read_buffer.len() as c_int,
            )
        };
        if read_count <= 0 {
            break;
        }
        file_bytes.extend_from_slice(&read_buffer[..read_count as usize]);
    }
    file_bytes
}

/// php-src's `BIO_new_file(path, "w")`: the file is created (emptied) at
/// once, written into memory, and the bytes go to the file when this is
/// dropped, through nphp's file access.
pub(crate) struct OutputFile {
    bio_handle: OwnedBio,
    file_path: Vec<u8>,
    file_access: Rc<dyn FileAccess>,
}

impl OutputFile {
    pub(crate) fn get_pointer(&self) -> *mut ssl::BIO {
        self.bio_handle.get_pointer()
    }
}

impl Drop for OutputFile {
    fn drop(&mut self) {
        use std::os::unix::ffi::OsStrExt;
        let file_bytes = read_bio_bytes(self.bio_handle.get_pointer());
        let _ = self.file_access.write_file_bytes(
            Path::new(std::ffi::OsStr::from_bytes(&self.file_path)),
            &file_bytes,
            FileWriteMode::ReplaceContent,
        );
    }
}

/// Opens a file for writing (see [`OutputFile`]): `None` (with OpenSSL's
/// errors queued) when it can't be created.
pub(crate) fn open_output_file(
    native_context: &dyn NativeContext,
    file_path: &[u8],
) -> Option<OutputFile> {
    use std::os::unix::ffi::OsStrExt;
    let file_access = native_context.get_file_access();
    let is_created = !file_path.is_empty()
        && file_access
            .write_file_bytes(
                Path::new(std::ffi::OsStr::from_bytes(file_path)),
                b"",
                FileWriteMode::ReplaceContent,
            )
            .is_ok();
    if !is_created {
        let bio_handle = open_file_bio(file_path, c"w");
        if bio_handle.is_null() {
            return None;
        }
    }
    Some(OutputFile {
        bio_handle: create_memory_bio(),
        file_path: file_path.to_vec(),
        file_access,
    })
}

/// The name of the called function's parameter `argument_number` (from 1),
/// for messages.
pub(crate) fn find_parameter_name(
    native_context: &mut dyn NativeContext,
    argument_number: u32,
) -> String {
    let function_name = native_context.get_function_name();
    let function_target = FunctionTarget::NamedFunction(PhpString::from(function_name.as_str()));
    native_context
        .get_engine_inspector()
        .describe_function(&function_target)
        .and_then(|function_description| {
            function_description
                .parameter_items
                .get((argument_number as usize).wrapping_sub(1))
                .map(|parameter_item| parameter_item.parameter_name.convert_to_lossy_text())
        })
        .unwrap_or_default()
}

/// php-src's `zend_argument_value_error()`: "f(): Argument #N ($name) ...".
pub(crate) fn create_value_error(
    native_context: &mut dyn NativeContext,
    argument_number: u32,
    error_text: &str,
) -> NativeError {
    let parameter_name = find_parameter_name(native_context, argument_number);
    native_context.create_argument_error(
        "ValueError",
        argument_number as usize,
        &parameter_name,
        error_text,
    )
}

/// php-src's `PHP_OPENSSL_CHECK_SIZE_T_TO_INT()`: a length must fit in an
/// `int`.
pub(crate) fn check_int_length(
    native_context: &mut dyn NativeContext,
    byte_length: usize,
    value_name: &str,
    argument_number: u32,
) -> Result<(), NativeError> {
    if byte_length > c_int::MAX as usize {
        return Err(create_value_error(
            native_context,
            argument_number,
            &format!("{value_name} is too long"),
        ));
    }
    Ok(())
}

/// php-src's `php_openssl_check_path_ex()`: the path made absolute (the
/// `file://` prefix removed when `contains_file_protocol`), `Ok(None)`
/// after a warning, a `ValueError` for a NUL byte. An empty path stays
/// empty (opening it fails later).
pub(crate) fn check_file_path(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    argument_number: u32,
    contains_file_protocol: bool,
    is_from_array: bool,
    option_name: Option<&str>,
) -> Result<Option<Vec<u8>>, NativeError> {
    if path_bytes.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let file_path = if contains_file_protocol {
        if path_bytes.len() <= 7 {
            return Ok(None);
        }
        &path_bytes[7..]
    } else {
        path_bytes
    };
    let (error_text, is_value_error) = if file_path.contains(&0) {
        ("must not contain any null bytes", true)
    } else {
        let file_access = native_context.get_file_access();
        match nphp_ext_api::virtual_path::expand_file_path(file_access.as_ref(), file_path) {
            Some(expanded_path) => return Ok(Some(expanded_path)),
            None => ("must be a valid file path", false),
        }
    };
    if argument_number == 0 {
        let option_title = option_name.unwrap_or("unknown");
        let option_label = if is_from_array {
            "array item"
        } else {
            "option"
        };
        native_context.report_warning(&format!(
            "Path for {option_title} {option_label} {error_text}"
        ));
        return Ok(None);
    }
    let message_text = match (is_from_array, option_name) {
        (true, Some(option_name)) => format!("option {option_name} array item {error_text}"),
        (true, None) => format!("array item {error_text}"),
        (false, Some(option_name)) => format!("option {option_name} {error_text}"),
        (false, None) => error_text.to_string(),
    };
    if is_value_error {
        // php-src throws and returns failure to a caller that goes on.
        let value_error = create_value_error(native_context, argument_number, &message_text);
        keep_pending_error(native_context, value_error);
        return Ok(None);
    }
    // php_verror() with the parameter's name as the origin.
    let parameter_name = find_parameter_name(native_context, argument_number);
    let function_name = native_context.get_function_name();
    native_context.report_diagnostic(
        nphp_ext_api::DiagnosticLevel::Warning,
        format!("{function_name}({parameter_name}): {message_text}"),
    );
    Ok(None)
}

/// php-src's `php_openssl_bio_new_file()` for reading.
pub(crate) fn open_checked_input_file(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    argument_number: u32,
) -> Result<Option<InputBio>, NativeError> {
    let Some(file_path) = check_file_path(
        native_context,
        path_bytes,
        argument_number,
        false,
        false,
        None,
    )?
    else {
        return Ok(None);
    };
    let input_bio = open_input_file(native_context, &file_path);
    if input_bio.is_none() {
        store_errors();
    }
    Ok(input_bio)
}

/// php-src's `php_openssl_bio_new_file()` for writing.
pub(crate) fn open_checked_output_file(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    argument_number: u32,
) -> Result<Option<OutputFile>, NativeError> {
    let Some(file_path) = check_file_path(
        native_context,
        path_bytes,
        argument_number,
        false,
        false,
        None,
    )?
    else {
        return Ok(None);
    };
    let output_file = open_output_file(native_context, &file_path);
    if output_file.is_none() {
        store_errors();
    }
    Ok(output_file)
}

/// php-src's `php_openssl_get_evp_md_by_name()`.
pub(crate) fn find_digest_by_name(
    native_context: &dyn NativeContext,
    digest_name: &[u8],
) -> DigestHandle {
    let name_text = make_c_text(digest_name);
    // SAFETY: plain OpenSSL calls.
    let digest_pointer = unsafe {
        let named_pointer = ssl::OBJ_NAME_get(name_text.as_ptr(), ssl::OBJ_NAME_TYPE_MD_METH);
        if named_pointer.is_null() {
            ssl::EVP_MD_fetch(
                get_library_context(native_context),
                name_text.as_ptr(),
                std::ptr::null(),
            )
            .cast_const()
        } else {
            named_pointer.cast::<ssl::EVP_MD>()
        }
    };
    DigestHandle { digest_pointer }
}

/// php-src's `php_openssl_get_evp_md_from_algo()`: an `OPENSSL_ALGO_*`
/// constant's digest.
pub(crate) fn find_digest_by_algorithm(
    native_context: &dyn NativeContext,
    algorithm_number: i64,
) -> DigestHandle {
    let digest_name: &[u8] = match algorithm_number {
        1 => b"SHA1",
        2 => b"MD5",
        3 => b"MD4",
        6 => b"SHA224",
        7 => b"SHA256",
        8 => b"SHA384",
        9 => b"SHA512",
        10 => b"RIPEMD160",
        _ => {
            return DigestHandle {
                digest_pointer: std::ptr::null(),
            };
        }
    };
    find_digest_by_name(native_context, digest_name)
}

/// php-src's `php_openssl_get_evp_cipher_by_name()`.
pub(crate) fn find_cipher_by_name(
    native_context: &dyn NativeContext,
    cipher_name: &[u8],
) -> CipherHandle {
    let name_text = make_c_text(cipher_name);
    // SAFETY: plain OpenSSL calls.
    let cipher_pointer = unsafe {
        let named_pointer = ssl::OBJ_NAME_get(name_text.as_ptr(), ssl::OBJ_NAME_TYPE_CIPHER_METH);
        if named_pointer.is_null() {
            ssl::EVP_CIPHER_fetch(
                get_library_context(native_context),
                name_text.as_ptr(),
                std::ptr::null(),
            )
            .cast_const()
        } else {
            named_pointer.cast::<ssl::EVP_CIPHER>()
        }
    };
    CipherHandle { cipher_pointer }
}

/// php-src's `php_openssl_get_evp_cipher_from_algo()`: an
/// `OPENSSL_CIPHER_*` constant's cipher.
pub(crate) fn find_cipher_by_algorithm(
    native_context: &dyn NativeContext,
    algorithm_number: i64,
) -> CipherHandle {
    let cipher_name: &[u8] = match algorithm_number {
        0 => b"RC2-40-CBC",
        1 => b"RC2-CBC",
        2 => b"RC2-64-CBC",
        3 => b"DES-CBC",
        4 => b"DES-EDE3-CBC",
        5 => b"AES-128-CBC",
        6 => b"AES-192-CBC",
        7 => b"AES-256-CBC",
        _ => {
            return CipherHandle {
                cipher_pointer: std::ptr::null(),
            };
        }
    };
    find_cipher_by_name(native_context, cipher_name)
}

/// A certificate read for a function: borrowed from an
/// `OpenSSLCertificate`, or read from a string and owned.
pub(crate) struct CertificateHolder {
    certificate_pointer: *mut ssl::X509,
    is_owned: bool,
}

impl CertificateHolder {
    pub(crate) fn get_pointer(&self) -> *mut ssl::X509 {
        self.certificate_pointer
    }

    /// An owned copy (`X509_dup()` of a borrowed one), `None` when that
    /// fails.
    pub(crate) fn take_owned(mut self) -> Option<OwnedCertificate> {
        if self.is_owned {
            self.is_owned = false;
            return Some(OwnedCertificate::create_from(self.certificate_pointer));
        }
        // SAFETY: the object's certificate stays valid.
        let copy_pointer = unsafe { ssl::X509_dup(self.certificate_pointer) };
        (!copy_pointer.is_null()).then(|| OwnedCertificate::create_from(copy_pointer))
    }
}

impl Drop for CertificateHolder {
    fn drop(&mut self) {
        if self.is_owned && !self.certificate_pointer.is_null() {
            // SAFETY: read for this call.
            unsafe { ssl::X509_free(self.certificate_pointer) }
        }
    }
}

/// php-src's `php_openssl_x509_from_str()`: a certificate from PEM or DER
/// text, or from a `file://` path.
pub(crate) fn read_certificate_text(
    native_context: &mut dyn NativeContext,
    certificate_text: &[u8],
    argument_number: u32,
    is_from_array: bool,
    option_name: Option<&str>,
) -> Result<Option<CertificateHolder>, NativeError> {
    let library_context = get_library_context(native_context);
    let certificate_pointer =
        if certificate_text.len() > 7 && certificate_text.starts_with(b"file://") {
            let Some(file_path) = check_file_path(
                native_context,
                certificate_text,
                argument_number,
                true,
                is_from_array,
                option_name,
            )?
            else {
                return Ok(None);
            };
            let Some(input_bio) = open_input_file(native_context, &file_path) else {
                store_errors();
                return Ok(None);
            };
            // SAFETY: plain OpenSSL calls on the BIO.
            unsafe {
                let mut certificate_pointer = ssl::X509_new_ex(library_context, std::ptr::null());
                if !certificate_pointer.is_null()
                    && ssl::PEM_read_bio_X509(
                        input_bio.get_pointer(),
                        &raw mut certificate_pointer,
                        None,
                        std::ptr::null_mut(),
                    )
                    .is_null()
                {
                    ssl::X509_free(certificate_pointer);
                    certificate_pointer = std::ptr::null_mut();
                }
                certificate_pointer
            }
        } else {
            let Some(input_bio) = InputBio::create_from_bytes(certificate_text) else {
                store_errors();
                return Ok(None);
            };
            read_pem_or_der_certificate(library_context, input_bio.get_pointer())
        };
    if certificate_pointer.is_null() {
        store_errors();
        return Ok(None);
    }
    Ok(Some(CertificateHolder {
        certificate_pointer,
        is_owned: true,
    }))
}

/// php-src's `php_openssl_pem_read_asn1_bio_x509()`.
fn read_pem_or_der_certificate(
    library_context: *mut ssl::OSSL_LIB_CTX,
    bio_pointer: *mut ssl::BIO,
) -> *mut ssl::X509 {
    unsafe extern "C" fn read_der_certificate(
        certificate_slot: *mut *mut c_void,
        input_pointer: *mut *const u8,
        input_length: std::ffi::c_long,
    ) -> *mut c_void {
        // SAFETY: OpenSSL passes d2i_X509's own arguments.
        unsafe { ssl::d2i_X509(certificate_slot.cast(), input_pointer, input_length).cast() }
    }
    // SAFETY: plain OpenSSL calls.
    unsafe {
        let mut certificate_pointer = ssl::X509_new_ex(library_context, std::ptr::null());
        if certificate_pointer.is_null() {
            return std::ptr::null_mut();
        }
        if ssl::PEM_ASN1_read_bio(
            read_der_certificate,
            c"CERTIFICATE".as_ptr(),
            bio_pointer,
            (&raw mut certificate_pointer).cast(),
            None,
            std::ptr::null_mut(),
        )
        .is_null()
        {
            ssl::X509_free(certificate_pointer);
            return std::ptr::null_mut();
        }
        certificate_pointer
    }
}

/// php-src's `php_openssl_x509_from_param()` (`OpenSSLCertificate|string`).
pub(crate) fn read_certificate_argument(
    native_context: &mut dyn NativeContext,
    certificate_value: &PhpValue,
    argument_number: u32,
) -> Result<Option<CertificateHolder>, NativeError> {
    if let Some(certificate_pointer) = find_certificate_pointer(certificate_value) {
        return Ok(Some(CertificateHolder {
            certificate_pointer,
            is_owned: false,
        }));
    }
    match certificate_value.resolve_reference() {
        PhpValue::String(certificate_text) => read_certificate_text(
            native_context,
            certificate_text.get_byte_slice(),
            argument_number,
            false,
            None,
        ),
        _ => Ok(None),
    }
}

/// php-src's `php_openssl_x509_from_zval()`: an object, or any value as
/// a string.
pub(crate) fn read_certificate_value(
    native_context: &mut dyn NativeContext,
    certificate_value: &PhpValue,
    argument_number: u32,
    is_from_array: bool,
    option_name: Option<&str>,
) -> Result<Option<CertificateHolder>, NativeError> {
    if let Some(certificate_pointer) = find_certificate_pointer(certificate_value) {
        return Ok(Some(CertificateHolder {
            certificate_pointer,
            is_owned: false,
        }));
    }
    let certificate_text =
        match native_context.convert_to_string(&certificate_value.resolve_reference()) {
            Ok(converted_text) => converted_text,
            Err(native_error) => {
                keep_pending_error(native_context, native_error);
                return Ok(None);
            }
        };
    read_certificate_text(
        native_context,
        certificate_text.get_byte_slice(),
        argument_number,
        is_from_array,
        option_name,
    )
}

/// A request read for a function (see [`CertificateHolder`]).
pub(crate) struct RequestHolder {
    request_pointer: *mut ssl::X509_REQ,
    is_owned: bool,
}

impl RequestHolder {
    pub(crate) fn get_pointer(&self) -> *mut ssl::X509_REQ {
        self.request_pointer
    }
}

impl Drop for RequestHolder {
    fn drop(&mut self) {
        if self.is_owned && !self.request_pointer.is_null() {
            // SAFETY: read for this call.
            unsafe { ssl::X509_REQ_free(self.request_pointer) }
        }
    }
}

/// php-src's `php_openssl_csr_from_param()`.
pub(crate) fn read_request_argument(
    native_context: &mut dyn NativeContext,
    request_value: &PhpValue,
    argument_number: u32,
) -> Result<Option<RequestHolder>, NativeError> {
    if let Some(request_pointer) = find_request_pointer(request_value) {
        return Ok(Some(RequestHolder {
            request_pointer,
            is_owned: false,
        }));
    }
    let PhpValue::String(request_text) = request_value.resolve_reference() else {
        return Ok(None);
    };
    let request_bytes = request_text.get_byte_slice();
    let library_context = get_library_context(native_context);
    let input_bio = if request_bytes.len() > 7 && request_bytes.starts_with(b"file://") {
        let Some(file_path) = check_file_path(
            native_context,
            request_bytes,
            argument_number,
            true,
            false,
            None,
        )?
        else {
            return Ok(None);
        };
        open_input_file(native_context, &file_path)
    } else {
        InputBio::create_from_bytes(request_bytes)
    };
    let Some(input_bio) = input_bio else {
        store_errors();
        return Ok(None);
    };
    // SAFETY: plain OpenSSL calls.
    let request_pointer = unsafe {
        let mut request_pointer = ssl::X509_REQ_new_ex(library_context, std::ptr::null());
        if !request_pointer.is_null()
            && ssl::PEM_read_bio_X509_REQ(
                input_bio.get_pointer(),
                &raw mut request_pointer,
                None,
                std::ptr::null_mut(),
            )
            .is_null()
        {
            ssl::X509_REQ_free(request_pointer);
            request_pointer = std::ptr::null_mut();
        }
        request_pointer
    };
    if request_pointer.is_null() {
        store_errors();
        return Ok(None);
    }
    Ok(Some(RequestHolder {
        request_pointer,
        is_owned: true,
    }))
}

/// The passphrase `php_openssl_pem_password_cb()` gives OpenSSL.
struct PemPassword {
    password_bytes: Vec<u8>,
}

unsafe extern "C" fn give_pem_password(
    password_buffer: *mut c_char,
    buffer_size: c_int,
    _is_writing: c_int,
    callback_data: *mut c_void,
) -> c_int {
    if callback_data.is_null() {
        return -1;
    }
    // SAFETY: the data is the PemPassword passed with the call.
    let pem_password = unsafe { &*callback_data.cast::<PemPassword>() };
    let copy_length = pem_password
        .password_bytes
        .len()
        .min(buffer_size.max(0) as usize);
    // SAFETY: the buffer holds buffer_size bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            pem_password.password_bytes.as_ptr(),
            password_buffer.cast::<u8>(),
            copy_length,
        );
    }
    copy_length as c_int
}

/// php-src's `php_openssl_pem_read_bio_private_key()`.
pub(crate) fn read_private_key_bio(
    library_context: *mut ssl::OSSL_LIB_CTX,
    bio_pointer: *mut ssl::BIO,
    passphrase_bytes: Option<&[u8]>,
) -> *mut ssl::EVP_PKEY {
    match passphrase_bytes {
        None => {
            // SAFETY: plain OpenSSL call.
            unsafe {
                ssl::PEM_read_bio_PrivateKey_ex(
                    bio_pointer,
                    std::ptr::null_mut(),
                    None,
                    std::ptr::null_mut(),
                    library_context,
                    std::ptr::null(),
                )
            }
        }
        Some(passphrase_bytes) => {
            let mut pem_password = PemPassword {
                password_bytes: passphrase_bytes.to_vec(),
            };
            // SAFETY: the password lives through the call.
            unsafe {
                ssl::PEM_read_bio_PrivateKey_ex(
                    bio_pointer,
                    std::ptr::null_mut(),
                    Some(give_pem_password),
                    (&raw mut pem_password).cast(),
                    library_context,
                    std::ptr::null(),
                )
            }
        }
    }
}

/// php-src's `php_openssl_pem_read_bio_public_key()`.
pub(crate) fn read_public_key_bio(
    library_context: *mut ssl::OSSL_LIB_CTX,
    bio_pointer: *mut ssl::BIO,
) -> *mut ssl::EVP_PKEY {
    // SAFETY: plain OpenSSL call.
    unsafe {
        ssl::PEM_read_bio_PUBKEY_ex(
            bio_pointer,
            std::ptr::null_mut(),
            None,
            std::ptr::null_mut(),
            library_context,
            std::ptr::null(),
        )
    }
}

/// php-src's `php_openssl_pkey_from_zval()`: a key (a new reference)
/// from an `OpenSSLAsymmetricKey`, an `OpenSSLCertificate`, PEM text, a
/// `file://` path, or `[key, passphrase]`. `Ok(None)` when it can't be
/// had (after a warning where php-src gives one).
pub(crate) fn read_key_value(
    native_context: &mut dyn NativeContext,
    key_value: &PhpValue,
    is_public: bool,
    passphrase_bytes: Option<&[u8]>,
    argument_number: u32,
) -> Result<Option<OwnedKey>, NativeError> {
    let mut key_value = key_value.resolve_reference();
    let mut passphrase_bytes = passphrase_bytes.map(<[u8]>::to_vec);
    if let PhpValue::Array(key_array) = &key_value {
        let Some(phrase_value) = key_array.get_value(&ArrayKey::Int(1)) else {
            keep_pending_error(
                native_context,
                NativeError::create_value_error(
                    "Key array must be of the form array(0 => key, 1 => phrase)",
                ),
            );
            return Ok(None);
        };
        let phrase_text = match native_context.convert_to_string(&phrase_value.resolve_reference())
        {
            Ok(converted_text) => converted_text,
            Err(native_error) => {
                keep_pending_error(native_context, native_error);
                return Ok(None);
            }
        };
        passphrase_bytes = Some(phrase_text.get_byte_slice().to_vec());
        let Some(inner_value) = key_array.get_value(&ArrayKey::Int(0)) else {
            keep_pending_error(
                native_context,
                NativeError::create_value_error(
                    "Key array must be of the form array(0 => key, 1 => phrase)",
                ),
            );
            return Ok(None);
        };
        key_value = inner_value.resolve_reference();
    }
    if let Some((key_pointer, is_private)) = read_key_object(&key_value) {
        if !is_public && !is_private {
            native_context.report_warning("Supplied key param is a public key");
            return Ok(None);
        }
        if is_public && is_private {
            native_context.report_warning("Don't know how to get public key from this private key");
            return Ok(None);
        }
        // SAFETY: the object's key stays valid; the caller gets a reference.
        unsafe { ssl::EVP_PKEY_up_ref(key_pointer) };
        return Ok(Some(OwnedKey::create_from(key_pointer)));
    }
    let library_context = get_library_context(native_context);
    let mut key_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
    let mut certificate_holder: Option<CertificateHolder> = None;
    if let Some(certificate_pointer) = find_certificate_pointer(&key_value) {
        certificate_holder = Some(CertificateHolder {
            certificate_pointer,
            is_owned: false,
        });
    } else {
        if !matches!(key_value, PhpValue::String(_) | PhpValue::Object(_)) {
            return Ok(None);
        }
        let key_text = match native_context.convert_to_string(&key_value) {
            Ok(converted_text) => converted_text,
            Err(native_error) => {
                keep_pending_error(native_context, native_error);
                return Ok(None);
            }
        };
        let key_bytes = key_text.get_byte_slice();
        let mut file_path: Option<Vec<u8>> = None;
        if key_bytes.len() > 7 && key_bytes.starts_with(b"file://") {
            let Some(checked_path) = check_file_path(
                native_context,
                key_bytes,
                argument_number,
                true,
                false,
                None,
            )?
            else {
                return Ok(None);
            };
            file_path = Some(checked_path);
        }
        if is_public {
            set_error_mark();
            certificate_holder =
                read_certificate_text(native_context, key_bytes, argument_number, false, None)?;
            if certificate_holder.is_none() {
                restore_error_mark();
                let input_bio = match &file_path {
                    Some(file_path) => open_input_file(native_context, file_path),
                    None => InputBio::create_from_bytes(key_bytes),
                };
                let Some(input_bio) = input_bio else {
                    store_errors();
                    return Ok(None);
                };
                key_pointer = read_public_key_bio(library_context, input_bio.get_pointer());
            }
        } else {
            let input_bio = match &file_path {
                Some(file_path) => open_input_file(native_context, file_path),
                None => InputBio::create_from_bytes(key_bytes),
            };
            let Some(input_bio) = input_bio else {
                return Ok(None);
            };
            key_pointer = read_private_key_bio(
                library_context,
                input_bio.get_pointer(),
                passphrase_bytes.as_deref(),
            );
        }
    }
    if key_pointer.is_null() {
        store_errors();
        if is_public && let Some(certificate_holder) = &certificate_holder {
            // SAFETY: the certificate is valid for the call.
            key_pointer = unsafe { ssl::X509_get_pubkey(certificate_holder.get_pointer()) };
            if key_pointer.is_null() {
                store_errors();
            }
        }
    }
    Ok((!key_pointer.is_null()).then(|| OwnedKey::create_from(key_pointer)))
}

/// php-src's `php_openssl_add_assoc_name_entry()`: the entries of an
/// X.509 name, by short or long name, a repeated one as a list.
pub(crate) fn collect_name_entries(
    name_pointer: *const ssl::X509_NAME,
    use_short_names: bool,
) -> PhpArray {
    let mut name_array = PhpArray::create_empty();
    // SAFETY: plain OpenSSL calls on a valid name.
    unsafe {
        for entry_index in 0..ssl::X509_NAME_entry_count(name_pointer) {
            let name_entry = ssl::X509_NAME_get_entry(name_pointer, entry_index);
            let entry_object = ssl::X509_NAME_ENTRY_get_object(name_entry);
            let entry_nid = ssl::OBJ_obj2nid(entry_object);
            let entry_name = read_c_text(if use_short_names {
                ssl::OBJ_nid2sn(entry_nid)
            } else {
                ssl::OBJ_nid2ln(entry_nid)
            });
            let entry_data = ssl::X509_NAME_ENTRY_get_data(name_entry);
            let entry_bytes: Option<Vec<u8>> =
                if ssl::ASN1_STRING_type(entry_data) != ssl::V_ASN1_UTF8STRING {
                    let mut utf8_pointer: *mut u8 = std::ptr::null_mut();
                    let utf8_length = ssl::ASN1_STRING_to_UTF8(&raw mut utf8_pointer, entry_data);
                    let converted_bytes = (utf8_length >= 0).then(|| {
                        if utf8_pointer.is_null() {
                            Vec::new()
                        } else {
                            std::slice::from_raw_parts(utf8_pointer, utf8_length as usize).to_vec()
                        }
                    });
                    if !utf8_pointer.is_null() {
                        ssl::OPENSSL_free(utf8_pointer.cast());
                    }
                    converted_bytes
                } else {
                    Some(read_asn1_string(entry_data))
                };
            let Some(entry_bytes) = entry_bytes else {
                store_errors();
                continue;
            };
            let entry_key = ArrayKey::create_from_string(PhpString::from(entry_name));
            let entry_value = PhpValue::String(PhpString::from(entry_bytes));
            match name_array.get_value(&entry_key).cloned() {
                Some(PhpValue::Array(mut entry_list)) => {
                    let _ = entry_list.push_value(entry_value);
                    name_array.set_value(entry_key, PhpValue::Array(entry_list));
                }
                Some(PhpValue::String(first_text)) => {
                    let entry_list =
                        PhpArray::create_list(vec![PhpValue::String(first_text), entry_value]);
                    name_array.set_value(entry_key, PhpValue::Array(entry_list));
                }
                Some(_) => {}
                None => name_array.set_value(entry_key, entry_value),
            }
        }
    }
    name_array
}

/// The bytes of an ASN.1 string.
pub(crate) fn read_asn1_string(asn1_string: *const ssl::ASN1_STRING) -> Vec<u8> {
    if asn1_string.is_null() {
        return Vec::new();
    }
    // SAFETY: plain OpenSSL calls on a valid string.
    unsafe {
        let data_pointer = ssl::ASN1_STRING_get0_data(asn1_string);
        let data_length = ssl::ASN1_STRING_length(asn1_string);
        if data_pointer.is_null() || data_length <= 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(data_pointer, data_length as usize).to_vec()
    }
}

/// Lower-case hex, as php-src's `make_digest_ex()`.
pub(crate) fn encode_lower_hex(data_bytes: &[u8]) -> Vec<u8> {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut hex_bytes = Vec::with_capacity(data_bytes.len() * 2);
    for data_byte in data_bytes {
        hex_bytes.push(HEX_DIGITS[usize::from(data_byte >> 4)]);
        hex_bytes.push(HEX_DIGITS[usize::from(data_byte & 0x0F)]);
    }
    hex_bytes
}

/// A string value.
pub(crate) fn make_bytes_value(data_bytes: impl Into<Vec<u8>>) -> PhpValue {
    PhpValue::String(PhpString::from(data_bytes.into()))
}

/// Sets a string key of an array, numeric strings becoming int keys, as
/// php-src's `add_assoc_*()`.
pub(crate) fn set_named_value(target_array: &mut PhpArray, key_name: &[u8], new_value: PhpValue) {
    target_array.set_value(
        ArrayKey::create_from_string(PhpString::from(key_name)),
        new_value,
    );
}

/// A string key's value of an options array.
pub(crate) fn find_named_value(options_array: &PhpArray, key_name: &str) -> Option<PhpValue> {
    options_array
        .get_value(&ArrayKey::from(key_name))
        .map(PhpValue::resolve_reference)
}

/// php-src's `Z_PARAM_PATH`: a string parameter (index from 0) with no
/// NUL byte, else a `ValueError`.
pub(crate) fn read_path_parameter(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Vec<u8>, NativeError> {
    let path_text = native_context.read_string_argument(parameter_index);
    check_path_bytes(native_context, path_text.get_byte_slice(), parameter_index)?;
    Ok(path_text.get_byte_slice().to_vec())
}

/// php-src's `Z_PARAM_PATH_OR_NULL` (`p!`).
pub(crate) fn read_optional_path_parameter(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Option<Vec<u8>>, NativeError> {
    let Some(path_text) = native_context.read_optional_string_argument(parameter_index) else {
        return Ok(None);
    };
    check_path_bytes(native_context, path_text.get_byte_slice(), parameter_index)?;
    Ok(Some(path_text.get_byte_slice().to_vec()))
}

fn check_path_bytes(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    parameter_index: usize,
) -> Result<(), NativeError> {
    if path_bytes.contains(&0) {
        return Err(create_value_error(
            native_context,
            parameter_index as u32 + 1,
            "must not contain any null bytes",
        ));
    }
    Ok(())
}

/// The bytes of a string parameter (index from 0).
pub(crate) fn read_bytes_parameter(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> Vec<u8> {
    native_context
        .read_string_argument(parameter_index)
        .get_byte_slice()
        .to_vec()
}
