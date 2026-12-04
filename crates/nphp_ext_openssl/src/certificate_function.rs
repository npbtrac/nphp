//! The `openssl_x509_*()` functions (php-src's `openssl.c`) and the
//! certificate helpers of `openssl_backend_common.c`: CA stores, PEM
//! files of certificates, fingerprints and ASN.1 times.

use std::ffi::{c_char, c_int, c_long};

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue,
};
use nphp_openssl_sys as ssl;

use crate::openssl_state::{ensure_library_ready, get_library_context, store_errors};
use crate::openssl_support::{
    CertificateHolder, OwnedCertificateStack, OwnedStore, check_file_path, collect_name_entries,
    create_memory_bio, encode_lower_hex, find_digest_by_name, make_bytes_value, make_c_text,
    make_certificate_object, open_input_file, open_output_file, read_asn1_string, read_bio_bytes,
    read_bytes_parameter, read_c_text, read_certificate_argument, read_key_value,
    read_path_parameter, set_named_value, take_openssl_text,
};

/// `openssl_get_cert_locations()`.
pub(crate) fn run_openssl_get_cert_locations(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let mut location_array = PhpArray::create_empty();
    // SAFETY: OpenSSL's static strings.
    let location_items: [(&[u8], Vec<u8>); 6] = unsafe {
        [
            (
                b"default_cert_file",
                read_c_text(ssl::X509_get_default_cert_file()),
            ),
            (
                b"default_cert_file_env",
                read_c_text(ssl::X509_get_default_cert_file_env()),
            ),
            (
                b"default_cert_dir",
                read_c_text(ssl::X509_get_default_cert_dir()),
            ),
            (
                b"default_cert_dir_env",
                read_c_text(ssl::X509_get_default_cert_dir_env()),
            ),
            (
                b"default_private_dir",
                read_c_text(ssl::X509_get_default_private_dir()),
            ),
            (
                b"default_default_cert_area",
                read_c_text(ssl::X509_get_default_cert_area()),
            ),
        ]
    };
    for (location_name, location_path) in location_items {
        set_named_value(
            &mut location_array,
            location_name,
            make_bytes_value(location_path),
        );
    }
    for (location_name, setting_name) in [
        (b"ini_cafile".as_slice(), "openssl.cafile"),
        (b"ini_capath".as_slice(), "openssl.capath"),
    ] {
        let setting_value = native_context
            .read_ini_value(setting_name)
            .unwrap_or_else(PhpString::create_empty);
        set_named_value(
            &mut location_array,
            location_name,
            PhpValue::String(setting_value),
        );
    }
    Ok(PhpValue::Array(location_array))
}

/// `openssl_x509_export_to_file()`.
pub(crate) fn run_openssl_x509_export_to_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let output_path = read_path_parameter(native_context, 1)?;
    let has_no_text = native_context.read_bool_argument(2);
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    let Some(file_path) = check_file_path(native_context, &output_path, 2, false, false, None)?
    else {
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
    // SAFETY: plain OpenSSL calls.
    let is_written = unsafe {
        (has_no_text
            || ssl::X509_print(output_file.get_pointer(), certificate_holder.get_pointer()) != 0)
            && ssl::PEM_write_bio_X509(output_file.get_pointer(), certificate_holder.get_pointer())
                != 0
    };
    if !is_written {
        store_errors();
    }
    Ok(PhpValue::Bool(is_written))
}

/// `openssl_x509_export()`.
pub(crate) fn run_openssl_x509_export(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let has_no_text = native_context.read_bool_argument(2);
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    let output_bio = create_memory_bio();
    if output_bio.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if !has_no_text
            && ssl::X509_print(output_bio.get_pointer(), certificate_holder.get_pointer()) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::PEM_write_bio_X509(output_bio.get_pointer(), certificate_holder.get_pointer()) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
    }
    native_context.write_reference_argument(
        1,
        make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
    );
    Ok(PhpValue::Bool(true))
}

/// php-src's `php_openssl_x509_fingerprint()`.
pub(crate) fn make_certificate_fingerprint(
    native_context: &mut dyn NativeContext,
    certificate_pointer: *mut ssl::X509,
    digest_name: &[u8],
    is_raw: bool,
) -> Option<Vec<u8>> {
    let digest_handle = find_digest_by_name(native_context, digest_name);
    if digest_handle.is_null() {
        native_context.report_warning("Unknown digest algorithm");
        return None;
    }
    let mut digest_buffer = [0u8; ssl::EVP_MAX_MD_SIZE];
    let mut digest_length: std::ffi::c_uint = 0;
    // SAFETY: the buffer holds EVP_MAX_MD_SIZE bytes.
    let is_digested = unsafe {
        ssl::X509_digest(
            certificate_pointer,
            digest_handle.get_pointer(),
            digest_buffer.as_mut_ptr(),
            &raw mut digest_length,
        )
    } != 0;
    if !is_digested {
        store_errors();
        native_context.report_warning("Could not generate signature");
        return None;
    }
    let digest_bytes = &digest_buffer[..digest_length as usize];
    Some(if is_raw {
        digest_bytes.to_vec()
    } else {
        encode_lower_hex(digest_bytes)
    })
}

/// `openssl_x509_fingerprint()`.
pub(crate) fn run_openssl_x509_fingerprint(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let digest_name = read_bytes_parameter(native_context, 1);
    let is_raw = native_context.read_bool_argument(2);
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    Ok(
        match make_certificate_fingerprint(
            native_context,
            certificate_holder.get_pointer(),
            &digest_name,
            is_raw,
        ) {
            Some(fingerprint_bytes) => make_bytes_value(fingerprint_bytes),
            None => PhpValue::Bool(false),
        },
    )
}

/// `openssl_x509_check_private_key()`.
pub(crate) fn run_openssl_x509_check_private_key(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let key_value = native_context.read_argument(1);
    let Some(private_key) = read_key_value(native_context, &key_value, false, Some(b""), 2)? else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    let is_matching = unsafe {
        ssl::X509_check_private_key(certificate_holder.get_pointer(), private_key.get_pointer())
    } != 0;
    Ok(PhpValue::Bool(is_matching))
}

/// `openssl_x509_verify()`.
pub(crate) fn run_openssl_x509_verify(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        return Ok(PhpValue::Int(-1));
    };
    let key_value = native_context.read_argument(1);
    let mut verify_result = -1;
    if let Some(public_key) = read_key_value(native_context, &key_value, true, None, 2)? {
        // SAFETY: plain OpenSSL call.
        verify_result =
            unsafe { ssl::X509_verify(certificate_holder.get_pointer(), public_key.get_pointer()) };
        if verify_result < 0 {
            store_errors();
        }
    }
    Ok(PhpValue::Int(i64::from(verify_result)))
}

/// `openssl_x509_parse()`.
pub(crate) fn run_openssl_x509_parse(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let use_short_names = native_context.read_bool_argument(1);
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    match parse_certificate(native_context, &certificate_holder, use_short_names) {
        Some(parsed_array) => Ok(PhpValue::Array(parsed_array)),
        None => Ok(PhpValue::Bool(false)),
    }
}

fn parse_certificate(
    native_context: &mut dyn NativeContext,
    certificate_holder: &CertificateHolder,
    use_short_names: bool,
) -> Option<PhpArray> {
    let certificate_pointer = certificate_holder.get_pointer();
    let mut parsed_array = PhpArray::create_empty();
    // SAFETY: plain OpenSSL calls on a valid certificate.
    unsafe {
        let subject_name = ssl::X509_get_subject_name(certificate_pointer);
        let Some(one_line_name) = take_openssl_text(ssl::X509_NAME_oneline(
            subject_name,
            std::ptr::null_mut(),
            0,
        )) else {
            store_errors();
            return None;
        };
        set_named_value(&mut parsed_array, b"name", make_bytes_value(one_line_name));
        set_named_value(
            &mut parsed_array,
            b"subject",
            PhpValue::Array(collect_name_entries(subject_name, use_short_names)),
        );
        let subject_hash = ssl::X509_subject_name_hash(certificate_pointer);
        set_named_value(
            &mut parsed_array,
            b"hash",
            make_bytes_value(format!("{subject_hash:08x}").into_bytes()),
        );
        set_named_value(
            &mut parsed_array,
            b"issuer",
            PhpValue::Array(collect_name_entries(
                ssl::X509_get_issuer_name(certificate_pointer),
                use_short_names,
            )),
        );
        set_named_value(
            &mut parsed_array,
            b"version",
            PhpValue::Int(i64::from(ssl::X509_get_version(certificate_pointer) as i32)),
        );
        let serial_number = ssl::X509_get_serialNumber(certificate_pointer);
        let serial_bignum = ssl::ASN1_INTEGER_to_BN(serial_number, std::ptr::null_mut());
        if serial_bignum.is_null() {
            store_errors();
            return None;
        }
        let hex_serial = take_openssl_text(ssl::BN_bn2hex(serial_bignum));
        ssl::BN_free(serial_bignum);
        let Some(hex_serial) = hex_serial else {
            store_errors();
            return None;
        };
        let Some(decimal_serial) =
            take_openssl_text(ssl::i2s_ASN1_INTEGER(std::ptr::null_mut(), serial_number))
        else {
            store_errors();
            return None;
        };
        set_named_value(
            &mut parsed_array,
            b"serialNumber",
            make_bytes_value(decimal_serial),
        );
        set_named_value(
            &mut parsed_array,
            b"serialNumberHex",
            make_bytes_value(hex_serial),
        );
        let not_before = ssl::X509_getm_notBefore(certificate_pointer).cast::<ssl::ASN1_STRING>();
        let not_after = ssl::X509_getm_notAfter(certificate_pointer).cast::<ssl::ASN1_STRING>();
        set_named_value(
            &mut parsed_array,
            b"validFrom",
            make_bytes_value(read_asn1_string(not_before)),
        );
        set_named_value(
            &mut parsed_array,
            b"validTo",
            make_bytes_value(read_asn1_string(not_after)),
        );
        let valid_from_time = convert_asn1_time(native_context, not_before);
        set_named_value(
            &mut parsed_array,
            b"validFrom_time_t",
            PhpValue::Int(valid_from_time),
        );
        let valid_to_time = convert_asn1_time(native_context, not_after);
        set_named_value(
            &mut parsed_array,
            b"validTo_time_t",
            PhpValue::Int(valid_to_time),
        );
        let alias_pointer = ssl::X509_alias_get0(certificate_pointer, std::ptr::null_mut());
        if !alias_pointer.is_null() {
            set_named_value(
                &mut parsed_array,
                b"alias",
                make_bytes_value(read_c_text(alias_pointer.cast::<c_char>())),
            );
        }
        let signature_nid = ssl::X509_get_signature_nid(certificate_pointer);
        set_named_value(
            &mut parsed_array,
            b"signatureTypeSN",
            make_bytes_value(read_c_text(ssl::OBJ_nid2sn(signature_nid))),
        );
        set_named_value(
            &mut parsed_array,
            b"signatureTypeLN",
            make_bytes_value(read_c_text(ssl::OBJ_nid2ln(signature_nid))),
        );
        set_named_value(
            &mut parsed_array,
            b"signatureTypeNID",
            PhpValue::Int(i64::from(signature_nid)),
        );
        let mut purpose_array = PhpArray::create_empty();
        for purpose_index in 0..ssl::X509_PURPOSE_get_count() {
            let purpose_pointer = ssl::X509_PURPOSE_get0(purpose_index);
            let purpose_id = ssl::X509_PURPOSE_get_id(purpose_pointer);
            let mut purpose_item = PhpArray::create_empty();
            let is_usable = ssl::X509_check_purpose(certificate_pointer, purpose_id, 0);
            purpose_item.set_value(ArrayKey::Int(0), PhpValue::Bool(is_usable != 0));
            let is_ca_usable = ssl::X509_check_purpose(certificate_pointer, purpose_id, 1);
            purpose_item.set_value(ArrayKey::Int(1), PhpValue::Bool(is_ca_usable != 0));
            let purpose_name = if use_short_names {
                ssl::X509_PURPOSE_get0_sname(purpose_pointer)
            } else {
                ssl::X509_PURPOSE_get0_name(purpose_pointer)
            };
            purpose_item.set_value(
                ArrayKey::Int(2),
                make_bytes_value(read_c_text(purpose_name)),
            );
            purpose_array.set_value(
                ArrayKey::Int(i64::from(purpose_id)),
                PhpValue::Array(purpose_item),
            );
        }
        set_named_value(
            &mut parsed_array,
            b"purposes",
            PhpValue::Array(purpose_array),
        );
        let mut extension_array = PhpArray::create_empty();
        for extension_index in 0..ssl::X509_get_ext_count(certificate_pointer) {
            let extension_pointer = ssl::X509_get_ext(certificate_pointer, extension_index);
            let extension_object = ssl::X509_EXTENSION_get_object(extension_pointer);
            let extension_nid = ssl::OBJ_obj2nid(extension_object);
            let extension_name = if extension_nid != ssl::NID_undef {
                read_c_text(ssl::OBJ_nid2sn(extension_nid))
            } else {
                let mut name_buffer = [0 as c_char; 256];
                ssl::OBJ_obj2txt(name_buffer.as_mut_ptr(), 255, extension_object, 1);
                read_c_text(name_buffer.as_ptr())
            };
            let output_bio = create_memory_bio();
            if output_bio.is_null() {
                store_errors();
                return None;
            }
            if extension_nid == ssl::NID_subject_alt_name {
                if ssl::nphp_openssl_print_subject_alt_name(
                    output_bio.get_pointer(),
                    extension_pointer,
                ) == 0
                {
                    set_named_value(
                        &mut extension_array,
                        &extension_name,
                        make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
                    );
                } else {
                    store_errors();
                    return None;
                }
            } else if ssl::X509V3_EXT_print(output_bio.get_pointer(), extension_pointer, 0, 0) > 0 {
                set_named_value(
                    &mut extension_array,
                    &extension_name,
                    make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
                );
            } else {
                set_named_value(
                    &mut extension_array,
                    &extension_name,
                    make_bytes_value(read_asn1_string(ssl::X509_EXTENSION_get_data(
                        extension_pointer,
                    ))),
                );
            }
        }
        set_named_value(
            &mut parsed_array,
            b"extensions",
            PhpValue::Array(extension_array),
        );
    }
    Some(parsed_array)
}

/// php-src's `php_openssl_asn1_time_to_time_t()`.
pub(crate) fn convert_asn1_time(
    native_context: &mut dyn NativeContext,
    time_string: *const ssl::ASN1_STRING,
) -> i64 {
    // SAFETY: plain OpenSSL call on a valid string.
    let time_type = unsafe { ssl::ASN1_STRING_type(time_string) };
    if time_type != ssl::V_ASN1_UTCTIME && time_type != ssl::V_ASN1_GENERALIZEDTIME {
        native_context.report_warning("Illegal ASN1 data type for timestamp");
        return -1;
    }
    let time_bytes = read_asn1_string(time_string);
    if time_bytes.contains(&0) {
        native_context.report_warning("Illegal length in timestamp");
        return -1;
    }
    let time_length = time_bytes.len();
    if time_length < 13 || (time_type == ssl::V_ASN1_GENERALIZEDTIME && time_length < 15) {
        native_context.report_warning(&format!(
            "Unable to parse time string {} correctly",
            String::from_utf8_lossy(&time_bytes)
        ));
        return -1;
    }
    // php-src works backwards with atoi(), putting a NUL after each field.
    let mut time_buffer = time_bytes.clone();
    time_buffer.push(0);
    let mut field_start = time_length - 3;
    let second_value = parse_leading_int(&time_buffer[field_start..]);
    time_buffer[field_start] = 0;
    field_start -= 2;
    let minute_value = parse_leading_int(&time_buffer[field_start..]);
    time_buffer[field_start] = 0;
    field_start -= 2;
    let hour_value = parse_leading_int(&time_buffer[field_start..]);
    time_buffer[field_start] = 0;
    field_start -= 2;
    let day_value = parse_leading_int(&time_buffer[field_start..]);
    time_buffer[field_start] = 0;
    field_start -= 2;
    let month_value = parse_leading_int(&time_buffer[field_start..]) - 1;
    time_buffer[field_start] = 0;
    let year_value = if time_type == ssl::V_ASN1_UTCTIME {
        field_start -= 2;
        let short_year = parse_leading_int(&time_buffer[field_start..]);
        if short_year < 68 {
            short_year + 100
        } else {
            short_year
        }
    } else {
        field_start -= 4;
        parse_leading_int(&time_buffer[field_start..]) - 1900
    };
    // mktime() plus the zone's offset is timegm().
    let mut broken_time: libc::tm = unsafe { std::mem::zeroed() };
    broken_time.tm_sec = second_value;
    broken_time.tm_min = minute_value;
    broken_time.tm_hour = hour_value;
    broken_time.tm_mday = day_value;
    broken_time.tm_mon = month_value;
    broken_time.tm_year = year_value;
    broken_time.tm_isdst = -1;
    // SAFETY: timegm() reads and normalizes the struct.
    unsafe { libc::timegm(&raw mut broken_time) }
}

/// C's `atoi()` on a NUL-terminated buffer.
fn parse_leading_int(text_bytes: &[u8]) -> c_int {
    let mut byte_index = 0;
    while byte_index < text_bytes.len()
        && matches!(
            text_bytes[byte_index],
            b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C
        )
    {
        byte_index += 1;
    }
    let mut is_negative = false;
    if byte_index < text_bytes.len() && matches!(text_bytes[byte_index], b'+' | b'-') {
        is_negative = text_bytes[byte_index] == b'-';
        byte_index += 1;
    }
    let mut parsed_value: i64 = 0;
    while byte_index < text_bytes.len() && text_bytes[byte_index].is_ascii_digit() {
        parsed_value = parsed_value
            .wrapping_mul(10)
            .wrapping_add(i64::from(text_bytes[byte_index] - b'0'));
        byte_index += 1;
    }
    (if is_negative {
        -parsed_value
    } else {
        parsed_value
    }) as c_int
}

/// php-src's `php_openssl_load_all_certs_from_file()`.
pub(crate) fn load_certificate_file(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
    argument_number: u32,
) -> Result<Option<OwnedCertificateStack>, NativeError> {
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
    let Some(input_bio) = open_input_file(native_context, &file_path) else {
        store_errors();
        native_context.report_warning(&format!(
            "Error opening the file, {}",
            String::from_utf8_lossy(&file_path)
        ));
        return Ok(None);
    };
    let library_context = get_library_context(native_context);
    // SAFETY: plain OpenSSL calls.
    let info_stack = unsafe {
        ssl::PEM_X509_INFO_read_bio_ex(
            input_bio.get_pointer(),
            std::ptr::null_mut(),
            None,
            std::ptr::null_mut(),
            library_context,
            std::ptr::null(),
        )
    };
    if info_stack.is_null() {
        store_errors();
        native_context.report_warning(&format!(
            "Error reading the file, {}",
            String::from_utf8_lossy(&file_path)
        ));
        return Ok(None);
    }
    // SAFETY: the glue takes the stack over.
    let certificate_stack = OwnedCertificateStack::create_from(unsafe {
        ssl::nphp_openssl_take_info_certs(info_stack)
    });
    if certificate_stack.is_null() {
        store_errors();
        return Ok(None);
    }
    // SAFETY: a valid stack.
    if unsafe { ssl::OPENSSL_sk_num(certificate_stack.get_pointer()) } <= 0 {
        native_context.report_warning(&format!(
            "No certificates in file, {}",
            String::from_utf8_lossy(&file_path)
        ));
        return Ok(None);
    }
    Ok(Some(certificate_stack))
}

/// php-src's `php_openssl_check_cert()`.
fn check_certificate(
    native_context: &mut dyn NativeContext,
    store_pointer: *mut ssl::X509_STORE,
    certificate_pointer: *mut ssl::X509,
    untrusted_stack: *mut ssl::OPENSSL_STACK,
    purpose_id: c_int,
) -> c_int {
    // SAFETY: plain OpenSSL calls.
    unsafe {
        let store_context = ssl::X509_STORE_CTX_new();
        if store_context.is_null() {
            store_errors();
            native_context.report_warning("Memory allocation failure");
            return 0;
        }
        if ssl::X509_STORE_CTX_init(
            store_context,
            store_pointer,
            certificate_pointer,
            untrusted_stack,
        ) == 0
        {
            ssl::X509_STORE_CTX_free(store_context);
            store_errors();
            native_context.report_warning("Certificate store initialization failed");
            return 0;
        }
        if purpose_id >= 0 && ssl::X509_STORE_CTX_set_purpose(store_context, purpose_id) == 0 {
            store_errors();
        }
        let verify_result = ssl::X509_verify_cert(store_context);
        if verify_result < 0 {
            store_errors();
        }
        ssl::X509_STORE_CTX_free(store_context);
        verify_result
    }
}

/// php-src's `php_openssl_setup_verify()`: a store with the files and
/// folders of `$ca_info`, or OpenSSL's default ones.
pub(crate) fn setup_verify_store(
    native_context: &mut dyn NativeContext,
    ca_info: Option<&PhpArray>,
    argument_number: u32,
) -> Result<Option<OwnedStore>, NativeError> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: plain OpenSSL call.
    let verify_store = OwnedStore::create_from(unsafe { ssl::X509_STORE_new() });
    if verify_store.is_null() {
        store_errors();
        return Ok(None);
    }
    let mut file_count = 0;
    let mut folder_count = 0;
    if let Some(ca_info) = ca_info {
        let item_values: Vec<PhpValue> = ca_info
            .iterate_entry_items()
            .map(|(_, item_value)| item_value.resolve_reference())
            .collect();
        for item_value in item_values {
            let item_text = native_context.convert_to_string(&item_value)?;
            let Some(file_path) = check_file_path(
                native_context,
                item_text.get_byte_slice(),
                argument_number,
                false,
                true,
                None,
            )?
            else {
                continue;
            };
            let file_access = native_context.get_file_access();
            let path_name = std::path::Path::new(std::ffi::OsStr::from_bytes(&file_path));
            let Ok(file_metadata) = file_access.read_file_metadata(path_name, true) else {
                native_context.report_warning(&format!(
                    "Unable to stat {}",
                    String::from_utf8_lossy(&file_path)
                ));
                continue;
            };
            let path_text = make_c_text(&file_path);
            // SAFETY: plain OpenSSL calls.
            unsafe {
                if file_metadata.file_kind == nphp_ext_api::FileKind::PlainFile {
                    let file_lookup = ssl::X509_STORE_add_lookup(
                        verify_store.get_pointer(),
                        ssl::X509_LOOKUP_file(),
                    );
                    if file_lookup.is_null()
                        || ssl::X509_LOOKUP_ctrl(
                            file_lookup,
                            ssl::X509_L_FILE_LOAD,
                            path_text.as_ptr(),
                            c_long::from(ssl::X509_FILETYPE_PEM),
                            std::ptr::null_mut(),
                        ) == 0
                    {
                        store_errors();
                        native_context.report_warning(&format!(
                            "Error loading file {}",
                            String::from_utf8_lossy(&file_path)
                        ));
                    } else {
                        file_count += 1;
                    }
                } else {
                    let folder_lookup = ssl::X509_STORE_add_lookup(
                        verify_store.get_pointer(),
                        ssl::X509_LOOKUP_hash_dir(),
                    );
                    if folder_lookup.is_null()
                        || ssl::X509_LOOKUP_ctrl(
                            folder_lookup,
                            ssl::X509_L_ADD_DIR,
                            path_text.as_ptr(),
                            c_long::from(ssl::X509_FILETYPE_PEM),
                            std::ptr::null_mut(),
                        ) == 0
                    {
                        store_errors();
                        native_context.report_warning(&format!(
                            "Error loading directory {}",
                            String::from_utf8_lossy(&file_path)
                        ));
                    } else {
                        folder_count += 1;
                    }
                }
            }
        }
    }
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if file_count == 0 {
            let file_lookup =
                ssl::X509_STORE_add_lookup(verify_store.get_pointer(), ssl::X509_LOOKUP_file());
            if file_lookup.is_null()
                || ssl::X509_LOOKUP_ctrl(
                    file_lookup,
                    ssl::X509_L_FILE_LOAD,
                    std::ptr::null(),
                    c_long::from(ssl::X509_FILETYPE_DEFAULT),
                    std::ptr::null_mut(),
                ) == 0
            {
                store_errors();
            }
        }
        if folder_count == 0 {
            let folder_lookup =
                ssl::X509_STORE_add_lookup(verify_store.get_pointer(), ssl::X509_LOOKUP_hash_dir());
            if folder_lookup.is_null()
                || ssl::X509_LOOKUP_ctrl(
                    folder_lookup,
                    ssl::X509_L_ADD_DIR,
                    std::ptr::null(),
                    c_long::from(ssl::X509_FILETYPE_DEFAULT),
                    std::ptr::null_mut(),
                ) == 0
            {
                store_errors();
            }
        }
    }
    Ok(Some(verify_store))
}

/// `openssl_x509_checkpurpose()`.
pub(crate) fn run_openssl_x509_checkpurpose(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let purpose_id = native_context.read_int_argument(1);
    let ca_info = native_context.read_array_argument(2);
    let untrusted_path = native_context.read_optional_string_argument(3);
    let mut untrusted_stack: Option<OwnedCertificateStack> = None;
    if let Some(untrusted_path) = untrusted_path {
        untrusted_stack =
            load_certificate_file(native_context, untrusted_path.get_byte_slice(), 4)?;
        if untrusted_stack.is_none() {
            return Ok(PhpValue::Int(-1));
        }
    }
    let Some(verify_store) = setup_verify_store(native_context, Some(&ca_info), 3)? else {
        return Ok(PhpValue::Int(-1));
    };
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        return Ok(PhpValue::Int(-1));
    };
    let check_result = check_certificate(
        native_context,
        verify_store.get_pointer(),
        certificate_holder.get_pointer(),
        untrusted_stack
            .as_ref()
            .map_or(std::ptr::null_mut(), OwnedCertificateStack::get_pointer),
        purpose_id as c_int,
    );
    Ok(if check_result != 0 && check_result != 1 {
        PhpValue::Int(i64::from(check_result))
    } else {
        PhpValue::Bool(check_result == 1)
    })
}

/// `openssl_x509_read()`.
pub(crate) fn run_openssl_x509_read(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let certificate_value = native_context.read_argument(0);
    let Some(certificate_holder) =
        read_certificate_argument(native_context, &certificate_value, 1)?
    else {
        native_context.report_warning("X.509 Certificate cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    let Some(owned_certificate) = certificate_holder.take_owned() else {
        native_context.report_warning("X.509 Certificate could not be duplicated");
        return Ok(PhpValue::Bool(false));
    };
    make_certificate_object(native_context, owned_certificate)
}

/// `openssl_x509_free()`: nothing since PHP 8.0.
pub(crate) fn run_openssl_x509_free(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}
