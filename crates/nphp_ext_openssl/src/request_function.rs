//! The `openssl_csr_*()` functions (php-src's `openssl.c`) and the
//! `openssl.cnf` settings of `struct php_x509_request`
//! (`php_openssl_parse_config()` in `openssl_backend_common.c`), which
//! `openssl_pkey_new()` and `openssl_pkey_export()` read too.

use std::ffi::{CStr, CString, c_int, c_long};

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpValue,
};
use nphp_openssl_sys as ssl;

use crate::key_function::{OPENSSL_KEYTYPE_RSA, generate_private_key};
use crate::openssl_state::{
    ensure_library_ready, get_config_file_name, get_library_context, store_errors,
};
use crate::openssl_support::{
    CipherHandle, DigestHandle, OwnedCertificate, OwnedConfig, OwnedKey, OwnedRequest,
    check_file_path, collect_name_entries, create_memory_bio, find_cipher_by_algorithm,
    find_digest_by_name, find_named_value, make_bytes_value, make_c_text, make_certificate_object,
    make_key_object, make_request_object, open_input_file, open_output_file, read_bio_bytes,
    read_c_text, read_certificate_argument, read_key_value, read_path_parameter,
    read_request_argument,
};

/// php-src's `struct php_x509_request`.
pub(crate) struct RequestConfig {
    _global_config: OwnedConfig,
    request_config: OwnedConfig,
    config_file_name: CString,
    pub(crate) section_name: CString,
    extensions_section: Option<CString>,
    request_extensions_section: Option<CString>,
    pub(crate) private_key_bits: i64,
    pub(crate) private_key_type: i64,
    pub(crate) encrypt_private_key: bool,
    pub(crate) private_key_cipher: Option<CipherHandle>,
    /// `req->digest` (`md_alg`); `EVP_md_null()` is not released.
    digest_pointer: *const ssl::EVP_MD,
    _digest_handle: Option<DigestHandle>,
    pub(crate) curve_nid: c_int,
    pub(crate) private_key: Option<OwnedKey>,
}

impl RequestConfig {
    /// php-src's `php_openssl_conf_get_string()`: a setting, `None` when
    /// it isn't set (without leaving an error).
    pub(crate) fn read_config_text(
        &self,
        section_name: Option<&CStr>,
        setting_name: &CStr,
    ) -> Option<CString> {
        read_config_string(
            self.request_config.get_pointer(),
            section_name,
            setting_name,
        )
    }
}

fn read_config_string(
    config_pointer: *mut ssl::CONF,
    section_name: Option<&CStr>,
    setting_name: &CStr,
) -> Option<CString> {
    // SAFETY: plain OpenSSL calls; the text is copied.
    unsafe {
        ssl::ERR_set_mark();
        let text_pointer = ssl::NCONF_get_string(
            config_pointer,
            section_name.map_or(std::ptr::null(), CStr::as_ptr),
            setting_name.as_ptr(),
        );
        ssl::ERR_pop_to_mark();
        (!text_pointer.is_null())
            .then(|| CString::new(read_c_text(text_pointer)).unwrap_or_default())
    }
}

fn read_config_number(
    config_pointer: *mut ssl::CONF,
    section_name: &CStr,
    setting_name: &CStr,
) -> i64 {
    let mut number_value: c_long = 0;
    // SAFETY: plain OpenSSL calls.
    unsafe {
        ssl::ERR_set_mark();
        ssl::NCONF_get_number_e(
            config_pointer,
            section_name.as_ptr(),
            setting_name.as_ptr(),
            &raw mut number_value,
        );
        ssl::ERR_pop_to_mark();
    }
    number_value as i64
}

fn create_config(native_context: &dyn NativeContext) -> OwnedConfig {
    // SAFETY: plain OpenSSL call.
    OwnedConfig::create_from(unsafe {
        ssl::NCONF_new_ex(get_library_context(native_context), std::ptr::null_mut())
    })
}

/// A string option, as php-src's `SET_OPTIONAL_STRING_ARG` reads it.
fn read_string_option(option_array: Option<&PhpArray>, option_name: &str) -> Option<CString> {
    match option_array.and_then(|option_array| find_named_value(option_array, option_name)) {
        Some(PhpValue::String(option_text)) => Some(make_c_text(option_text.get_byte_slice())),
        _ => None,
    }
}

/// php-src's `php_openssl_parse_config()`: `Ok(None)` on its FAILURE.
pub(crate) fn parse_request_config(
    native_context: &mut dyn NativeContext,
    option_array: Option<&PhpArray>,
) -> Result<Option<RequestConfig>, NativeError> {
    let default_file_name = get_config_file_name();
    let config_file_name =
        read_string_option(option_array, "config").unwrap_or_else(|| default_file_name.clone());
    let section_name = read_string_option(option_array, "config_section_name")
        .unwrap_or_else(|| c"req".to_owned());
    let global_config = create_config(native_context);
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::NCONF_load(
            global_config.get_pointer(),
            default_file_name.as_ptr(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        store_errors();
    }
    let request_config = create_config(native_context);
    // SAFETY: plain OpenSSL call.
    if unsafe {
        ssl::NCONF_load(
            request_config.get_pointer(),
            config_file_name.as_ptr(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Ok(None);
    }
    let config_pointer = request_config.get_pointer();
    if let Some(oid_file) = read_config_string(config_pointer, None, c"oid_file")
        && let Some(oid_path) = check_file_path(
            native_context,
            oid_file.as_bytes(),
            0,
            false,
            false,
            Some("oid_file"),
        )?
        && let Some(input_bio) = open_input_file(native_context, &oid_path)
    {
        // SAFETY: plain OpenSSL call.
        unsafe { ssl::OBJ_create_objects(input_bio.get_pointer()) };
        store_errors();
    }
    if !add_oid_section(native_context, config_pointer) {
        return Ok(None);
    }
    let section_text = Some(section_name.as_c_str());
    let mut digest_name = read_string_option(option_array, "digest_alg")
        .or_else(|| read_config_string(config_pointer, section_text, c"default_md"));
    let extensions_section = read_string_option(option_array, "x509_extensions")
        .or_else(|| read_config_string(config_pointer, section_text, c"x509_extensions"));
    let request_extensions_section = read_string_option(option_array, "req_extensions")
        .or_else(|| read_config_string(config_pointer, section_text, c"req_extensions"));
    let private_key_bits = match option_array
        .and_then(|option_array| find_named_value(option_array, "private_key_bits"))
    {
        Some(PhpValue::Int(bit_count)) => i64::from(bit_count as c_int),
        _ => i64::from(read_config_number(config_pointer, &section_name, c"default_bits") as c_int),
    };
    let private_key_type = match option_array
        .and_then(|option_array| find_named_value(option_array, "private_key_type"))
    {
        Some(PhpValue::Int(key_type)) => i64::from(key_type as c_int),
        _ => OPENSSL_KEYTYPE_RSA,
    };
    let encrypt_private_key = match option_array
        .and_then(|option_array| find_named_value(option_array, "encrypt_key"))
    {
        Some(encrypt_value) => matches!(encrypt_value, PhpValue::Bool(true)),
        None => {
            let encrypt_setting =
                read_config_string(config_pointer, section_text, c"encrypt_rsa_key")
                    .or_else(|| read_config_string(config_pointer, section_text, c"encrypt_key"));
            encrypt_setting.is_none_or(|encrypt_setting| encrypt_setting.as_bytes() != b"no")
        }
    };
    let mut private_key_cipher = None;
    if encrypt_private_key
        && let Some(PhpValue::Int(cipher_number)) = option_array
            .and_then(|option_array| find_named_value(option_array, "encrypt_key_cipher"))
    {
        let cipher_handle = find_cipher_by_algorithm(native_context, cipher_number);
        if cipher_handle.is_null() {
            native_context.report_warning("Unknown cipher algorithm for private key");
            return Ok(None);
        }
        private_key_cipher = Some(cipher_handle);
    }
    if digest_name.is_none() {
        digest_name = read_config_string(config_pointer, section_text, c"default_md");
    }
    let mut digest_pointer: *const ssl::EVP_MD = std::ptr::null();
    let mut digest_handle: Option<DigestHandle> = None;
    if let Some(digest_name) = &digest_name {
        if digest_name.as_bytes() == b"null" {
            // SAFETY: a built-in digest.
            digest_pointer = unsafe { ssl::EVP_md_null() };
        } else {
            let found_handle = find_digest_by_name(native_context, digest_name.as_bytes());
            digest_pointer = found_handle.get_pointer();
            digest_handle = Some(found_handle);
        }
    }
    if digest_pointer.is_null() {
        let found_handle = find_digest_by_name(native_context, b"sha1");
        digest_pointer = found_handle.get_pointer();
        digest_handle = Some(found_handle);
        store_errors();
    }
    let request_config_state = RequestConfig {
        _global_config: global_config,
        request_config,
        config_file_name,
        section_name,
        extensions_section,
        request_extensions_section,
        private_key_bits,
        private_key_type,
        encrypt_private_key,
        private_key_cipher,
        digest_pointer,
        _digest_handle: digest_handle,
        curve_nid: ssl::NID_undef,
        private_key: None,
    };
    let mut request_config_state = request_config_state;
    if !check_section_syntax(
        native_context,
        &request_config_state,
        "extensions_section",
        request_config_state.extensions_section.as_deref(),
    ) {
        return Ok(None);
    }
    if let Some(PhpValue::String(curve_name)) =
        option_array.and_then(|option_array| find_named_value(option_array, "curve_name"))
    {
        let curve_text = make_c_text(curve_name.get_byte_slice());
        // SAFETY: plain OpenSSL call.
        request_config_state.curve_nid = unsafe { ssl::OBJ_sn2nid(curve_text.as_ptr()) };
        if request_config_state.curve_nid == ssl::NID_undef {
            native_context.report_warning(&format!(
                "Unknown elliptic curve (short) name {}",
                String::from_utf8_lossy(curve_text.as_bytes())
            ));
            return Ok(None);
        }
    }
    if let Some(string_mask) = request_config_state.read_config_text(Some(&request_config_state.section_name.clone()), c"string_mask")
        // SAFETY: plain OpenSSL call.
        && unsafe { ssl::ASN1_STRING_set_default_mask_asc(string_mask.as_ptr()) } == 0
    {
        native_context.report_warning(&format!(
            "Invalid global string mask setting {}",
            String::from_utf8_lossy(string_mask.as_bytes())
        ));
        return Ok(None);
    }
    if !check_section_syntax(
        native_context,
        &request_config_state,
        "request_extensions_section",
        request_config_state.request_extensions_section.as_deref(),
    ) {
        return Ok(None);
    }
    Ok(Some(request_config_state))
}

/// php-src's `PHP_SSL_CONFIG_SYNTAX_CHECK`.
fn check_section_syntax(
    native_context: &mut dyn NativeContext,
    request_config: &RequestConfig,
    section_label: &str,
    section_name: Option<&CStr>,
) -> bool {
    let Some(section_name) = section_name else {
        return true;
    };
    // SAFETY: the glue runs php-src's check on a valid configuration.
    if unsafe {
        ssl::nphp_openssl_check_extension_section(
            request_config.request_config.get_pointer(),
            section_name.as_ptr(),
        )
    } == 0
    {
        store_errors();
        native_context.report_warning(&format!(
            "Error loading {section_label} section {} of {}",
            String::from_utf8_lossy(section_name.to_bytes()),
            String::from_utf8_lossy(request_config.config_file_name.as_bytes())
        ));
        return false;
    }
    true
}

/// php-src's `php_openssl_add_oid_section()`.
fn add_oid_section(native_context: &mut dyn NativeContext, config_pointer: *mut ssl::CONF) -> bool {
    let Some(oid_section) = read_config_string(config_pointer, None, c"oid_section") else {
        return true;
    };
    // SAFETY: plain OpenSSL calls on the section's values.
    unsafe {
        let value_stack = ssl::NCONF_get_section(config_pointer, oid_section.as_ptr());
        if value_stack.is_null() {
            store_errors();
            native_context.report_warning(&format!(
                "Problem loading oid section {}",
                String::from_utf8_lossy(oid_section.as_bytes())
            ));
            return false;
        }
        for value_index in 0..ssl::OPENSSL_sk_num(value_stack) {
            let config_value =
                &*ssl::OPENSSL_sk_value(value_stack, value_index).cast::<ssl::CONF_VALUE>();
            if ssl::OBJ_sn2nid(config_value.name) == ssl::NID_undef
                && ssl::OBJ_ln2nid(config_value.name) == ssl::NID_undef
                && ssl::OBJ_create(config_value.value, config_value.name, config_value.name)
                    == ssl::NID_undef
            {
                store_errors();
                native_context.report_warning(&format!(
                    "Problem creating object {}={}",
                    String::from_utf8_lossy(&read_c_text(config_value.name)),
                    String::from_utf8_lossy(&read_c_text(config_value.value))
                ));
                return false;
            }
        }
    }
    true
}

/// `openssl_csr_export_to_file()`.
pub(crate) fn run_openssl_csr_export_to_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let output_path = read_path_parameter(native_context, 1)?;
    let has_no_text = native_context.read_bool_argument(2);
    let request_value = native_context.read_argument(0);
    let Some(request_holder) = read_request_argument(native_context, &request_value, 1)? else {
        native_context.report_warning("X.509 Certificate Signing Request cannot be retrieved");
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
    unsafe {
        if !has_no_text
            && ssl::X509_REQ_print(output_file.get_pointer(), request_holder.get_pointer()) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::PEM_write_bio_X509_REQ(output_file.get_pointer(), request_holder.get_pointer()) == 0
        {
            native_context.report_warning(&format!(
                "Error writing PEM to file {}",
                String::from_utf8_lossy(&file_path)
            ));
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
    }
    Ok(PhpValue::Bool(true))
}

/// `openssl_csr_export()`.
pub(crate) fn run_openssl_csr_export(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let has_no_text = native_context.read_bool_argument(2);
    let request_value = native_context.read_argument(0);
    let Some(request_holder) = read_request_argument(native_context, &request_value, 1)? else {
        native_context.report_warning("X.509 Certificate Signing Request cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    let output_bio = create_memory_bio();
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if !has_no_text
            && ssl::X509_REQ_print(output_bio.get_pointer(), request_holder.get_pointer()) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::PEM_write_bio_X509_REQ(output_bio.get_pointer(), request_holder.get_pointer()) == 0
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

/// `openssl_csr_sign()`.
pub(crate) fn run_openssl_csr_sign(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let day_count = native_context.read_int_argument(3);
    let option_array = match native_context.read_argument(4).resolve_reference() {
        PhpValue::Array(option_array) => Some(option_array),
        _ => None,
    };
    let serial_number = native_context.read_int_argument(5);
    let serial_hex = native_context
        .read_optional_string_argument(6)
        .map(|serial_text| serial_text.get_byte_slice().to_vec());
    let request_value = native_context.read_argument(0);
    let Some(request_holder) = read_request_argument(native_context, &request_value, 1)? else {
        native_context.report_warning("X.509 Certificate Signing Request cannot be retrieved");
        return Ok(PhpValue::Bool(false));
    };
    let issuer_value = native_context.read_argument(1).resolve_reference();
    let mut issuer_holder = None;
    if !matches!(issuer_value, PhpValue::Null) {
        issuer_holder = read_certificate_argument(native_context, &issuer_value, 2)?;
        if issuer_holder.is_none() {
            native_context.report_warning("X.509 Certificate cannot be retrieved");
            return Ok(PhpValue::Bool(false));
        }
    }
    let key_value = native_context.read_argument(2);
    let Some(private_key) = read_key_value(native_context, &key_value, false, Some(b""), 3)? else {
        native_context.report_warning("Cannot get private key from parameter 3");
        return Ok(PhpValue::Bool(false));
    };
    if let Some(issuer_holder) = &issuer_holder
        // SAFETY: plain OpenSSL call.
        && unsafe { ssl::X509_check_private_key(issuer_holder.get_pointer(), private_key.get_pointer()) } == 0
    {
        store_errors();
        native_context.report_warning("Private key does not correspond to signing cert");
        return Ok(PhpValue::Bool(false));
    }
    let maximum_days = c_long::MAX / 86400;
    if day_count < 0 || day_count > maximum_days {
        native_context.report_warning(&format!("Days must be between 0 and {maximum_days}"));
        return Ok(PhpValue::Bool(false));
    }
    let Some(request_config) = parse_request_config(native_context, option_array.as_ref())? else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL calls on valid handles.
    unsafe {
        let request_key =
            OwnedKey::create_from(ssl::X509_REQ_get_pubkey(request_holder.get_pointer()));
        if request_key.is_null() {
            store_errors();
            native_context.report_warning("Error unpacking public key");
            return Ok(PhpValue::Bool(false));
        }
        let verify_result =
            ssl::X509_REQ_verify(request_holder.get_pointer(), request_key.get_pointer());
        if verify_result < 0 {
            store_errors();
            native_context.report_warning("Signature verification problems");
            return Ok(PhpValue::Bool(false));
        }
        if verify_result == 0 {
            native_context.report_warning("Signature did not match the certificate request");
            return Ok(PhpValue::Bool(false));
        }
        let new_certificate = OwnedCertificate::create_from(ssl::X509_new());
        if new_certificate.is_null() {
            store_errors();
            native_context.report_warning("No memory");
            return Ok(PhpValue::Bool(false));
        }
        let certificate_pointer = new_certificate.get_pointer();
        if ssl::X509_set_version(certificate_pointer, 2) == 0 {
            return Ok(PhpValue::Bool(false));
        }
        if let Some(serial_hex) = &serial_hex {
            if serial_hex.len() > 200 {
                native_context.report_warning("Error parsing serial number because it is too long");
                return Ok(PhpValue::Bool(false));
            }
            let Some(input_bio) = crate::openssl_support::InputBio::create_from_bytes(serial_hex)
            else {
                store_errors();
                native_context
                    .report_warning("Error parsing serial number because memory allocation failed");
                return Ok(PhpValue::Bool(false));
            };
            let mut parse_buffer = [0 as std::ffi::c_char; 256];
            if ssl::a2i_ASN1_INTEGER(
                input_bio.get_pointer(),
                ssl::X509_get_serialNumber(certificate_pointer),
                parse_buffer.as_mut_ptr(),
                parse_buffer.len() as c_int,
            ) == 0
            {
                store_errors();
                native_context.report_warning("Error parsing serial number");
                return Ok(PhpValue::Bool(false));
            }
        } else if ssl::ASN1_INTEGER_set_int64(
            ssl::X509_get_serialNumber(certificate_pointer),
            serial_number,
        ) == 0
        {
            store_errors();
            native_context.report_warning("Error setting serial number");
            return Ok(PhpValue::Bool(false));
        }
        if ssl::X509_set_subject_name(
            certificate_pointer,
            ssl::X509_REQ_get_subject_name(request_holder.get_pointer()),
        ) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        let issuer_pointer = issuer_holder
            .as_ref()
            .map_or(certificate_pointer, |issuer_holder| {
                issuer_holder.get_pointer()
            });
        if ssl::X509_set_issuer_name(
            certificate_pointer,
            ssl::X509_get_subject_name(issuer_pointer),
        ) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::X509_gmtime_adj(ssl::X509_getm_notBefore(certificate_pointer), 0).is_null()
            || ssl::X509_gmtime_adj(
                ssl::X509_getm_notAfter(certificate_pointer),
                (60 * 60 * 24 * day_count) as c_long,
            )
            .is_null()
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::X509_set_pubkey(certificate_pointer, request_key.get_pointer()) == 0 {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if let Some(extensions_section) = &request_config.extensions_section
            && ssl::nphp_openssl_add_certificate_extensions(
                request_config.request_config.get_pointer(),
                extensions_section.as_ptr(),
                issuer_pointer,
                certificate_pointer,
                request_holder.get_pointer(),
            ) == 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        if ssl::X509_sign(
            certificate_pointer,
            private_key.get_pointer(),
            request_config.digest_pointer,
        ) == 0
        {
            store_errors();
            native_context.report_warning("Failed to sign it");
            return Ok(PhpValue::Bool(false));
        }
        make_certificate_object(native_context, new_certificate)
    }
}

/// php-src's `php_openssl_csr_add_subj_entry()`.
fn add_subject_entry(
    native_context: &mut dyn NativeContext,
    item_value: &PhpValue,
    subject_name: *mut ssl::X509_NAME,
    entry_nid: c_int,
) -> Result<bool, NativeError> {
    let item_text = native_context.convert_to_string(&item_value.resolve_reference())?;
    let item_c_text = make_c_text(item_text.get_byte_slice());
    // SAFETY: plain OpenSSL call; -1 reads up to the NUL.
    if unsafe {
        ssl::X509_NAME_add_entry_by_NID(
            subject_name,
            entry_nid,
            ssl::MBSTRING_UTF8,
            item_c_text.as_ptr().cast(),
            -1,
            -1,
            0,
        )
    } == 0
    {
        store_errors();
        native_context.report_warning(&format!(
            "dn: add_entry_by_NID {entry_nid} -> {} (failed; check error queue and value of string_mask OpenSSL option if illegal characters are reported)",
            String::from_utf8_lossy(item_c_text.as_bytes())
        ));
        return Ok(false);
    }
    Ok(true)
}

/// php-src's `php_openssl_csr_make()`.
fn make_request(
    native_context: &mut dyn NativeContext,
    request_config: &RequestConfig,
    request_pointer: *mut ssl::X509_REQ,
    distinguished_names: &PhpArray,
    extra_attributes: Option<&PhpArray>,
) -> Result<bool, NativeError> {
    let config_pointer = request_config.request_config.get_pointer();
    let section_text = request_config.section_name.as_c_str();
    // SAFETY: plain OpenSSL calls on valid handles.
    unsafe {
        let name_section = ssl::NCONF_get_string(
            config_pointer,
            section_text.as_ptr(),
            c"distinguished_name".as_ptr(),
        );
        if name_section.is_null() {
            store_errors();
            return Ok(false);
        }
        let name_stack = ssl::NCONF_get_section(config_pointer, name_section);
        if name_stack.is_null() {
            store_errors();
            return Ok(false);
        }
        let mut attribute_stack: *mut ssl::OPENSSL_STACK = std::ptr::null_mut();
        if let Some(attribute_section) =
            read_config_string(config_pointer, Some(section_text), c"attributes")
        {
            attribute_stack = ssl::NCONF_get_section(config_pointer, attribute_section.as_ptr());
            if attribute_stack.is_null() {
                store_errors();
                return Ok(false);
            }
        }
        if ssl::X509_REQ_set_version(request_pointer, 0) == 0 {
            store_errors();
            return Ok(false);
        }
        let subject_name = ssl::X509_NAME_new();
        if subject_name.is_null() {
            store_errors();
            return Ok(false);
        }
        struct NameGuard(*mut ssl::X509_NAME);
        impl Drop for NameGuard {
            fn drop(&mut self) {
                // SAFETY: the name is freed once.
                unsafe { ssl::X509_NAME_free(self.0) }
            }
        }
        let _name_guard = NameGuard(subject_name);
        let name_items: Vec<(ArrayKey, PhpValue)> = distinguished_names
            .iterate_entry_items()
            .map(|(item_key, item_value)| (item_key, item_value.clone()))
            .collect();
        for (item_key, item_value) in name_items {
            let ArrayKey::String(item_name) = item_key else {
                continue;
            };
            let name_text = make_c_text(item_name.get_byte_slice());
            let entry_nid = ssl::OBJ_txt2nid(name_text.as_ptr());
            if entry_nid == ssl::NID_undef {
                native_context.report_warning(&format!(
                    "dn: {} is not a recognized name",
                    String::from_utf8_lossy(name_text.as_bytes())
                ));
                continue;
            }
            if let PhpValue::Array(entry_list) = item_value.resolve_reference() {
                let entry_values: Vec<PhpValue> = entry_list
                    .iterate_entry_items()
                    .filter(|(entry_key, _)| matches!(entry_key, ArrayKey::Int(_)))
                    .map(|(_, entry_value)| entry_value.clone())
                    .collect();
                for entry_value in entry_values {
                    if !add_subject_entry(native_context, &entry_value, subject_name, entry_nid)? {
                        return Ok(false);
                    }
                }
            } else if !add_subject_entry(native_context, &item_value, subject_name, entry_nid)? {
                return Ok(false);
            }
        }
        for value_index in 0..ssl::OPENSSL_sk_num(name_stack) {
            let config_value =
                &*ssl::OPENSSL_sk_value(name_stack, value_index).cast::<ssl::CONF_VALUE>();
            let value_name = read_c_text(config_value.name);
            if value_name.len() < b"_default".len() + 1 || !value_name.ends_with(b"_default") {
                continue;
            }
            let mut type_name =
                value_name[..(value_name.len() - b"_default".len()).min(200)].to_vec();
            if let Some(separator_index) = type_name
                .iter()
                .position(|type_byte| matches!(type_byte, b':' | b',' | b'.'))
                && separator_index + 1 < type_name.len()
            {
                type_name = type_name[separator_index + 1..].to_vec();
            }
            let type_text = make_c_text(&type_name);
            let entry_nid = ssl::OBJ_txt2nid(type_text.as_ptr());
            if ssl::X509_NAME_get_index_by_NID(subject_name, entry_nid, -1) >= 0 {
                continue;
            }
            if ssl::X509_NAME_add_entry_by_txt(
                subject_name,
                type_text.as_ptr(),
                ssl::MBSTRING_UTF8,
                config_value.value.cast(),
                -1,
                -1,
                0,
            ) == 0
            {
                store_errors();
                native_context.report_warning(&format!(
                    "add_entry_by_txt {} -> {} (failed)",
                    String::from_utf8_lossy(type_text.as_bytes()),
                    String::from_utf8_lossy(&read_c_text(config_value.value))
                ));
                return Ok(false);
            }
            if ssl::X509_NAME_entry_count(subject_name) == 0 {
                native_context.report_warning("No objects specified in config file");
                return Ok(false);
            }
        }
        if ssl::X509_REQ_set_subject_name(request_pointer, subject_name) == 0 {
            store_errors();
            return Ok(false);
        }
        if let Some(extra_attributes) = extra_attributes {
            let attribute_items: Vec<(ArrayKey, PhpValue)> = extra_attributes
                .iterate_entry_items()
                .map(|(item_key, item_value)| (item_key, item_value.clone()))
                .collect();
            for (item_key, item_value) in attribute_items {
                let ArrayKey::String(item_name) = item_key else {
                    native_context
                        .report_warning("attributes: numeric fild names are not supported");
                    continue;
                };
                let name_text = make_c_text(item_name.get_byte_slice());
                let attribute_nid = ssl::OBJ_txt2nid(name_text.as_ptr());
                if attribute_nid == ssl::NID_undef {
                    native_context.report_warning(&format!(
                        "attributes: {} is not a recognized attribute name",
                        String::from_utf8_lossy(name_text.as_bytes())
                    ));
                    continue;
                }
                let item_text =
                    native_context.convert_to_string(&item_value.resolve_reference())?;
                let item_bytes = item_text.get_byte_slice();
                if ssl::X509_REQ_add1_attr_by_NID(
                    request_pointer,
                    attribute_nid,
                    ssl::MBSTRING_UTF8,
                    item_bytes.as_ptr(),
                    item_bytes.len() as c_int,
                ) == 0
                {
                    store_errors();
                    native_context.report_warning(&format!(
                        "attributes: add_attr_by_NID {attribute_nid} -> {} (failed)",
                        String::from_utf8_lossy(&make_c_text(item_bytes).into_bytes())
                    ));
                    return Ok(false);
                }
            }
            if !attribute_stack.is_null() {
                for value_index in 0..ssl::OPENSSL_sk_num(attribute_stack) {
                    let config_value = &*ssl::OPENSSL_sk_value(attribute_stack, value_index)
                        .cast::<ssl::CONF_VALUE>();
                    let attribute_nid = ssl::OBJ_txt2nid(config_value.name);
                    if ssl::X509_REQ_get_attr_by_NID(request_pointer, attribute_nid, -1) >= 0 {
                        continue;
                    }
                    if ssl::X509_REQ_add1_attr_by_txt(
                        request_pointer,
                        config_value.name,
                        ssl::MBSTRING_UTF8,
                        config_value.value.cast(),
                        -1,
                    ) == 0
                    {
                        store_errors();
                        native_context.report_warning(&format!(
                            "add1_attr_by_txt {} -> {} (failed; check error queue and value of string_mask OpenSSL option if illegal characters are reported)",
                            String::from_utf8_lossy(&read_c_text(config_value.name)),
                            String::from_utf8_lossy(&read_c_text(config_value.value))
                        ));
                        return Ok(false);
                    }
                }
            }
        }
        let private_key_pointer = request_config
            .private_key
            .as_ref()
            .map_or(std::ptr::null_mut(), OwnedKey::get_pointer);
        if ssl::X509_REQ_set_pubkey(request_pointer, private_key_pointer) == 0 {
            store_errors();
        }
    }
    Ok(true)
}

/// `openssl_csr_new()`.
pub(crate) fn run_openssl_csr_new(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let distinguished_names = native_context.read_array_argument(0);
    let option_array = match native_context.read_argument(2).resolve_reference() {
        PhpValue::Array(option_array) => Some(option_array),
        _ => None,
    };
    let extra_attributes = match native_context.read_argument(3).resolve_reference() {
        PhpValue::Array(extra_attributes) => Some(extra_attributes),
        _ => None,
    };
    let Some(mut request_config) = parse_request_config(native_context, option_array.as_ref())?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let key_value = native_context.read_argument(1).resolve_reference();
    if !matches!(key_value, PhpValue::Null) {
        request_config.private_key = read_key_value(native_context, &key_value, false, None, 2)?;
    }
    let mut has_made_key = false;
    if request_config.private_key.is_none() {
        generate_private_key(native_context, &mut request_config);
        has_made_key = true;
    }
    if request_config.private_key.is_none() {
        native_context.report_warning("Unable to generate a private key");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain OpenSSL call.
    let request_handle = OwnedRequest::create_from(unsafe { ssl::X509_REQ_new() });
    if request_handle.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    if !make_request(
        native_context,
        &request_config,
        request_handle.get_pointer(),
        &distinguished_names,
        extra_attributes.as_ref(),
    )? {
        return Ok(PhpValue::Bool(false));
    }
    if let Some(request_extensions_section) = &request_config.request_extensions_section
        // SAFETY: the glue runs php-src's calls on valid handles.
        && unsafe {
            ssl::nphp_openssl_add_request_extensions(
                request_config.request_config.get_pointer(),
                request_extensions_section.as_ptr(),
                request_handle.get_pointer(),
            )
        } == 0
    {
        store_errors();
        native_context.report_warning(&format!(
            "Error loading extension section {}",
            String::from_utf8_lossy(request_extensions_section.as_bytes())
        ));
        return Ok(PhpValue::Bool(false));
    }
    let private_key_pointer = request_config
        .private_key
        .as_ref()
        .map_or(std::ptr::null_mut(), OwnedKey::get_pointer);
    // SAFETY: plain OpenSSL call.
    let is_signed = unsafe {
        ssl::X509_REQ_sign(
            request_handle.get_pointer(),
            private_key_pointer,
            request_config.digest_pointer,
        )
    } != 0;
    let return_value = if is_signed {
        make_request_object(native_context, request_handle)?
    } else {
        store_errors();
        native_context.report_warning("Error signing request");
        PhpValue::Bool(true)
    };
    if has_made_key && let Some(private_key) = request_config.private_key.take() {
        let key_object = make_key_object(native_context, private_key, true)?;
        native_context.write_reference_argument(1, key_object);
    }
    Ok(return_value)
}

/// `openssl_csr_get_subject()`.
pub(crate) fn run_openssl_csr_get_subject(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let use_short_names = native_context.read_bool_argument(1);
    let request_value = native_context.read_argument(0);
    let Some(request_holder) = read_request_argument(native_context, &request_value, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL call.
    let subject_name = unsafe { ssl::X509_REQ_get_subject_name(request_holder.get_pointer()) };
    Ok(PhpValue::Array(collect_name_entries(
        subject_name,
        use_short_names,
    )))
}

/// `openssl_csr_get_public_key()`.
pub(crate) fn run_openssl_csr_get_public_key(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let request_value = native_context.read_argument(0);
    let Some(request_holder) = read_request_argument(native_context, &request_value, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    let library_context = get_library_context(native_context);
    // SAFETY: plain OpenSSL calls; php_openssl_extract_public_key()
    // round-trips the key through PEM.
    let public_key = unsafe {
        let original_key =
            OwnedKey::create_from(ssl::X509_REQ_get_pubkey(request_holder.get_pointer()));
        drop(request_holder);
        let output_bio = create_memory_bio();
        if original_key.is_null()
            || output_bio.is_null()
            || ssl::PEM_write_bio_PUBKEY(output_bio.get_pointer(), original_key.get_pointer()) == 0
        {
            OwnedKey::create_from(std::ptr::null_mut())
        } else {
            OwnedKey::create_from(crate::openssl_support::read_public_key_bio(
                library_context,
                output_bio.get_pointer(),
            ))
        }
    };
    if public_key.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    make_key_object(native_context, public_key, false)
}
