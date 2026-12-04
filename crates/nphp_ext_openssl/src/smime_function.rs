//! PKCS#12, PKCS#7 and CMS (S/MIME) and SPKAC: php-src's
//! `openssl_pkcs12_*()`, `openssl_pkcs7_*()`, `openssl_cms_*()` and
//! `openssl_spki_*()`. The S/MIME files are read and written through
//! nphp's file access (see `openssl_support::OutputFile`).

use std::ffi::{c_int, c_uint};

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpValue,
};
use nphp_openssl_sys as ssl;

use crate::certificate_function::{load_certificate_file, setup_verify_store};
use crate::openssl_state::{
    ensure_library_ready, get_library_context, has_pending_error, store_errors,
};
use crate::openssl_support::{
    InputBio, OutputFile, OwnedBio, OwnedCertificateStack, OwnedCms, OwnedPkcs7, OwnedPkcs12,
    OwnedSpki, check_file_path, check_int_length, create_memory_bio, find_cipher_by_algorithm,
    find_cipher_by_name, find_digest_by_algorithm, find_named_value, make_bytes_value, make_c_text,
    open_checked_input_file, open_checked_output_file, open_output_file, read_asn1_string,
    read_bio_bytes, read_bytes_parameter, read_certificate_argument, read_certificate_value,
    read_key_value, read_optional_path_parameter, read_path_parameter,
};

/// php-src's `ENCODING_*` (`OPENSSL_ENCODING_*`).
const ENCODING_DER: i64 = 0;
const ENCODING_SMIME: i64 = 1;
const ENCODING_PEM: i64 = 2;

/// php-src's `PHP_OPENSSL_CIPHER_DEFAULT` (`OPENSSL_CIPHER_AES_128_CBC`).
const DEFAULT_CIPHER_NUMBER: i64 = 5;

/// The PEM text of every certificate of a stack.
fn write_certificate_pem(certificate_pointer: *mut ssl::X509) -> Option<Vec<u8>> {
    let output_bio = create_memory_bio();
    // SAFETY: plain OpenSSL call.
    if output_bio.is_null()
        || unsafe { ssl::PEM_write_bio_X509(output_bio.get_pointer(), certificate_pointer) } == 0
    {
        return None;
    }
    Some(read_bio_bytes(output_bio.get_pointer()))
}

/// php-src's `php_openssl_array_to_X509_sk()`.
fn collect_certificate_stack(
    native_context: &mut dyn NativeContext,
    certificate_values: &PhpValue,
    argument_number: u32,
    option_name: Option<&str>,
) -> Result<Option<OwnedCertificateStack>, NativeError> {
    // SAFETY: plain OpenSSL call.
    let certificate_stack =
        OwnedCertificateStack::create_from(unsafe { ssl::OPENSSL_sk_new_null() });
    if certificate_stack.is_null() {
        return Ok(None);
    }
    let (value_items, is_from_array) = match certificate_values.resolve_reference() {
        PhpValue::Array(value_array) => (
            value_array
                .iterate_entry_items()
                .map(|(_, item_value)| item_value.clone())
                .collect::<Vec<PhpValue>>(),
            true,
        ),
        single_value => (vec![single_value], false),
    };
    for item_value in value_items {
        let Some(certificate_holder) = read_certificate_value(
            native_context,
            &item_value,
            argument_number,
            is_from_array,
            option_name,
        )?
        else {
            return Ok(Some(certificate_stack));
        };
        let Some(mut owned_certificate) = certificate_holder.take_owned() else {
            store_errors();
            return Ok(Some(certificate_stack));
        };
        // SAFETY: the stack takes the certificate.
        if unsafe {
            ssl::OPENSSL_sk_push(
                certificate_stack.get_pointer(),
                owned_certificate.get_pointer().cast(),
            )
        } <= 0
        {
            store_errors();
            return Ok(None);
        }
        owned_certificate.take_pointer();
    }
    Ok(Some(certificate_stack))
}

/// Writes the extra S/MIME headers as php-src does with `BIO_printf()`.
fn write_header_lines(
    native_context: &mut dyn NativeContext,
    output_bio: *mut ssl::BIO,
    header_array: &PhpArray,
) -> Result<bool, NativeError> {
    let header_items: Vec<(ArrayKey, PhpValue)> = header_array
        .iterate_entry_items()
        .map(|(header_key, header_value)| (header_key, header_value.clone()))
        .collect();
    for (header_key, header_value) in header_items {
        let header_text = native_context.convert_to_string(&header_value.resolve_reference())?;
        let mut line_bytes = Vec::new();
        if let ArrayKey::String(header_name) = header_key {
            line_bytes.extend_from_slice(make_c_text(header_name.get_byte_slice()).as_bytes());
            line_bytes.extend_from_slice(b": ");
        }
        line_bytes.extend_from_slice(make_c_text(header_text.get_byte_slice()).as_bytes());
        line_bytes.push(b'\n');
        // SAFETY: plain OpenSSL call.
        if unsafe {
            ssl::BIO_write(
                output_bio,
                line_bytes.as_ptr().cast(),
                line_bytes.len() as c_int,
            )
        } < 0
        {
            store_errors();
            return Ok(false);
        }
    }
    Ok(true)
}

/// `BIO_reset()` of the input file, with a file BIO's result (`fseek()`'s
/// 0 on success): the input is a memory BIO here, which returns 1.
fn reset_bio(bio_pointer: *mut ssl::BIO) -> i64 {
    // SAFETY: plain OpenSSL call.
    let reset_result =
        unsafe { ssl::BIO_ctrl(bio_pointer, ssl::BIO_CTRL_RESET, 0, std::ptr::null_mut()) };
    if reset_result > 0 { 0 } else { -1 }
}

/// The array of a `?array` parameter.
fn read_optional_array(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> Option<PhpArray> {
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Array(value_array) => Some(value_array),
        _ => None,
    }
}

/// The friendly name and extra certificates of a PKCS#12 export.
type Pkcs12Options = (Option<std::ffi::CString>, Option<OwnedCertificateStack>);

/// A PKCS#12 and the file to write it to.
type MadePkcs12 = (OwnedPkcs12, Option<Vec<u8>>);

/// php-src's PKCS#12 export options: `friendly_name` and `extracerts`.
fn read_pkcs12_options(
    native_context: &mut dyn NativeContext,
    option_array: Option<&PhpArray>,
) -> Result<Option<Pkcs12Options>, NativeError> {
    let friendly_name = match option_array
        .and_then(|option_array| find_named_value(option_array, "friendly_name"))
    {
        Some(PhpValue::String(friendly_name)) => Some(make_c_text(friendly_name.get_byte_slice())),
        _ => None,
    };
    let mut extra_certificates = None;
    if let Some(extra_value) =
        option_array.and_then(|option_array| find_named_value(option_array, "extracerts"))
    {
        extra_certificates =
            collect_certificate_stack(native_context, &extra_value, 5, Some("extracerts"))?;
        if extra_certificates.is_none() {
            return Ok(None);
        }
    }
    Ok(Some((friendly_name, extra_certificates)))
}

/// What both PKCS#12 exports share: the PKCS12, after php-src's checks.
fn make_pkcs12(
    native_context: &mut dyn NativeContext,
    is_to_file: bool,
) -> Result<Option<MadePkcs12>, NativeError> {
    let output_path = if is_to_file {
        Some(read_path_parameter(native_context, 1)?)
    } else {
        None
    };
    let passphrase_text = make_c_text(&read_bytes_parameter(native_context, 3));
    let option_array = read_optional_array(native_context, 4);
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(None);
    };
    let key_value = native_context.read_argument(2);
    let Some(private_key) = read_key_value(native_context, &key_value, false, Some(b""), 3)? else {
        if !has_pending_error() {
            native_context.report_warning("Cannot get private key from parameter 3");
        }
        return Ok(None);
    };
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::X509_check_private_key(certificate_holder.get_pointer(), private_key.get_pointer())
    } == 0
    {
        if is_to_file {
            store_errors();
        }
        native_context.report_warning("Private key does not correspond to cert");
        return Ok(None);
    }
    let mut file_path = None;
    if let Some(output_path) = &output_path {
        let Some(checked_path) =
            check_file_path(native_context, output_path, 2, false, false, None)?
        else {
            return Ok(None);
        };
        file_path = Some(checked_path);
    }
    let Some((friendly_name, extra_certificates)) =
        read_pkcs12_options(native_context, option_array.as_ref())?
    else {
        return Ok(None);
    };
    // SAFETY: plain OpenSSL call; PKCS12_create() copies what it keeps.
    let pkcs12_handle = OwnedPkcs12::create_from(unsafe {
        ssl::PKCS12_create(
            passphrase_text.as_ptr(),
            friendly_name
                .as_ref()
                .map_or(std::ptr::null(), |friendly_name| friendly_name.as_ptr()),
            private_key.get_pointer(),
            certificate_holder.get_pointer(),
            extra_certificates
                .as_ref()
                .map_or(std::ptr::null_mut(), OwnedCertificateStack::get_pointer),
            0,
            0,
            0,
            0,
            0,
        )
    });
    if pkcs12_handle.is_null() {
        store_errors();
        return Ok(None);
    }
    Ok(Some((pkcs12_handle, file_path)))
}

/// `openssl_pkcs12_export_to_file()`.
pub(crate) fn run_openssl_pkcs12_export_to_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let Some((pkcs12_handle, Some(file_path))) = make_pkcs12(native_context, true)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_output_file(native_context, &file_path) else {
        store_errors();
        native_context.report_warning(&format!(
            "Error opening file {}",
            String::from_utf8_lossy(&file_path)
        ));
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    if unsafe { ssl::i2d_PKCS12_bio(output_file.get_pointer(), pkcs12_handle.get_pointer()) } == 0 {
        store_errors();
        native_context.report_warning(&format!(
            "Error writing to file {}",
            String::from_utf8_lossy(&file_path)
        ));
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `openssl_pkcs12_export()`.
pub(crate) fn run_openssl_pkcs12_export(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let Some((pkcs12_handle, _)) = make_pkcs12(native_context, false)? else {
        return Ok(PhpValue::Bool(false));
    };
    let output_bio = create_memory_bio();
    // SAFETY: plain OpenSSL call.
    if output_bio.is_null()
        || unsafe { ssl::i2d_PKCS12_bio(output_bio.get_pointer(), pkcs12_handle.get_pointer()) }
            == 0
    {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    native_context.write_reference_argument(
        1,
        make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
    );
    Ok(PhpValue::Bool(true))
}

/// `openssl_pkcs12_read()`.
pub(crate) fn run_openssl_pkcs12_read(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let pkcs12_bytes = read_bytes_parameter(native_context, 0);
    let passphrase_text = make_c_text(&read_bytes_parameter(native_context, 2));
    check_int_length(native_context, pkcs12_bytes.len(), "pkcs12", 1)?;
    let input_bio = create_memory_bio();
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if ssl::BIO_write(
            input_bio.get_pointer(),
            pkcs12_bytes.as_ptr().cast(),
            pkcs12_bytes.len() as c_int,
        ) <= 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let mut pkcs12_pointer: *mut ssl::PKCS12 = std::ptr::null_mut();
        let mut key_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
        let mut certificate_pointer: *mut ssl::X509 = std::ptr::null_mut();
        let mut ca_stack: *mut ssl::OPENSSL_STACK = std::ptr::null_mut();
        let is_parsed = !ssl::d2i_PKCS12_bio(input_bio.get_pointer(), &raw mut pkcs12_pointer)
            .is_null()
            && ssl::PKCS12_parse(
                pkcs12_pointer,
                passphrase_text.as_ptr(),
                &raw mut key_pointer,
                &raw mut certificate_pointer,
                &raw mut ca_stack,
            ) != 0;
        let _pkcs12_handle = OwnedPkcs12::create_from(pkcs12_pointer);
        let key_handle = crate::openssl_support::OwnedKey::create_from(key_pointer);
        let certificate_handle =
            crate::openssl_support::OwnedCertificate::create_from(certificate_pointer);
        let ca_handle = OwnedCertificateStack::create_from(ca_stack);
        if !is_parsed {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let mut result_array = PhpArray::create_empty();
        if !certificate_handle.is_null() {
            match write_certificate_pem(certificate_handle.get_pointer()) {
                Some(certificate_pem) => crate::openssl_support::set_named_value(
                    &mut result_array,
                    b"cert",
                    make_bytes_value(certificate_pem),
                ),
                None => store_errors(),
            }
        }
        if !key_handle.is_null() {
            let output_bio = create_memory_bio();
            if !output_bio.is_null()
                && ssl::PEM_write_bio_PrivateKey(
                    output_bio.get_pointer(),
                    key_handle.get_pointer(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    None,
                    std::ptr::null_mut(),
                ) != 0
            {
                crate::openssl_support::set_named_value(
                    &mut result_array,
                    b"pkey",
                    make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
                );
            } else {
                store_errors();
            }
        }
        if !ca_handle.is_null() {
            let certificate_count = ssl::OPENSSL_sk_num(ca_handle.get_pointer());
            if certificate_count > 0 {
                let mut extra_array = PhpArray::create_empty();
                for certificate_index in 0..certificate_count {
                    let popped_pointer =
                        ssl::OPENSSL_sk_pop(ca_handle.get_pointer()).cast::<ssl::X509>();
                    if popped_pointer.is_null() {
                        break;
                    }
                    let popped_certificate =
                        crate::openssl_support::OwnedCertificate::create_from(popped_pointer);
                    if let Some(certificate_pem) =
                        write_certificate_pem(popped_certificate.get_pointer())
                    {
                        extra_array.set_value(
                            ArrayKey::Int(i64::from(certificate_index)),
                            make_bytes_value(certificate_pem),
                        );
                    }
                }
                crate::openssl_support::set_named_value(
                    &mut result_array,
                    b"extracerts",
                    PhpValue::Array(extra_array),
                );
            }
        }
        native_context.write_reference_argument(1, PhpValue::Array(result_array));
    }
    Ok(PhpValue::Bool(true))
}

/// The certificates of a PKCS#7 or CMS file's signers, written as PEM.
fn write_signer_file(
    native_context: &mut dyn NativeContext,
    signer_file: &OutputFile,
    signer_stack: *mut ssl::OPENSSL_STACK,
) -> bool {
    let mut is_written = true;
    // SAFETY: plain OpenSSL calls on a valid stack.
    unsafe {
        for signer_index in 0..ssl::OPENSSL_sk_num(signer_stack) {
            let signer_pointer =
                ssl::OPENSSL_sk_value(signer_stack, signer_index).cast::<ssl::X509>();
            if ssl::PEM_write_bio_X509(signer_file.get_pointer(), signer_pointer) == 0 {
                store_errors();
                is_written = false;
                native_context.report_warning(&format!("Failed to write signer {signer_index}"));
            }
        }
    }
    is_written
}

/// `openssl_pkcs7_verify()`.
pub(crate) fn run_openssl_pkcs7_verify(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let flag_bits = native_context.read_int_argument(1) & !i64::from(ssl::PKCS7_DETACHED);
    let signer_path = read_optional_path_parameter(native_context, 2)?;
    let ca_info = native_context.read_array_argument(3);
    let untrusted_path = read_optional_path_parameter(native_context, 4)?;
    let content_path = read_optional_path_parameter(native_context, 5)?;
    let pkcs7_path = read_optional_path_parameter(native_context, 6)?;
    let mut extra_certificates = None;
    if let Some(untrusted_path) = &untrusted_path {
        extra_certificates = load_certificate_file(native_context, untrusted_path, 5)?;
        if extra_certificates.is_none() {
            return Ok(PhpValue::Int(-1));
        }
    }
    let Some(verify_store) = setup_verify_store(native_context, Some(&ca_info), 4)? else {
        return Ok(PhpValue::Int(-1));
    };
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        return Ok(PhpValue::Int(-1));
    };
    let mut content_bio_pointer: *mut ssl::BIO = std::ptr::null_mut();
    // SAFETY: plain OpenSSL call.
    let pkcs7_handle = OwnedPkcs7::create_from(unsafe {
        ssl::SMIME_read_PKCS7(input_bio.get_pointer(), &raw mut content_bio_pointer)
    });
    let content_bio = OwnedBio::create_from(content_bio_pointer);
    if pkcs7_handle.is_null() {
        store_errors();
        return Ok(PhpValue::Int(-1));
    }
    let mut content_file = None;
    if let Some(content_path) = &content_path {
        content_file = open_checked_output_file(native_context, content_path, 6)?;
        if content_file.is_none() {
            return Ok(PhpValue::Int(-1));
        }
    }
    let mut pkcs7_file = None;
    if let Some(pkcs7_path) = &pkcs7_path {
        pkcs7_file = open_checked_output_file(native_context, pkcs7_path, 7)?;
        if pkcs7_file.is_none() {
            return Ok(PhpValue::Int(-1));
        }
    }
    let extra_pointer = extra_certificates
        .as_ref()
        .map_or(std::ptr::null_mut(), OwnedCertificateStack::get_pointer);
    // SAFETY: plain OpenSSL call.
    let is_verified = unsafe {
        ssl::PKCS7_verify(
            pkcs7_handle.get_pointer(),
            extra_pointer,
            verify_store.get_pointer(),
            content_bio.get_pointer(),
            content_file
                .as_ref()
                .map_or(std::ptr::null_mut(), OutputFile::get_pointer),
            flag_bits as c_int,
        )
    } != 0;
    if !is_verified {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    let mut return_value = PhpValue::Bool(true);
    if let Some(signer_path) = &signer_path {
        match open_checked_output_file(native_context, signer_path, 3)? {
            Some(signer_file) => {
                // SAFETY: plain OpenSSL call.
                let signer_stack = unsafe {
                    ssl::PKCS7_get0_signers(
                        pkcs7_handle.get_pointer(),
                        extra_pointer,
                        flag_bits as c_int,
                    )
                };
                if signer_stack.is_null() {
                    return_value = PhpValue::Int(-1);
                    store_errors();
                } else {
                    if !write_signer_file(native_context, &signer_file, signer_stack) {
                        return_value = PhpValue::Int(-1);
                    }
                    // SAFETY: the stack is freed, not its certificates.
                    unsafe { ssl::OPENSSL_sk_free(signer_stack) };
                }
            }
            None => {
                native_context.report_warning(&format!(
                    "Signature OK, but cannot open {} for writing",
                    String::from_utf8_lossy(signer_path)
                ));
                return_value = PhpValue::Int(-1);
            }
        }
        if let Some(pkcs7_file) = &pkcs7_file
            // SAFETY: plain OpenSSL call.
            && unsafe { ssl::PEM_write_bio_PKCS7(pkcs7_file.get_pointer(), pkcs7_handle.get_pointer()) } == 0
        {
            native_context.report_warning("Failed to write PKCS7 to file");
            store_errors();
            return_value = PhpValue::Bool(false);
        }
    }
    Ok(return_value)
}

/// The recipients' certificates of `openssl_pkcs7_encrypt()` and
/// `openssl_cms_encrypt()`.
fn collect_recipient_certificates(
    native_context: &mut dyn NativeContext,
    certificate_value: &PhpValue,
) -> Result<Option<OwnedCertificateStack>, NativeError> {
    // SAFETY: plain OpenSSL call.
    let certificate_stack =
        OwnedCertificateStack::create_from(unsafe { ssl::OPENSSL_sk_new_null() });
    if certificate_stack.is_null() {
        return Ok(None);
    }
    let (value_items, is_from_array) = match certificate_value.resolve_reference() {
        PhpValue::Array(value_array) => (
            value_array
                .iterate_entry_items()
                .map(|(_, item_value)| item_value.clone())
                .collect::<Vec<PhpValue>>(),
            true,
        ),
        single_value => (vec![single_value], false),
    };
    for item_value in value_items {
        let Some(certificate_holder) =
            read_certificate_value(native_context, &item_value, 3, is_from_array, None)?
        else {
            return Ok(None);
        };
        let Some(mut owned_certificate) = certificate_holder.take_owned() else {
            store_errors();
            return Ok(None);
        };
        // SAFETY: the stack takes the certificate.
        if unsafe {
            ssl::OPENSSL_sk_push(
                certificate_stack.get_pointer(),
                owned_certificate.get_pointer().cast(),
            )
        } <= 0
        {
            store_errors();
            return Ok(None);
        }
        owned_certificate.take_pointer();
    }
    Ok(Some(certificate_stack))
}

/// `openssl_pkcs7_encrypt()`.
pub(crate) fn run_openssl_pkcs7_encrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let output_path = read_path_parameter(native_context, 1)?;
    let certificate_value = native_context.read_argument(2);
    let header_array = read_optional_array(native_context, 3);
    let flag_bits = native_context.read_int_argument(4);
    let cipher_number = if native_context.is_argument_passed(5) {
        native_context.read_int_argument(5)
    } else {
        DEFAULT_CIPHER_NUMBER
    };
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_checked_output_file(native_context, &output_path, 2)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(recipient_stack) = collect_recipient_certificates(native_context, &certificate_value)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let cipher_handle = find_cipher_by_algorithm(native_context, cipher_number);
    if cipher_handle.is_null() {
        native_context.report_warning("Failed to get cipher");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let pkcs7_handle = OwnedPkcs7::create_from(unsafe {
        ssl::PKCS7_encrypt(
            recipient_stack.get_pointer(),
            input_bio.get_pointer(),
            cipher_handle.get_pointer(),
            flag_bits as c_int,
        )
    });
    if pkcs7_handle.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    if let Some(header_array) = &header_array
        && !write_header_lines(native_context, output_file.get_pointer(), header_array)?
    {
        return Ok(PhpValue::Bool(false));
    }
    reset_bio(input_bio.get_pointer());
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::SMIME_write_PKCS7(
            output_file.get_pointer(),
            pkcs7_handle.get_pointer(),
            input_bio.get_pointer(),
            flag_bits as c_int,
        )
    } == 0
    {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// The certificates and CRLs of a stack pair, as PEM, in a list.
fn write_certificate_list(
    certificate_stack: *mut ssl::OPENSSL_STACK,
    crl_stack: *mut ssl::OPENSSL_STACK,
) -> PhpArray {
    let mut pem_list = PhpArray::create_empty();
    // SAFETY: plain OpenSSL calls on valid stacks.
    unsafe {
        if !certificate_stack.is_null() {
            for certificate_index in 0..ssl::OPENSSL_sk_num(certificate_stack) {
                let certificate_pointer =
                    ssl::OPENSSL_sk_value(certificate_stack, certificate_index).cast();
                if let Some(certificate_pem) = write_certificate_pem(certificate_pointer) {
                    let _ = pem_list.push_value(make_bytes_value(certificate_pem));
                }
            }
        }
        if !crl_stack.is_null() {
            for crl_index in 0..ssl::OPENSSL_sk_num(crl_stack) {
                let crl_pointer =
                    ssl::OPENSSL_sk_value(crl_stack, crl_index).cast::<ssl::X509_CRL>();
                let output_bio = create_memory_bio();
                if !output_bio.is_null()
                    && ssl::PEM_write_bio_X509_CRL(output_bio.get_pointer(), crl_pointer) != 0
                {
                    let _ = pem_list
                        .push_value(make_bytes_value(read_bio_bytes(output_bio.get_pointer())));
                }
            }
        }
    }
    pem_list
}

/// `openssl_pkcs7_read()`.
pub(crate) fn run_openssl_pkcs7_read(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let pkcs7_bytes = read_bytes_parameter(native_context, 0);
    check_int_length(native_context, pkcs7_bytes.len(), "p7b", 1)?;
    let input_bio = create_memory_bio();
    if input_bio.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let library_context = get_library_context(native_context);
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if ssl::BIO_write(
            input_bio.get_pointer(),
            pkcs7_bytes.as_ptr().cast(),
            pkcs7_bytes.len() as c_int,
        ) <= 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let mut pkcs7_pointer = ssl::PKCS7_new_ex(library_context, std::ptr::null());
        if !pkcs7_pointer.is_null()
            && ssl::PEM_read_bio_PKCS7(
                input_bio.get_pointer(),
                &raw mut pkcs7_pointer,
                None,
                std::ptr::null_mut(),
            )
            .is_null()
        {
            ssl::PKCS7_free(pkcs7_pointer);
            pkcs7_pointer = std::ptr::null_mut();
        }
        let pkcs7_handle = OwnedPkcs7::create_from(pkcs7_pointer);
        if pkcs7_handle.is_null() {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let pem_list = write_certificate_list(
            ssl::nphp_openssl_get_pkcs7_certs(pkcs7_handle.get_pointer()),
            ssl::nphp_openssl_get_pkcs7_crls(pkcs7_handle.get_pointer()),
        );
        native_context.write_reference_argument(1, PhpValue::Array(pem_list));
    }
    Ok(PhpValue::Bool(true))
}

/// `openssl_pkcs7_sign()`.
pub(crate) fn run_openssl_pkcs7_sign(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let output_path = read_path_parameter(native_context, 1)?;
    let header_array = read_optional_array(native_context, 4);
    let flag_bits = if native_context.is_argument_passed(5) {
        native_context.read_int_argument(5)
    } else {
        i64::from(ssl::PKCS7_DETACHED)
    };
    let extra_path = read_optional_path_parameter(native_context, 6)?;
    let mut extra_certificates = None;
    if let Some(extra_path) = &extra_path {
        extra_certificates = load_certificate_file(native_context, extra_path, 7)?;
        if extra_certificates.is_none() {
            return Ok(PhpValue::Bool(false));
        }
    }
    let key_value = native_context.read_argument(3);
    let Some(private_key) = read_key_value(native_context, &key_value, false, Some(b""), 4)? else {
        if !has_pending_error() {
            native_context.report_warning("Error getting private key");
        }
        return Ok(PhpValue::Bool(false));
    };
    let certificate_value = native_context.read_argument(2);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 3)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        native_context.report_warning(&format!(
            "Error opening input file {}!",
            String::from_utf8_lossy(&input_path)
        ));
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_checked_output_file(native_context, &output_path, 2)? else {
        native_context.report_warning(&format!(
            "Error opening output file {}!",
            String::from_utf8_lossy(&output_path)
        ));
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    let pkcs7_handle = OwnedPkcs7::create_from(unsafe {
        ssl::PKCS7_sign(
            certificate_holder.get_pointer(),
            private_key.get_pointer(),
            extra_certificates
                .as_ref()
                .map_or(std::ptr::null_mut(), OwnedCertificateStack::get_pointer),
            input_bio.get_pointer(),
            flag_bits as c_int,
        )
    });
    if pkcs7_handle.is_null() {
        store_errors();
        native_context.report_warning("Error creating PKCS7 structure!");
        return Ok(PhpValue::Bool(false));
    }
    reset_bio(input_bio.get_pointer());
    if let Some(header_array) = &header_array
        && !write_header_lines(native_context, output_file.get_pointer(), header_array)?
    {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::SMIME_write_PKCS7(
            output_file.get_pointer(),
            pkcs7_handle.get_pointer(),
            input_bio.get_pointer(),
            flag_bits as c_int,
        )
    } == 0
    {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// The recipient's certificate and key of the `*_decrypt()` functions.
fn read_recipient(
    native_context: &mut dyn NativeContext,
    key_argument_number: u32,
) -> Result<
    Option<(
        crate::openssl_support::CertificateHolder,
        crate::openssl_support::OwnedKey,
    )>,
    NativeError,
> {
    let certificate_value = native_context.read_argument(2);
    let Some(certificate_holder) =
        read_certificate_value(native_context, &certificate_value, 3, false, None)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(None);
    };
    let key_value = match native_context.read_argument(3).resolve_reference() {
        PhpValue::Null => certificate_value,
        key_value => key_value,
    };
    let Some(private_key) = read_key_value(
        native_context,
        &key_value,
        false,
        Some(b""),
        key_argument_number,
    )?
    else {
        if !has_pending_error() {
            native_context.report_warning("Unable to get private key");
        }
        return Ok(None);
    };
    Ok(Some((certificate_holder, private_key)))
}

/// `openssl_pkcs7_decrypt()`.
pub(crate) fn run_openssl_pkcs7_decrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let output_path = read_path_parameter(native_context, 1)?;
    let Some((certificate_holder, private_key)) = read_recipient(native_context, 4)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_checked_output_file(native_context, &output_path, 2)? else {
        return Ok(PhpValue::Bool(false));
    };
    let mut content_bio_pointer: *mut ssl::BIO = std::ptr::null_mut();
    // SAFETY: plain OpenSSL calls.
    unsafe {
        let pkcs7_handle = OwnedPkcs7::create_from(ssl::SMIME_read_PKCS7(
            input_bio.get_pointer(),
            &raw mut content_bio_pointer,
        ));
        let _content_bio = OwnedBio::create_from(content_bio_pointer);
        if pkcs7_handle.is_null() {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::PKCS7_decrypt(
            pkcs7_handle.get_pointer(),
            private_key.get_pointer(),
            certificate_holder.get_pointer(),
            output_file.get_pointer(),
            ssl::PKCS7_DETACHED,
        ) != 0
        {
            return Ok(PhpValue::Bool(true));
        }
    }
    store_errors();
    Ok(PhpValue::Bool(false))
}

/// php-src's `php_openssl_pem_read_bio_cms()`, `php_openssl_d2i_bio_cms()`
/// and `php_openssl_smime_read_cms()`.
fn read_cms(
    library_context: *mut ssl::OSSL_LIB_CTX,
    bio_pointer: *mut ssl::BIO,
    encoding_number: i64,
    content_bio: Option<&mut *mut ssl::BIO>,
) -> OwnedCms {
    // SAFETY: plain OpenSSL calls.
    unsafe {
        let mut cms_pointer = ssl::CMS_ContentInfo_new_ex(library_context, std::ptr::null());
        if cms_pointer.is_null() {
            return OwnedCms::create_from(cms_pointer);
        }
        let read_pointer = match encoding_number {
            ENCODING_PEM => ssl::PEM_read_bio_CMS(
                bio_pointer,
                &raw mut cms_pointer,
                None,
                std::ptr::null_mut(),
            ),
            ENCODING_DER => ssl::d2i_CMS_bio(bio_pointer, &raw mut cms_pointer),
            _ => ssl::SMIME_read_CMS_ex(
                bio_pointer,
                0,
                content_bio.map_or(std::ptr::null_mut(), |content_bio| {
                    content_bio as *mut *mut ssl::BIO
                }),
                &raw mut cms_pointer,
            ),
        };
        if read_pointer.is_null() {
            ssl::CMS_ContentInfo_free(cms_pointer);
            return OwnedCms::create_from(std::ptr::null_mut());
        }
        OwnedCms::create_from(cms_pointer)
    }
}

/// `openssl_cms_verify()`.
pub(crate) fn run_openssl_cms_verify(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let flag_bits = native_context.read_int_argument(1);
    let signer_path = read_optional_path_parameter(native_context, 2)?;
    let ca_info = native_context.read_array_argument(3);
    let untrusted_path = read_optional_path_parameter(native_context, 4)?;
    let content_path = read_optional_path_parameter(native_context, 5)?;
    let pkcs7_path = read_optional_path_parameter(native_context, 6)?;
    let signature_path = read_optional_path_parameter(native_context, 7)?;
    let encoding_number = native_context.read_int_argument(8);
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    let mut signature_bio = None;
    if let Some(signature_path) = &signature_path
        && flag_bits & i64::from(ssl::CMS_DETACHED) != 0
    {
        if encoding_number == ENCODING_SMIME {
            native_context.report_warning("Detached signatures not possible with S/MIME encoding");
            return Ok(PhpValue::Bool(false));
        }
        signature_bio = open_checked_input_file(native_context, signature_path, 1)?;
        if signature_bio.is_none() {
            return Ok(PhpValue::Bool(false));
        }
    }
    let signature_pointer = signature_bio
        .as_ref()
        .map_or(input_bio.get_pointer(), InputBio::get_pointer);
    let library_context = get_library_context(native_context);
    let mut content_pointer: *mut ssl::BIO = std::ptr::null_mut();
    let mut smime_content: Option<OwnedBio> = None;
    let cms_handle = match encoding_number {
        ENCODING_PEM | ENCODING_DER => {
            content_pointer = input_bio.get_pointer();
            read_cms(library_context, signature_pointer, encoding_number, None)
        }
        ENCODING_SMIME => {
            let cms_handle = read_cms(
                library_context,
                signature_pointer,
                encoding_number,
                Some(&mut content_pointer),
            );
            smime_content = Some(OwnedBio::create_from(content_pointer));
            cms_handle
        }
        _ => {
            native_context.report_warning("Unknown encoding");
            return Ok(PhpValue::Bool(false));
        }
    };
    if cms_handle.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    if encoding_number != ENCODING_SMIME && flag_bits & i64::from(ssl::CMS_DETACHED) == 0 {
        content_pointer = std::ptr::null_mut();
    }
    let mut extra_certificates = None;
    if let Some(untrusted_path) = &untrusted_path {
        extra_certificates = load_certificate_file(native_context, untrusted_path, 5)?;
        if extra_certificates.is_none() {
            return Ok(PhpValue::Bool(false));
        }
    }
    let Some(verify_store) = setup_verify_store(native_context, Some(&ca_info), 4)? else {
        return Ok(PhpValue::Bool(false));
    };
    let mut content_file = None;
    if let Some(content_path) = &content_path {
        content_file = open_checked_output_file(native_context, content_path, 6)?;
        if content_file.is_none() {
            return Ok(PhpValue::Bool(false));
        }
    }
    let mut pkcs7_file = None;
    if let Some(pkcs7_path) = &pkcs7_path {
        pkcs7_file = open_checked_output_file(native_context, pkcs7_path, 7)?;
        if pkcs7_file.is_none() {
            return Ok(PhpValue::Bool(false));
        }
    }
    // SAFETY: plain OpenSSL call.
    let is_verified = unsafe {
        ssl::CMS_verify(
            cms_handle.get_pointer(),
            extra_certificates
                .as_ref()
                .map_or(std::ptr::null_mut(), OwnedCertificateStack::get_pointer),
            verify_store.get_pointer(),
            content_pointer,
            content_file
                .as_ref()
                .map_or(std::ptr::null_mut(), OutputFile::get_pointer),
            flag_bits as c_uint,
        )
    } != 0;
    drop(smime_content);
    if !is_verified {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    let mut is_successful = true;
    if let Some(signer_path) = &signer_path {
        match open_checked_output_file(native_context, signer_path, 3)? {
            Some(signer_file) => {
                // SAFETY: plain OpenSSL call.
                let signer_stack = unsafe { ssl::CMS_get0_signers(cms_handle.get_pointer()) };
                if signer_stack.is_null() {
                    is_successful = false;
                    store_errors();
                } else {
                    if !write_signer_file(native_context, &signer_file, signer_stack) {
                        is_successful = false;
                    }
                    // SAFETY: the stack is freed, not its certificates.
                    unsafe { ssl::OPENSSL_sk_free(signer_stack) };
                }
            }
            None => {
                native_context.report_warning(&format!(
                    "Signature OK, but cannot open {} for writing",
                    String::from_utf8_lossy(signer_path)
                ));
                is_successful = false;
            }
        }
        if let Some(pkcs7_file) = &pkcs7_file
            // SAFETY: plain OpenSSL call.
            && unsafe { ssl::PEM_write_bio_CMS(pkcs7_file.get_pointer(), cms_handle.get_pointer()) } == 0
        {
            native_context.report_warning("Failed to write CMS to file");
            store_errors();
            is_successful = false;
        }
    }
    Ok(PhpValue::Bool(is_successful))
}

/// Writes a CMS structure in an encoding, as `openssl_cms_encrypt()` and
/// `openssl_cms_sign()` do.
fn write_cms(
    native_context: &mut dyn NativeContext,
    output_pointer: *mut ssl::BIO,
    cms_pointer: *mut ssl::CMS_ContentInfo,
    input_pointer: *mut ssl::BIO,
    flag_bits: i64,
    encoding_number: i64,
) -> bool {
    let needs_final =
        flag_bits & i64::from(ssl::CMS_PARTIAL) != 0 && flag_bits & i64::from(ssl::CMS_STREAM) == 0;
    // SAFETY: plain OpenSSL calls on valid handles.
    unsafe {
        let is_written = match encoding_number {
            ENCODING_SMIME => {
                ssl::SMIME_write_CMS(
                    output_pointer,
                    cms_pointer,
                    input_pointer,
                    flag_bits as c_int,
                ) != 0
            }
            ENCODING_DER | ENCODING_PEM => {
                if needs_final
                    && ssl::CMS_final(
                        cms_pointer,
                        input_pointer,
                        std::ptr::null_mut(),
                        flag_bits as c_uint,
                    ) != 1
                {
                    false
                } else if encoding_number == ENCODING_DER {
                    ssl::i2d_CMS_bio(output_pointer, cms_pointer) == 1
                } else if flag_bits & i64::from(ssl::CMS_STREAM) != 0 {
                    ssl::PEM_write_bio_CMS_stream(
                        output_pointer,
                        cms_pointer,
                        input_pointer,
                        flag_bits as c_int,
                    ) != 0
                } else {
                    ssl::PEM_write_bio_CMS(output_pointer, cms_pointer) != 0
                }
            }
            _ => {
                native_context.report_warning("Unknown OPENSSL encoding");
                return false;
            }
        };
        if !is_written {
            store_errors();
        }
        is_written
    }
}

/// `openssl_cms_encrypt()`.
pub(crate) fn run_openssl_cms_encrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let output_path = read_path_parameter(native_context, 1)?;
    let certificate_value = native_context.read_argument(2);
    let header_array = read_optional_array(native_context, 3);
    let flag_bits = native_context.read_int_argument(4);
    let encoding_number = native_context.read_int_argument(5);
    let cipher_value = native_context.read_argument(6).resolve_reference();
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_checked_output_file(native_context, &output_path, 2)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(recipient_stack) = collect_recipient_certificates(native_context, &certificate_value)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let cipher_handle = match &cipher_value {
        PhpValue::String(cipher_name) => {
            find_cipher_by_name(native_context, cipher_name.get_byte_slice())
        }
        PhpValue::Int(cipher_number) => find_cipher_by_algorithm(native_context, *cipher_number),
        _ => find_cipher_by_algorithm(native_context, DEFAULT_CIPHER_NUMBER),
    };
    if cipher_handle.is_null() {
        native_context.report_warning("Failed to get cipher");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let cms_handle = OwnedCms::create_from(unsafe {
        ssl::CMS_encrypt(
            recipient_stack.get_pointer(),
            input_bio.get_pointer(),
            cipher_handle.get_pointer(),
            flag_bits as c_uint,
        )
    });
    if cms_handle.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    if let Some(header_array) = &header_array
        && encoding_number == ENCODING_SMIME
        && !write_header_lines(native_context, output_file.get_pointer(), header_array)?
    {
        return Ok(PhpValue::Bool(false));
    }
    reset_bio(input_bio.get_pointer());
    Ok(PhpValue::Bool(write_cms(
        native_context,
        output_file.get_pointer(),
        cms_handle.get_pointer(),
        input_bio.get_pointer(),
        flag_bits,
        encoding_number,
    )))
}

/// `openssl_cms_read()`.
pub(crate) fn run_openssl_cms_read(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let cms_bytes = read_bytes_parameter(native_context, 0);
    check_int_length(native_context, cms_bytes.len(), "p7b", 1)?;
    let input_bio = create_memory_bio();
    if input_bio.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    let library_context = get_library_context(native_context);
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if ssl::BIO_write(
            input_bio.get_pointer(),
            cms_bytes.as_ptr().cast(),
            cms_bytes.len() as c_int,
        ) <= 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let cms_handle = read_cms(library_context, input_bio.get_pointer(), ENCODING_PEM, None);
        if cms_handle.is_null() {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let (certificate_stack, crl_stack) =
            match ssl::OBJ_obj2nid(ssl::CMS_get0_type(cms_handle.get_pointer())) {
                ssl::NID_pkcs7_signed | ssl::NID_pkcs7_signedAndEnveloped => (
                    ssl::CMS_get1_certs(cms_handle.get_pointer()),
                    ssl::CMS_get1_crls(cms_handle.get_pointer()),
                ),
                _ => (std::ptr::null_mut(), std::ptr::null_mut()),
            };
        let _certificate_handle = OwnedCertificateStack::create_from(certificate_stack);
        let pem_list = write_certificate_list(certificate_stack, crl_stack);
        if !crl_stack.is_null() {
            loop {
                let crl_pointer = ssl::OPENSSL_sk_pop(crl_stack);
                if crl_pointer.is_null() {
                    break;
                }
                ssl::X509_CRL_free(crl_pointer.cast());
            }
            ssl::OPENSSL_sk_free(crl_stack);
        }
        native_context.write_reference_argument(1, PhpValue::Array(pem_list));
    }
    Ok(PhpValue::Bool(true))
}

/// `openssl_cms_sign()`.
pub(crate) fn run_openssl_cms_sign(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let output_path = read_path_parameter(native_context, 1)?;
    let header_array = read_optional_array(native_context, 4);
    let flag_bits = native_context.read_int_argument(5);
    let encoding_number = native_context.read_int_argument(6);
    let extra_path = read_optional_path_parameter(native_context, 7)?;
    let mut extra_certificates = None;
    if let Some(extra_path) = &extra_path {
        extra_certificates = load_certificate_file(native_context, extra_path, 8)?;
        if extra_certificates.is_none() {
            return Ok(PhpValue::Bool(false));
        }
    }
    let key_value = native_context.read_argument(3);
    let Some(private_key) = read_key_value(native_context, &key_value, false, Some(b""), 4)? else {
        if !has_pending_error() {
            native_context.report_warning("Error getting private key");
        }
        return Ok(PhpValue::Bool(false));
    };
    let certificate_value = native_context.read_argument(2);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 3)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    if encoding_number & ENCODING_SMIME != 0 && flag_bits & i64::from(ssl::CMS_DETACHED) != 0 {
        native_context.report_warning("Detached signatures not possible with S/MIME encoding");
        return Ok(PhpValue::Bool(false));
    }
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        native_context.report_warning(&format!(
            "Error opening input file {}!",
            String::from_utf8_lossy(&input_path)
        ));
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_checked_output_file(native_context, &output_path, 2)? else {
        native_context.report_warning(&format!(
            "Error opening output file {}!",
            String::from_utf8_lossy(&output_path)
        ));
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    let cms_handle = OwnedCms::create_from(unsafe {
        ssl::CMS_sign(
            certificate_holder.get_pointer(),
            private_key.get_pointer(),
            extra_certificates
                .as_ref()
                .map_or(std::ptr::null_mut(), OwnedCertificateStack::get_pointer),
            input_bio.get_pointer(),
            flag_bits as c_uint,
        )
    });
    if cms_handle.is_null() {
        store_errors();
        native_context.report_warning("Error creating CMS structure!");
        return Ok(PhpValue::Bool(false));
    }
    if reset_bio(input_bio.get_pointer()) != 0 {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    if let Some(header_array) = &header_array
        && encoding_number == ENCODING_SMIME
        && !write_header_lines(native_context, output_file.get_pointer(), header_array)?
    {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(write_cms(
        native_context,
        output_file.get_pointer(),
        cms_handle.get_pointer(),
        input_bio.get_pointer(),
        flag_bits,
        encoding_number,
    )))
}

/// `openssl_cms_decrypt()`.
pub(crate) fn run_openssl_cms_decrypt(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let input_path = read_path_parameter(native_context, 0)?;
    let output_path = read_path_parameter(native_context, 1)?;
    let encoding_number = native_context.read_int_argument(4);
    let has_key = !matches!(
        native_context.read_argument(3).resolve_reference(),
        PhpValue::Null
    );
    let Some((certificate_holder, private_key)) =
        read_recipient(native_context, if has_key { 4 } else { 3 })?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(input_bio) = open_checked_input_file(native_context, &input_path, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_checked_output_file(native_context, &output_path, 2)? else {
        return Ok(PhpValue::Bool(false));
    };
    if !matches!(
        encoding_number,
        ENCODING_DER | ENCODING_PEM | ENCODING_SMIME
    ) {
        return Err(crate::openssl_support::create_value_error(
            native_context,
            5,
            "must be an OPENSSL_ENCODING_* constant",
        ));
    }
    let library_context = get_library_context(native_context);
    let mut content_pointer: *mut ssl::BIO = std::ptr::null_mut();
    let cms_handle = read_cms(
        library_context,
        input_bio.get_pointer(),
        encoding_number,
        Some(&mut content_pointer),
    );
    let _content_bio = OwnedBio::create_from(content_pointer);
    if cms_handle.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::CMS_decrypt(
            cms_handle.get_pointer(),
            private_key.get_pointer(),
            certificate_holder.get_pointer(),
            std::ptr::null_mut(),
            output_file.get_pointer(),
            0,
        )
    } != 0
    {
        return Ok(PhpValue::Bool(true));
    }
    store_errors();
    Ok(PhpValue::Bool(false))
}

/// php-src's `php_openssl_spki_cleanup()`: the SPKAC without CR and LF,
/// with the length php-src passes on (the original less what was
/// removed, the copy ending at a NUL).
fn clean_spki_text(spki_bytes: &[u8]) -> Vec<u8> {
    let mut cleaned_bytes = Vec::with_capacity(spki_bytes.len());
    let mut removed_count = 0;
    for spki_byte in spki_bytes {
        if *spki_byte == 0 {
            break;
        }
        if *spki_byte == b'\n' || *spki_byte == b'\r' {
            removed_count += 1;
        } else {
            cleaned_bytes.push(*spki_byte);
        }
    }
    cleaned_bytes.resize(spki_bytes.len() - removed_count, 0);
    cleaned_bytes
}

/// The decoded SPKAC of the `openssl_spki_*()` functions.
fn decode_spki(native_context: &mut dyn NativeContext, decode_warning: &str) -> Option<OwnedSpki> {
    let spki_bytes = read_bytes_parameter(native_context, 0);
    let cleaned_bytes = clean_spki_text(&spki_bytes);
    if cleaned_bytes.is_empty() {
        native_context.report_warning("Invalid SPKAC");
        return None;
    }
    // SAFETY: plain OpenSSL call on the bytes.
    let spki_handle = OwnedSpki::create_from(unsafe {
        ssl::NETSCAPE_SPKI_b64_decode(cleaned_bytes.as_ptr().cast(), cleaned_bytes.len() as c_int)
    });
    if spki_handle.is_null() {
        store_errors();
        native_context.report_warning(decode_warning);
        return None;
    }
    Some(spki_handle)
}

/// `openssl_spki_new()`.
pub(crate) fn run_openssl_spki_new(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let challenge_bytes = read_bytes_parameter(native_context, 1);
    let algorithm_number = if native_context.is_argument_passed(2) {
        native_context.read_int_argument(2)
    } else {
        2
    };
    check_int_length(native_context, challenge_bytes.len(), "challenge", 2)?;
    let key_value = native_context.read_argument(0);
    let Some(private_key) =
        read_key_value(native_context, &key_value, false, Some(&challenge_bytes), 1)?
    else {
        if !has_pending_error() {
            native_context.report_warning("Unable to use supplied private key");
        }
        return Ok(PhpValue::Bool(false));
    };
    let digest_handle = find_digest_by_algorithm(native_context, algorithm_number);
    if digest_handle.is_null() {
        native_context.report_warning("Unknown digest algorithm");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL calls on valid handles.
    unsafe {
        let spki_handle = OwnedSpki::create_from(ssl::NETSCAPE_SPKI_new());
        if spki_handle.is_null() {
            store_errors();
            native_context.report_warning("Unable to create new SPKAC");
            return Ok(PhpValue::Bool(false));
        }
        if ssl::ASN1_STRING_set(
            ssl::nphp_openssl_get_spki_challenge(spki_handle.get_pointer()),
            challenge_bytes.as_ptr().cast(),
            challenge_bytes.len() as c_int,
        ) == 0
        {
            store_errors();
            native_context.report_warning("Unable to set challenge data");
            return Ok(PhpValue::Bool(false));
        }
        if ssl::NETSCAPE_SPKI_set_pubkey(spki_handle.get_pointer(), private_key.get_pointer()) == 0
        {
            store_errors();
            native_context.report_warning("Unable to embed public key");
            return Ok(PhpValue::Bool(false));
        }
        if ssl::NETSCAPE_SPKI_sign(
            spki_handle.get_pointer(),
            private_key.get_pointer(),
            digest_handle.get_pointer(),
        ) == 0
        {
            store_errors();
            native_context.report_warning("Unable to sign with specified digest algorithm");
            return Ok(PhpValue::Bool(false));
        }
        let Some(encoded_text) = crate::openssl_support::take_openssl_text(
            ssl::NETSCAPE_SPKI_b64_encode(spki_handle.get_pointer()),
        ) else {
            store_errors();
            native_context.report_warning("Unable to encode SPKAC");
            return Ok(PhpValue::Bool(false));
        };
        let mut spkac_text = b"SPKAC=".to_vec();
        spkac_text.extend_from_slice(&encoded_text);
        Ok(make_bytes_value(spkac_text))
    }
}

/// `openssl_spki_verify()`.
pub(crate) fn run_openssl_spki_verify(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let mut verify_result = 0;
    if let Some(spki_handle) = decode_spki(native_context, "Unable to decode supplied SPKAC") {
        // SAFETY: plain OpenSSL calls on a valid SPKAC.
        unsafe {
            let public_key = crate::openssl_support::OwnedKey::create_from(ssl::X509_PUBKEY_get(
                ssl::nphp_openssl_get_spki_pubkey(spki_handle.get_pointer()),
            ));
            if public_key.is_null() {
                store_errors();
                native_context.report_warning("Unable to acquire signed public key");
            } else {
                verify_result =
                    ssl::NETSCAPE_SPKI_verify(spki_handle.get_pointer(), public_key.get_pointer());
            }
        }
    }
    if verify_result > 0 {
        return Ok(PhpValue::Bool(true));
    }
    store_errors();
    Ok(PhpValue::Bool(false))
}

/// `openssl_spki_export()`.
pub(crate) fn run_openssl_spki_export(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let Some(spki_handle) = decode_spki(native_context, "Unable to decode supplied SPKAC") else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL calls on a valid SPKAC.
    unsafe {
        let public_key = crate::openssl_support::OwnedKey::create_from(ssl::X509_PUBKEY_get(
            ssl::nphp_openssl_get_spki_pubkey(spki_handle.get_pointer()),
        ));
        if public_key.is_null() {
            store_errors();
            native_context.report_warning("Unable to acquire signed public key");
            return Ok(PhpValue::Bool(false));
        }
        let output_bio = create_memory_bio();
        if !output_bio.is_null()
            && ssl::PEM_write_bio_PUBKEY(output_bio.get_pointer(), public_key.get_pointer()) != 0
        {
            return Ok(make_bytes_value(read_bio_bytes(output_bio.get_pointer())));
        }
    }
    store_errors();
    Ok(PhpValue::Bool(false))
}

/// `openssl_spki_export_challenge()`.
pub(crate) fn run_openssl_spki_export_challenge(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let Some(spki_handle) = decode_spki(native_context, "Unable to decode SPKAC") else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the challenge belongs to the SPKAC.
    let challenge_bytes = read_asn1_string(unsafe {
        ssl::nphp_openssl_get_spki_challenge(spki_handle.get_pointer())
    });
    Ok(make_bytes_value(challenge_bytes))
}
