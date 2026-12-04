//! Ciphers, digests, signatures and RSA encryption: php-src's
//! `openssl_encrypt()` and its helpers in `openssl_backend_common.c`,
//! `openssl_digest()`, `openssl_sign()`, `openssl_seal()`, the
//! `openssl_*_encrypt()`/`_decrypt()` functions and the lists of methods.

use std::ffi::{c_char, c_int, c_void};

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpValue,
};
use nphp_openssl_sys as ssl;

use crate::openssl_state::{
    ensure_library_ready, get_library_context, has_pending_error, store_errors, take_error_text,
};
use crate::openssl_support::{
    CipherHandle, DigestHandle, OwnedCipherContext, OwnedDigestContext, OwnedKey, OwnedKeyContext,
    check_int_length, create_value_error, encode_lower_hex, find_cipher_by_name,
    find_digest_by_algorithm, find_digest_by_name, make_bytes_value, read_bytes_parameter,
    read_c_text, read_key_value,
};

/// php-src's `OPENSSL_RAW_DATA`.
const OPENSSL_RAW_DATA: i64 = 1;
/// php-src's `OPENSSL_ZERO_PADDING`.
const OPENSSL_ZERO_PADDING: i64 = 2;
/// php-src's `OPENSSL_DONT_ZERO_PAD_KEY`.
const OPENSSL_DONT_ZERO_PAD_KEY: i64 = 4;

/// php-src's `struct php_openssl_cipher_mode`.
#[derive(Default)]
struct CipherMode {
    is_aead: bool,
    is_single_run_aead: bool,
    set_tag_length_always: bool,
    set_tag_length_when_encrypting: bool,
}

/// php-src's `php_openssl_load_cipher_mode()`.
fn load_cipher_mode(cipher_pointer: *const ssl::EVP_CIPHER) -> CipherMode {
    // SAFETY: plain OpenSSL calls on a valid cipher.
    let (mode_number, cipher_nid) = unsafe {
        (
            ssl::EVP_CIPHER_get_mode(cipher_pointer),
            ssl::EVP_CIPHER_get_nid(cipher_pointer),
        )
    };
    let mut cipher_mode = CipherMode::default();
    match mode_number {
        ssl::EVP_CIPH_GCM_MODE | ssl::EVP_CIPH_CCM_MODE | ssl::EVP_CIPH_OCB_MODE => {
            cipher_mode.set_tag_length_always = mode_number == ssl::EVP_CIPH_OCB_MODE;
            cipher_mode.is_aead = true;
            cipher_mode.set_tag_length_when_encrypting = mode_number == ssl::EVP_CIPH_CCM_MODE;
            cipher_mode.is_single_run_aead = mode_number == ssl::EVP_CIPH_CCM_MODE;
        }
        _ => {
            if cipher_nid == ssl::NID_chacha20_poly1305 {
                cipher_mode.is_aead = true;
            }
        }
    }
    cipher_mode
}

/// php-src's `php_openssl_cipher_init()`: the context set up with the key
/// and IV (both fixed up to the cipher's sizes).
#[allow(clippy::too_many_arguments)]
fn init_cipher(
    native_context: &mut dyn NativeContext,
    cipher_pointer: *const ssl::EVP_CIPHER,
    cipher_context: &OwnedCipherContext,
    cipher_mode: &CipherMode,
    password_bytes: &[u8],
    iv_bytes: &[u8],
    tag_bytes: Option<&[u8]>,
    tag_length: c_int,
    option_bits: i64,
    is_encrypting: bool,
) -> bool {
    let encrypt_flag = c_int::from(is_encrypting);
    // SAFETY: plain OpenSSL calls on a valid cipher and context.
    unsafe {
        let required_iv_length = ssl::EVP_CIPHER_get_iv_length(cipher_pointer).max(0) as usize;
        if is_encrypting && iv_bytes.is_empty() && required_iv_length > 0 && !cipher_mode.is_aead {
            native_context.report_warning(
                "Using an empty Initialization Vector (iv) is potentially insecure and not recommended",
            );
        }
        if ssl::EVP_CipherInit_ex(
            cipher_context.get_pointer(),
            cipher_pointer,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            encrypt_flag,
        ) == 0
        {
            store_errors();
            return false;
        }
        // php_openssl_validate_iv()
        let mut fixed_iv = iv_bytes.to_vec();
        if cipher_mode.is_aead {
            if ssl::EVP_CIPHER_CTX_ctrl(
                cipher_context.get_pointer(),
                ssl::EVP_CTRL_AEAD_SET_IVLEN,
                iv_bytes.len() as c_int,
                std::ptr::null_mut(),
            ) <= 0
            {
                native_context.report_warning("Setting of IV length for AEAD mode failed");
                return false;
            }
        } else if iv_bytes.len() != required_iv_length {
            if iv_bytes.is_empty() {
                fixed_iv = vec![0; required_iv_length];
            } else if iv_bytes.len() < required_iv_length {
                native_context.report_warning(&format!(
                    "IV passed is only {} bytes long, cipher expects an IV of precisely {} bytes, padding with \\0",
                    iv_bytes.len(),
                    required_iv_length
                ));
                fixed_iv.resize(required_iv_length, 0);
            } else {
                native_context.report_warning(&format!(
                    "IV passed is {} bytes long which is longer than the {} expected by selected cipher, truncating",
                    iv_bytes.len(),
                    required_iv_length
                ));
                fixed_iv.truncate(required_iv_length);
            }
        }
        if (cipher_mode.set_tag_length_always
            || (is_encrypting && cipher_mode.set_tag_length_when_encrypting))
            && ssl::EVP_CIPHER_CTX_ctrl(
                cipher_context.get_pointer(),
                ssl::EVP_CTRL_AEAD_SET_TAG,
                tag_length,
                std::ptr::null_mut(),
            ) <= 0
        {
            native_context.report_warning("Setting tag length for AEAD cipher failed");
            return false;
        }
        if !is_encrypting
            && let Some(tag_bytes) = tag_bytes
            && tag_length > 0
        {
            if !cipher_mode.is_aead {
                native_context.report_warning(
                    "The tag cannot be used because the cipher algorithm does not support AEAD",
                );
            } else if ssl::EVP_CIPHER_CTX_ctrl(
                cipher_context.get_pointer(),
                ssl::EVP_CTRL_AEAD_SET_TAG,
                tag_length,
                tag_bytes.as_ptr().cast_mut().cast(),
            ) <= 0
            {
                native_context.report_warning("Setting tag for AEAD cipher decryption failed");
                return false;
            }
        }
        let password_length = password_bytes.len() as c_int;
        let key_length = ssl::EVP_CIPHER_get_key_length(cipher_pointer);
        let mut key_bytes = password_bytes.to_vec();
        if key_length > password_length {
            if option_bits & OPENSSL_DONT_ZERO_PAD_KEY != 0
                && ssl::EVP_CIPHER_CTX_set_key_length(cipher_context.get_pointer(), password_length)
                    == 0
            {
                store_errors();
                native_context.report_warning("Key length cannot be set for the cipher algorithm");
                return false;
            }
            key_bytes.resize(key_length as usize, 0);
        } else if password_length > key_length
            && ssl::EVP_CIPHER_CTX_set_key_length(cipher_context.get_pointer(), password_length)
                == 0
        {
            store_errors();
        }
        // An empty IV of a cipher without one is a valid pointer to nothing.
        fixed_iv.push(0);
        if ssl::EVP_CipherInit_ex(
            cipher_context.get_pointer(),
            std::ptr::null(),
            std::ptr::null_mut(),
            key_bytes.as_ptr(),
            fixed_iv.as_ptr(),
            encrypt_flag,
        ) == 0
        {
            store_errors();
            return false;
        }
        if option_bits & OPENSSL_ZERO_PADDING != 0 {
            ssl::EVP_CIPHER_CTX_set_padding(cipher_context.get_pointer(), 0);
        }
    }
    true
}

/// php-src's `php_openssl_cipher_update()`: the output buffer and the
/// bytes written to it.
fn update_cipher(
    native_context: &mut dyn NativeContext,
    cipher_pointer: *const ssl::EVP_CIPHER,
    cipher_context: &OwnedCipherContext,
    cipher_mode: &CipherMode,
    data_bytes: &[u8],
    aad_bytes: &[u8],
) -> Option<(Vec<u8>, usize)> {
    let mut written_length: c_int = 0;
    // SAFETY: plain OpenSSL calls; the buffer is as large as php-src's.
    unsafe {
        let block_size = ssl::EVP_CIPHER_get_block_size(cipher_pointer).max(0) as usize;
        let mut output_length = data_bytes.len() + block_size;
        if cipher_mode.is_single_run_aead
            && ssl::EVP_CipherUpdate(
                cipher_context.get_pointer(),
                std::ptr::null_mut(),
                &raw mut written_length,
                std::ptr::null(),
                data_bytes.len() as c_int,
            ) == 0
        {
            store_errors();
            native_context.report_warning("Setting of data length failed");
            return None;
        }
        if cipher_mode.is_aead
            && ssl::EVP_CipherUpdate(
                cipher_context.get_pointer(),
                std::ptr::null_mut(),
                &raw mut written_length,
                aad_bytes.as_ptr(),
                aad_bytes.len() as c_int,
            ) == 0
        {
            store_errors();
            native_context.report_warning("Setting of additional application data failed");
            return None;
        }
        if ssl::EVP_CIPHER_get_mode(cipher_pointer) == ssl::EVP_CIPH_WRAP_MODE {
            output_length += block_size;
        }
        // One more byte, as zend_string_alloc() keeps room for the NUL.
        let mut output_buffer = vec![0u8; output_length + 1];
        if ssl::EVP_CipherUpdate(
            cipher_context.get_pointer(),
            output_buffer.as_mut_ptr(),
            &raw mut written_length,
            data_bytes.as_ptr(),
            data_bytes.len() as c_int,
        ) == 0
        {
            store_errors();
            return None;
        }
        Some((output_buffer, written_length.max(0) as usize))
    }
}

/// `openssl_encrypt()`.
pub(crate) fn run_openssl_encrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let cipher_name = read_bytes_parameter(native_context, 1);
    let password_bytes = read_bytes_parameter(native_context, 2);
    let option_bits = native_context.read_int_argument(3);
    let iv_bytes = read_bytes_parameter(native_context, 4);
    let has_tag = native_context.is_argument_passed(5);
    let aad_bytes = read_bytes_parameter(native_context, 6);
    let tag_length = native_context.read_int_argument(7);
    for (byte_length, value_name) in [
        (data_bytes.len(), "data"),
        (password_bytes.len(), "password"),
        (aad_bytes.len(), "aad"),
    ] {
        if byte_length > c_int::MAX as usize {
            return Err(NativeError::create_value_error(format!(
                "{value_name} is too long"
            )));
        }
    }
    if tag_length < i64::from(c_int::MIN) || tag_length > i64::from(c_int::MAX) {
        return Err(NativeError::create_value_error("tag_len is too long"));
    }
    let tag_length = tag_length as c_int;
    let cipher_handle = find_cipher_by_name(native_context, &cipher_name);
    if cipher_handle.is_null() {
        native_context.report_warning("Unknown cipher algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let cipher_context = OwnedCipherContext::create_from(unsafe { ssl::EVP_CIPHER_CTX_new() });
    if cipher_context.is_null() {
        native_context.report_warning("Failed to create cipher context");
        return Ok(PhpValue::Bool(false));
    }
    let cipher_mode = load_cipher_mode(cipher_handle.get_pointer());
    if !init_cipher(
        native_context,
        cipher_handle.get_pointer(),
        &cipher_context,
        &cipher_mode,
        &password_bytes,
        &iv_bytes,
        None,
        tag_length,
        option_bits,
        true,
    ) {
        return Ok(PhpValue::Bool(false));
    }
    let Some((mut output_buffer, mut output_length)) = update_cipher(
        native_context,
        cipher_handle.get_pointer(),
        &cipher_context,
        &cipher_mode,
        &data_bytes,
        &aad_bytes,
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    let mut final_length: c_int = 0;
    // SAFETY: the buffer has room for the final block.
    let is_finished = unsafe {
        ssl::EVP_EncryptFinal(
            cipher_context.get_pointer(),
            output_buffer.as_mut_ptr().add(output_length),
            &raw mut final_length,
        )
    } != 0;
    if !is_finished {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    output_length += final_length.max(0) as usize;
    output_buffer.truncate(output_length);
    let output_bytes = if option_bits & OPENSSL_RAW_DATA != 0 {
        output_buffer
    } else {
        nphp_ext_standard::encode_base64_bytes(&output_buffer)
    };
    if cipher_mode.is_aead && has_tag {
        let mut tag_buffer = vec![0u8; tag_length.max(0) as usize + 1];
        // SAFETY: the buffer holds tag_length bytes.
        let is_tag_read = unsafe {
            ssl::EVP_CIPHER_CTX_ctrl(
                cipher_context.get_pointer(),
                ssl::EVP_CTRL_AEAD_GET_TAG,
                tag_length,
                tag_buffer.as_mut_ptr().cast(),
            )
        } > 0;
        if !is_tag_read {
            native_context.report_warning("Retrieving verification tag failed");
            return Ok(PhpValue::Bool(false));
        }
        tag_buffer.truncate(tag_length.max(0) as usize);
        native_context.write_reference_argument(5, make_bytes_value(tag_buffer));
    } else if has_tag {
        native_context.write_reference_argument(5, PhpValue::Null);
    } else if cipher_mode.is_aead {
        native_context.report_warning("A tag should be provided when using AEAD mode");
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_bytes_value(output_bytes))
}

/// `openssl_decrypt()`.
pub(crate) fn run_openssl_decrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_value = read_bytes_parameter(native_context, 0);
    let cipher_name = read_bytes_parameter(native_context, 1);
    let password_bytes = read_bytes_parameter(native_context, 2);
    let option_bits = native_context.read_int_argument(3);
    let iv_bytes = read_bytes_parameter(native_context, 4);
    let tag_bytes = native_context
        .read_optional_string_argument(5)
        .map(|tag_text| tag_text.get_byte_slice().to_vec());
    let aad_bytes = read_bytes_parameter(native_context, 6);
    if cipher_name.is_empty() {
        return Err(create_value_error(native_context, 2, "must not be empty"));
    }
    for (byte_length, value_name) in [
        (data_value.len(), "data"),
        (password_bytes.len(), "password"),
        (aad_bytes.len(), "aad"),
        (tag_bytes.as_ref().map_or(0, Vec::len), "tag"),
    ] {
        if byte_length > c_int::MAX as usize {
            return Err(NativeError::create_value_error(format!(
                "{value_name} is too long"
            )));
        }
    }
    let cipher_handle = find_cipher_by_name(native_context, &cipher_name);
    if cipher_handle.is_null() {
        native_context.report_warning("Unknown cipher algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let cipher_context = OwnedCipherContext::create_from(unsafe { ssl::EVP_CIPHER_CTX_new() });
    if cipher_context.is_null() {
        native_context.report_warning("Failed to create cipher context");
        return Ok(PhpValue::Bool(false));
    }
    let cipher_mode = load_cipher_mode(cipher_handle.get_pointer());
    let data_bytes = if option_bits & OPENSSL_RAW_DATA == 0 {
        match nphp_ext_standard::decode_base64_bytes(&data_value, false) {
            Some(decoded_bytes) => decoded_bytes,
            None => {
                native_context.report_warning("Failed to base64 decode the input");
                return Ok(PhpValue::Bool(false));
            }
        }
    } else {
        data_value
    };
    let tag_length = tag_bytes.as_ref().map_or(0, Vec::len) as c_int;
    if !init_cipher(
        native_context,
        cipher_handle.get_pointer(),
        &cipher_context,
        &cipher_mode,
        &password_bytes,
        &iv_bytes,
        tag_bytes.as_deref(),
        tag_length,
        option_bits,
        false,
    ) {
        return Ok(PhpValue::Bool(false));
    }
    let Some((mut output_buffer, mut output_length)) = update_cipher(
        native_context,
        cipher_handle.get_pointer(),
        &cipher_context,
        &cipher_mode,
        &data_bytes,
        &aad_bytes,
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    let mut final_length: c_int = 0;
    let is_finished = cipher_mode.is_single_run_aead
        // SAFETY: the buffer has room for the final block.
        || unsafe {
            ssl::EVP_DecryptFinal(
                cipher_context.get_pointer(),
                output_buffer.as_mut_ptr().add(output_length),
                &raw mut final_length,
            )
        } != 0;
    if !is_finished {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    output_length += final_length.max(0) as usize;
    output_buffer.truncate(output_length);
    Ok(make_bytes_value(output_buffer))
}

fn find_cipher_with_warning(
    native_context: &mut dyn NativeContext,
    cipher_name: &[u8],
) -> Option<CipherHandle> {
    let cipher_handle = find_cipher_by_name(native_context, cipher_name);
    if cipher_handle.is_null() {
        native_context.report_warning("Unknown cipher algorithm");
        return None;
    }
    Some(cipher_handle)
}

/// `openssl_cipher_iv_length()`.
pub(crate) fn run_openssl_cipher_iv_length(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let cipher_name = read_bytes_parameter(native_context, 0);
    if cipher_name.is_empty() {
        return Err(create_value_error(native_context, 1, "must not be empty"));
    }
    let Some(cipher_handle) = find_cipher_with_warning(native_context, &cipher_name) else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    let iv_length = unsafe { ssl::EVP_CIPHER_get_iv_length(cipher_handle.get_pointer()) };
    Ok(if iv_length == -1 {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(i64::from(iv_length))
    })
}

/// `openssl_cipher_key_length()`.
pub(crate) fn run_openssl_cipher_key_length(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let cipher_name = read_bytes_parameter(native_context, 0);
    if cipher_name.is_empty() {
        return Err(create_value_error(native_context, 1, "must not be empty"));
    }
    let Some(cipher_handle) = find_cipher_with_warning(native_context, &cipher_name) else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    let key_length = unsafe { ssl::EVP_CIPHER_get_key_length(cipher_handle.get_pointer()) };
    Ok(if key_length == -1 {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(i64::from(key_length))
    })
}

/// `openssl_random_pseudo_bytes()`.
pub(crate) fn run_openssl_random_pseudo_bytes(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let byte_count = native_context.read_int_argument(0);
    let has_strong_result = native_context.is_argument_passed(1);
    if byte_count <= 0 {
        if has_strong_result {
            native_context.write_reference_argument(1, PhpValue::Bool(false));
        }
        return Err(create_value_error(
            native_context,
            1,
            "must be greater than 0",
        ));
    }
    if byte_count > i64::from(c_int::MAX) {
        if has_strong_result {
            native_context.write_reference_argument(1, PhpValue::Bool(false));
        }
        return Err(create_value_error(
            native_context,
            1,
            &format!("must be less than or equal to {}", c_int::MAX),
        ));
    }
    let mut random_bytes = vec![0u8; byte_count as usize];
    // SAFETY: the buffer holds byte_count bytes.
    if unsafe { ssl::RAND_bytes(random_bytes.as_mut_ptr(), byte_count as c_int) } <= 0 {
        store_errors();
        if has_strong_result {
            native_context.write_reference_argument(1, PhpValue::Bool(false));
        }
        return Err(NativeError::create_throw(
            "Exception",
            "Error reading from source device",
        ));
    }
    if has_strong_result {
        native_context.write_reference_argument(1, PhpValue::Bool(true));
    }
    Ok(make_bytes_value(random_bytes))
}

/// `openssl_digest()`.
pub(crate) fn run_openssl_digest(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let digest_name = read_bytes_parameter(native_context, 1);
    let is_raw = native_context.read_bool_argument(2);
    let digest_handle = find_digest_by_name(native_context, &digest_name);
    if digest_handle.is_null() {
        native_context.report_warning("Unknown digest algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL calls; the buffer holds the digest's size.
    unsafe {
        let digest_size = ssl::EVP_MD_get_size(digest_handle.get_pointer()).max(0) as usize;
        let mut digest_buffer = vec![0u8; digest_size.max(ssl::EVP_MAX_MD_SIZE) + 1];
        let mut digest_length = digest_size as std::ffi::c_uint;
        let digest_context = OwnedDigestContext::create_from(ssl::EVP_MD_CTX_new());
        if !digest_context.is_null()
            && ssl::EVP_DigestInit(digest_context.get_pointer(), digest_handle.get_pointer()) != 0
            && ssl::EVP_DigestUpdate(
                digest_context.get_pointer(),
                data_bytes.as_ptr().cast(),
                data_bytes.len(),
            ) != 0
            && ssl::EVP_DigestFinal(
                digest_context.get_pointer(),
                digest_buffer.as_mut_ptr(),
                &raw mut digest_length,
            ) != 0
        {
            digest_buffer.truncate(digest_length as usize);
            return Ok(make_bytes_value(if is_raw {
                digest_buffer
            } else {
                encode_lower_hex(&digest_buffer)
            }));
        }
    }
    store_errors();
    Ok(PhpValue::Bool(false))
}

/// `openssl_pbkdf2()`.
pub(crate) fn run_openssl_pbkdf2(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let password_bytes = read_bytes_parameter(native_context, 0);
    let salt_bytes = read_bytes_parameter(native_context, 1);
    let key_length = native_context.read_int_argument(2);
    let iteration_count = native_context.read_int_argument(3);
    let digest_name = read_bytes_parameter(native_context, 4);
    check_int_length(native_context, password_bytes.len(), "password", 1)?;
    check_int_length(native_context, salt_bytes.len(), "salt", 2)?;
    if key_length > i64::from(c_int::MAX) || key_length < i64::from(c_int::MIN) {
        return Err(create_value_error(native_context, 3, "key is too long"));
    }
    if iteration_count > i64::from(c_int::MAX) || iteration_count < i64::from(c_int::MIN) {
        return Err(create_value_error(
            native_context,
            4,
            "iterations is too long",
        ));
    }
    if key_length <= 0 {
        return Err(create_value_error(
            native_context,
            3,
            "must be greater than 0",
        ));
    }
    let digest_handle = if digest_name.is_empty() {
        find_digest_by_name(native_context, b"SHA1")
    } else {
        find_digest_by_name(native_context, &digest_name)
    };
    if digest_handle.is_null() {
        native_context.report_warning("Unknown digest algorithm");
        return Ok(PhpValue::Bool(false));
    }
    let mut key_buffer = vec![0u8; key_length as usize];
    // SAFETY: the buffer holds key_length bytes.
    let is_derived = unsafe {
        ssl::PKCS5_PBKDF2_HMAC(
            password_bytes.as_ptr().cast(),
            password_bytes.len() as c_int,
            salt_bytes.as_ptr(),
            salt_bytes.len() as c_int,
            iteration_count as c_int,
            digest_handle.get_pointer(),
            key_length as c_int,
            key_buffer.as_mut_ptr(),
        )
    } == 1;
    if !is_derived {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_bytes_value(key_buffer))
}

/// php-src's `php_openssl_set_rsa_padding_and_digest()`.
fn set_padding_and_digest(
    native_context: &mut dyn NativeContext,
    key_context: &OwnedKeyContext,
    padding_mode: i64,
    digest_name: Option<&[u8]>,
    kept_digest: &mut Option<DigestHandle>,
) -> bool {
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::EVP_PKEY_CTX_set_rsa_padding(key_context.get_pointer(), padding_mode as c_int)
    } <= 0
    {
        return false;
    }
    if let Some(digest_name) = digest_name {
        let digest_handle = find_digest_by_name(native_context, digest_name);
        if digest_handle.is_null() {
            native_context.report_warning(&format!(
                "Unknown digest algorithm: {}",
                String::from_utf8_lossy(digest_name)
            ));
            return false;
        }
        let digest_pointer = digest_handle.get_pointer();
        *kept_digest = Some(digest_handle);
        if padding_mode == i64::from(ssl::RSA_PKCS1_OAEP_PADDING)
            // SAFETY: plain OpenSSL call.
            && unsafe { ssl::EVP_PKEY_CTX_set_rsa_oaep_md(key_context.get_pointer(), digest_pointer) } <= 0
        {
            return false;
        }
    }
    true
}

/// Which `EVP_PKEY` operation an RSA function runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyOperation {
    PrivateEncrypt,
    PrivateDecrypt,
    PublicEncrypt,
    PublicDecrypt,
}

/// The four `openssl_*_encrypt()`/`_decrypt()` functions.
fn run_key_operation(
    native_context: &mut dyn NativeContext,
    key_operation: KeyOperation,
) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let padding_mode = native_context.read_int_argument(3);
    let is_public = matches!(
        key_operation,
        KeyOperation::PublicEncrypt | KeyOperation::PublicDecrypt
    );
    let has_digest = matches!(
        key_operation,
        KeyOperation::PrivateDecrypt | KeyOperation::PublicEncrypt
    );
    let digest_name = if has_digest {
        let digest_name = native_context.read_optional_string_argument(4);
        if let Some(digest_name) = &digest_name
            && digest_name.get_byte_slice().contains(&0)
        {
            return Err(create_value_error(
                native_context,
                5,
                "must not contain any null bytes",
            ));
        }
        digest_name.map(|digest_name| digest_name.get_byte_slice().to_vec())
    } else {
        None
    };
    let key_value = native_context.read_argument(2);
    let passphrase_bytes: Option<&[u8]> = if is_public { None } else { Some(b"") };
    let Some(key_handle) =
        read_key_value(native_context, &key_value, is_public, passphrase_bytes, 3)?
    else {
        let warning_text = match key_operation {
            KeyOperation::PrivateEncrypt => "key param is not a valid private key",
            KeyOperation::PrivateDecrypt => "key parameter is not a valid private key",
            KeyOperation::PublicEncrypt | KeyOperation::PublicDecrypt => {
                "key parameter is not a valid public key"
            }
        };
        if !has_pending_error() {
            native_context.report_warning(warning_text);
        }
        return Ok(PhpValue::Bool(false));
    };
    let mut kept_digest: Option<DigestHandle> = None;
    // SAFETY: plain OpenSSL calls on valid handles.
    unsafe {
        let key_context = OwnedKeyContext::create_from(ssl::EVP_PKEY_CTX_new(
            key_handle.get_pointer(),
            std::ptr::null_mut(),
        ));
        let run_operation = |output_pointer: *mut u8, output_length: &mut usize| -> c_int {
            match key_operation {
                KeyOperation::PrivateEncrypt => ssl::EVP_PKEY_sign(
                    key_context.get_pointer(),
                    output_pointer,
                    output_length,
                    data_bytes.as_ptr(),
                    data_bytes.len(),
                ),
                KeyOperation::PrivateDecrypt => ssl::EVP_PKEY_decrypt(
                    key_context.get_pointer(),
                    output_pointer,
                    output_length,
                    data_bytes.as_ptr(),
                    data_bytes.len(),
                ),
                KeyOperation::PublicEncrypt => ssl::EVP_PKEY_encrypt(
                    key_context.get_pointer(),
                    output_pointer,
                    output_length,
                    data_bytes.as_ptr(),
                    data_bytes.len(),
                ),
                KeyOperation::PublicDecrypt => ssl::EVP_PKEY_verify_recover(
                    key_context.get_pointer(),
                    output_pointer,
                    output_length,
                    data_bytes.as_ptr(),
                    data_bytes.len(),
                ),
            }
        };
        let mut output_length: usize = 0;
        let is_ready = !key_context.is_null()
            && match key_operation {
                KeyOperation::PrivateEncrypt => {
                    ssl::EVP_PKEY_sign_init(key_context.get_pointer()) > 0
                }
                KeyOperation::PrivateDecrypt => {
                    ssl::EVP_PKEY_decrypt_init(key_context.get_pointer()) > 0
                }
                KeyOperation::PublicEncrypt => {
                    ssl::EVP_PKEY_encrypt_init(key_context.get_pointer()) > 0
                }
                KeyOperation::PublicDecrypt => {
                    ssl::EVP_PKEY_verify_recover_init(key_context.get_pointer()) > 0
                }
            }
            && if has_digest {
                set_padding_and_digest(
                    native_context,
                    &key_context,
                    padding_mode,
                    digest_name.as_deref(),
                    &mut kept_digest,
                )
            } else {
                ssl::EVP_PKEY_CTX_set_rsa_padding(key_context.get_pointer(), padding_mode as c_int)
                    > 0
            }
            && run_operation(std::ptr::null_mut(), &mut output_length) > 0;
        if !is_ready {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let mut output_buffer = vec![0u8; output_length + 1];
        if run_operation(output_buffer.as_mut_ptr(), &mut output_length) <= 0 {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        output_buffer.truncate(output_length);
        native_context.write_reference_argument(1, make_bytes_value(output_buffer));
    }
    drop(kept_digest);
    Ok(PhpValue::Bool(true))
}

/// `openssl_private_encrypt()`.
pub(crate) fn run_openssl_private_encrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    run_key_operation(native_context, KeyOperation::PrivateEncrypt)
}

/// `openssl_private_decrypt()`.
pub(crate) fn run_openssl_private_decrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    run_key_operation(native_context, KeyOperation::PrivateDecrypt)
}

/// `openssl_public_encrypt()`.
pub(crate) fn run_openssl_public_encrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    run_key_operation(native_context, KeyOperation::PublicEncrypt)
}

/// `openssl_public_decrypt()`.
pub(crate) fn run_openssl_public_decrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    run_key_operation(native_context, KeyOperation::PublicDecrypt)
}

/// `openssl_error_string()`.
pub(crate) fn run_openssl_error_string(_native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    Ok(match take_error_text() {
        Some(error_text) => make_bytes_value(error_text),
        None => PhpValue::Bool(false),
    })
}

/// php-src's `php_openssl_setup_rsa_padding()`.
fn setup_rsa_padding(
    native_context: &mut dyn NativeContext,
    key_context: *mut ssl::EVP_PKEY_CTX,
    key_pointer: *mut ssl::EVP_PKEY,
    padding_mode: i64,
) -> bool {
    // SAFETY: plain OpenSSL calls.
    let key_type = unsafe { ssl::EVP_PKEY_type(ssl::EVP_PKEY_get_id(key_pointer)) };
    if padding_mode != 0 {
        if key_type != ssl::EVP_PKEY_RSA {
            native_context.report_warning("Padding parameter is only supported for RSA keys");
            return false;
        }
        if padding_mode == i64::from(ssl::RSA_PKCS1_PSS_PADDING) {
            // SAFETY: plain OpenSSL call.
            if unsafe { ssl::EVP_PKEY_CTX_set_rsa_padding(key_context, ssl::RSA_PKCS1_PSS_PADDING) }
                <= 0
            {
                store_errors();
                return false;
            }
        } else if padding_mode != i64::from(ssl::RSA_PKCS1_PADDING) {
            native_context.report_warning("Unknown padding type");
            return false;
        }
    }
    true
}

/// The digest of `openssl_sign()`'s and `openssl_verify()`'s
/// `string|int $algorithm`; also whether it was given as an int.
fn find_signature_digest(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> (DigestHandle, i64) {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::String(digest_name) => (
            find_digest_by_name(native_context, digest_name.get_byte_slice()),
            1,
        ),
        PhpValue::Int(algorithm_number) => (
            find_digest_by_algorithm(native_context, algorithm_number),
            algorithm_number,
        ),
        _ => (find_digest_by_algorithm(native_context, 1), 1),
    }
}

/// `openssl_sign()`.
pub(crate) fn run_openssl_sign(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let padding_mode = native_context.read_int_argument(4);
    let key_value = native_context.read_argument(2);
    let Some(key_handle) = read_key_value(native_context, &key_value, false, Some(b""), 3)? else {
        if !has_pending_error() {
            native_context
                .report_warning("Supplied key param cannot be coerced into a private key");
        }
        return Ok(PhpValue::Bool(false));
    };
    let (digest_handle, algorithm_number) = find_signature_digest(native_context, 3);
    if digest_handle.is_null() && algorithm_number != 0 {
        native_context.report_warning("Unknown digest algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL calls on valid handles.
    unsafe {
        let digest_context = OwnedDigestContext::create_from(ssl::EVP_MD_CTX_new());
        let mut key_context: *mut ssl::EVP_PKEY_CTX = std::ptr::null_mut();
        let mut signature_length: usize = 0;
        if !digest_context.is_null()
            && ssl::EVP_DigestSignInit(
                digest_context.get_pointer(),
                &raw mut key_context,
                digest_handle.get_pointer(),
                std::ptr::null_mut(),
                key_handle.get_pointer(),
            ) != 0
            && setup_rsa_padding(
                native_context,
                key_context,
                key_handle.get_pointer(),
                padding_mode,
            )
            && ssl::EVP_DigestSign(
                digest_context.get_pointer(),
                std::ptr::null_mut(),
                &raw mut signature_length,
                data_bytes.as_ptr(),
                data_bytes.len(),
            ) != 0
        {
            let mut signature_buffer = vec![0u8; signature_length + 1];
            if ssl::EVP_DigestSign(
                digest_context.get_pointer(),
                signature_buffer.as_mut_ptr(),
                &raw mut signature_length,
                data_bytes.as_ptr(),
                data_bytes.len(),
            ) != 0
            {
                signature_buffer.truncate(signature_length);
                native_context.write_reference_argument(1, make_bytes_value(signature_buffer));
                return Ok(PhpValue::Bool(true));
            }
        }
    }
    store_errors();
    Ok(PhpValue::Bool(false))
}

/// `openssl_verify()`.
pub(crate) fn run_openssl_verify(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let signature_bytes = read_bytes_parameter(native_context, 1);
    let padding_mode = native_context.read_int_argument(4);
    if signature_bytes.len() > std::ffi::c_uint::MAX as usize {
        return Err(create_value_error(
            native_context,
            2,
            "signature is too long",
        ));
    }
    let (digest_handle, algorithm_number) = find_signature_digest(native_context, 3);
    if digest_handle.is_null() && algorithm_number != 0 {
        native_context.report_warning("Unknown digest algorithm");
        return Ok(PhpValue::Bool(false));
    }
    let key_value = native_context.read_argument(2);
    let Some(key_handle) = read_key_value(native_context, &key_value, true, None, 3)? else {
        if !has_pending_error() {
            native_context.report_warning("Supplied key param cannot be coerced into a public key");
        }
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL calls on valid handles.
    let verify_result = unsafe {
        let digest_context = OwnedDigestContext::create_from(ssl::EVP_MD_CTX_new());
        if digest_context.is_null() {
            store_errors();
            -1
        } else {
            let mut key_context: *mut ssl::EVP_PKEY_CTX = std::ptr::null_mut();
            if ssl::EVP_DigestVerifyInit(
                digest_context.get_pointer(),
                &raw mut key_context,
                digest_handle.get_pointer(),
                std::ptr::null_mut(),
                key_handle.get_pointer(),
            ) == 0
                || !setup_rsa_padding(
                    native_context,
                    key_context,
                    key_handle.get_pointer(),
                    padding_mode,
                )
            {
                store_errors();
                -1
            } else {
                let verify_result = ssl::EVP_DigestVerify(
                    digest_context.get_pointer(),
                    signature_bytes.as_ptr(),
                    signature_bytes.len(),
                    data_bytes.as_ptr(),
                    data_bytes.len(),
                );
                if verify_result < 0 {
                    store_errors();
                }
                verify_result
            }
        }
    };
    Ok(PhpValue::Int(i64::from(verify_result)))
}

/// `openssl_seal()`.
pub(crate) fn run_openssl_seal(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let public_key_array = native_context.read_array_argument(3);
    let cipher_name = read_bytes_parameter(native_context, 4);
    let has_iv = native_context.is_argument_passed(5);
    check_int_length(native_context, data_bytes.len(), "data", 1)?;
    if public_key_array.is_empty() {
        return Err(create_value_error(native_context, 4, "must not be empty"));
    }
    let cipher_handle = find_cipher_by_name(native_context, &cipher_name);
    if cipher_handle.is_null() {
        native_context.report_warning("Unknown cipher algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let iv_length = unsafe { ssl::EVP_CIPHER_get_iv_length(cipher_handle.get_pointer()) };
    if !has_iv && iv_length > 0 {
        return Err(create_value_error(
            native_context,
            6,
            "cannot be null for the chosen cipher algorithm",
        ));
    }
    let key_values: Vec<PhpValue> = public_key_array
        .iterate_entry_items()
        .map(|(_, key_value)| key_value.clone())
        .collect();
    let mut key_handles: Vec<OwnedKey> = Vec::with_capacity(key_values.len());
    let mut encrypted_key_buffers: Vec<Vec<u8>> = Vec::with_capacity(key_values.len());
    for (key_position, key_value) in key_values.iter().enumerate() {
        let Some(key_handle) = read_key_value(native_context, key_value, true, None, 4)? else {
            if !has_pending_error() {
                native_context.report_warning(&format!(
                    "Not a public key ({}th member of pubkeys)",
                    key_position + 1
                ));
            }
            return Ok(PhpValue::Bool(false));
        };
        // SAFETY: plain OpenSSL call.
        let key_size = unsafe { ssl::EVP_PKEY_get_size(key_handle.get_pointer()) }.max(0) as usize;
        encrypted_key_buffers.push(vec![0u8; key_size + 1]);
        key_handles.push(key_handle);
    }
    let key_count = key_handles.len() as c_int;
    // SAFETY: plain OpenSSL calls; every buffer is as large as php-src's.
    unsafe {
        let cipher_context = OwnedCipherContext::create_from(ssl::EVP_CIPHER_CTX_new());
        if cipher_context.is_null()
            || ssl::EVP_EncryptInit(
                cipher_context.get_pointer(),
                cipher_handle.get_pointer(),
                std::ptr::null(),
                std::ptr::null(),
            ) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let block_size =
            ssl::EVP_CIPHER_CTX_get_block_size(cipher_context.get_pointer()).max(0) as usize;
        let mut output_buffer = vec![0u8; data_bytes.len() + block_size];
        ssl::EVP_CIPHER_CTX_reset(cipher_context.get_pointer());
        let mut iv_buffer = [0u8; ssl::EVP_MAX_IV_LENGTH + 1];
        let mut key_pointers: Vec<*mut ssl::EVP_PKEY> =
            key_handles.iter().map(OwnedKey::get_pointer).collect();
        let mut encrypted_key_pointers: Vec<*mut u8> = encrypted_key_buffers
            .iter_mut()
            .map(|key_buffer| key_buffer.as_mut_ptr())
            .collect();
        let mut encrypted_key_lengths: Vec<c_int> = vec![0; key_handles.len()];
        let mut first_length: c_int = 0;
        let mut final_length: c_int = 0;
        if ssl::EVP_SealInit(
            cipher_context.get_pointer(),
            cipher_handle.get_pointer(),
            encrypted_key_pointers.as_mut_ptr(),
            encrypted_key_lengths.as_mut_ptr(),
            iv_buffer.as_mut_ptr(),
            key_pointers.as_mut_ptr(),
            key_count,
        ) <= 0
            || ssl::EVP_CipherUpdate(
                cipher_context.get_pointer(),
                output_buffer.as_mut_ptr(),
                &raw mut first_length,
                data_bytes.as_ptr(),
                data_bytes.len() as c_int,
            ) == 0
            || ssl::EVP_SealFinal(
                cipher_context.get_pointer(),
                output_buffer.as_mut_ptr().add(first_length.max(0) as usize),
                &raw mut final_length,
            ) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let sealed_length = first_length + final_length;
        if sealed_length > 0 {
            output_buffer.truncate(sealed_length as usize);
            native_context.write_reference_argument(1, make_bytes_value(output_buffer));
            let mut key_list = PhpArray::create_empty();
            for (mut key_buffer, key_length) in
                encrypted_key_buffers.into_iter().zip(encrypted_key_lengths)
            {
                key_buffer.truncate(key_length.max(0) as usize);
                let _ = key_list.push_value(make_bytes_value(key_buffer));
            }
            native_context.write_reference_argument(2, PhpValue::Array(key_list));
            if has_iv {
                native_context.write_reference_argument(
                    5,
                    make_bytes_value(iv_buffer[..iv_length.max(0) as usize].to_vec()),
                );
            }
        }
        Ok(PhpValue::Int(i64::from(sealed_length)))
    }
}

/// `openssl_open()`.
pub(crate) fn run_openssl_open(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let data_bytes = read_bytes_parameter(native_context, 0);
    let encrypted_key = read_bytes_parameter(native_context, 2);
    let cipher_name = read_bytes_parameter(native_context, 4);
    let iv_bytes = native_context
        .read_optional_string_argument(5)
        .map(|iv_text| iv_text.get_byte_slice().to_vec());
    check_int_length(native_context, data_bytes.len(), "data", 1)?;
    check_int_length(native_context, encrypted_key.len(), "ekey", 3)?;
    let key_value = native_context.read_argument(3);
    let Some(key_handle) = read_key_value(native_context, &key_value, false, Some(b""), 4)? else {
        if !has_pending_error() {
            native_context.report_warning("Unable to coerce parameter 4 into a private key");
        }
        return Ok(PhpValue::Bool(false));
    };
    let cipher_handle = find_cipher_by_name(native_context, &cipher_name);
    if cipher_handle.is_null() {
        native_context.report_warning("Unknown cipher algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let cipher_iv_length = unsafe { ssl::EVP_CIPHER_get_iv_length(cipher_handle.get_pointer()) };
    let iv_pointer = if cipher_iv_length > 0 {
        let Some(iv_bytes) = &iv_bytes else {
            return Err(create_value_error(
                native_context,
                6,
                "cannot be null for the chosen cipher algorithm",
            ));
        };
        if cipher_iv_length as usize != iv_bytes.len() {
            native_context.report_warning("IV length is invalid");
            return Ok(PhpValue::Bool(false));
        }
        iv_bytes.as_ptr()
    } else {
        std::ptr::null()
    };
    let mut output_buffer = vec![0u8; data_bytes.len() + 1];
    let mut first_length: c_int = 0;
    let mut final_length: c_int = 0;
    // SAFETY: plain OpenSSL calls; the buffer is as large as php-src's.
    let is_opened = unsafe {
        let cipher_context = OwnedCipherContext::create_from(ssl::EVP_CIPHER_CTX_new());
        !cipher_context.is_null()
            && ssl::EVP_OpenInit(
                cipher_context.get_pointer(),
                cipher_handle.get_pointer(),
                encrypted_key.as_ptr(),
                encrypted_key.len() as c_int,
                iv_pointer,
                key_handle.get_pointer(),
            ) != 0
            && ssl::EVP_CipherUpdate(
                cipher_context.get_pointer(),
                output_buffer.as_mut_ptr(),
                &raw mut first_length,
                data_bytes.as_ptr(),
                data_bytes.len() as c_int,
            ) != 0
            && ssl::EVP_OpenFinal(
                cipher_context.get_pointer(),
                output_buffer.as_mut_ptr().add(first_length.max(0) as usize),
                &raw mut final_length,
            ) != 0
            && first_length + final_length > 0
    };
    if !is_opened {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    output_buffer.truncate((first_length + final_length) as usize);
    native_context.write_reference_argument(1, make_bytes_value(output_buffer));
    Ok(PhpValue::Bool(true))
}

unsafe extern "C" fn collect_method_name(
    name_entry: *const ssl::OBJ_NAME,
    callback_argument: *mut c_void,
) {
    // SAFETY: the argument is the list the caller passed.
    let (name_items, with_aliases) =
        unsafe { &mut *callback_argument.cast::<(Vec<Vec<u8>>, bool)>() };
    // SAFETY: OpenSSL passes a valid entry.
    let name_entry = unsafe { &*name_entry };
    if *with_aliases || name_entry.alias == 0 {
        name_items.push(read_c_text(name_entry.name));
    }
}

/// `openssl_get_md_methods()`.
pub(crate) fn run_openssl_get_md_methods(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let with_aliases = native_context.read_bool_argument(0);
    let mut collected_names: (Vec<Vec<u8>>, bool) = (Vec::new(), with_aliases);
    // SAFETY: the callback gets the list for the call's duration.
    unsafe {
        ssl::OBJ_NAME_do_all_sorted(
            ssl::OBJ_NAME_TYPE_MD_METH,
            collect_method_name,
            (&raw mut collected_names).cast(),
        );
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        collected_names
            .0
            .into_iter()
            .map(make_bytes_value)
            .collect(),
    )))
}

unsafe extern "C" fn collect_cipher_name(
    cipher_name: *const c_char,
    callback_argument: *mut c_void,
) {
    // SAFETY: the argument is the list the caller passed.
    let name_items = unsafe { &mut *callback_argument.cast::<Vec<Vec<u8>>>() };
    name_items.push(read_c_text(cipher_name).to_ascii_lowercase());
}

unsafe extern "C" fn collect_cipher_names(
    cipher_pointer: *mut ssl::EVP_CIPHER,
    callback_argument: *mut c_void,
) {
    // SAFETY: a valid cipher; the argument is passed on.
    unsafe {
        ssl::EVP_CIPHER_names_do_all(cipher_pointer, collect_cipher_name, callback_argument);
    }
}

unsafe extern "C" fn collect_cipher_main_name(
    cipher_pointer: *mut ssl::EVP_CIPHER,
    callback_argument: *mut c_void,
) {
    // SAFETY: a valid cipher; the argument is passed on.
    unsafe {
        collect_cipher_name(ssl::EVP_CIPHER_get0_name(cipher_pointer), callback_argument);
    }
}

/// `openssl_get_cipher_methods()`.
pub(crate) fn run_openssl_get_cipher_methods(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let with_aliases = native_context.read_bool_argument(0);
    let mut name_items: Vec<Vec<u8>> = Vec::new();
    // SAFETY: the callback gets the list for the call's duration.
    unsafe {
        ssl::EVP_CIPHER_do_all_provided(
            get_library_context(native_context),
            if with_aliases {
                collect_cipher_names
            } else {
                collect_cipher_main_name
            },
            (&raw mut name_items).cast(),
        );
    }
    name_items.sort();
    Ok(PhpValue::Array(PhpArray::create_list(
        name_items.into_iter().map(make_bytes_value).collect(),
    )))
}

/// `openssl_get_curve_names()`.
pub(crate) fn run_openssl_get_curve_names(_native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    // SAFETY: plain OpenSSL calls; the list holds curve_count entries.
    unsafe {
        let curve_count = ssl::EC_get_builtin_curves(std::ptr::null_mut(), 0);
        let mut curve_items: Vec<ssl::EC_builtin_curve> = (0..curve_count)
            .map(|_| ssl::EC_builtin_curve {
                nid: 0,
                comment: std::ptr::null(),
            })
            .collect();
        if ssl::EC_get_builtin_curves(curve_items.as_mut_ptr(), curve_count) == 0 {
            return Ok(PhpValue::Bool(false));
        }
        let mut curve_list = PhpArray::create_empty();
        for curve_item in &curve_items {
            let short_name = ssl::OBJ_nid2sn(curve_item.nid);
            if !short_name.is_null() {
                let _ = curve_list.push_value(make_bytes_value(read_c_text(short_name)));
            }
        }
        Ok(PhpValue::Array(curve_list))
    }
}
