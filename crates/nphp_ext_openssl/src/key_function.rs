//! The `openssl_pkey_*()` functions (php-src's `openssl.c`) and the key
//! code of `openssl_backend_common.c` and `openssl_backend_v3.c`: keys
//! made from their parts, generated keys, their details, and key
//! agreement.

use std::ffi::{CStr, c_char, c_int};

use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeResult, PhpArray, PhpValue};
use nphp_openssl_sys as ssl;

use crate::openssl_state::{
    ensure_library_ready, get_library_context, has_pending_error, store_errors,
};
use crate::openssl_support::{
    OwnedBignum, OwnedKey, OwnedKeyContext, OwnedParameterBuilder, OwnedParameterList,
    check_file_path, check_int_length, create_memory_bio, create_value_error, find_named_value,
    make_bytes_value, make_key_object, open_output_file, read_bio_bytes, read_bytes_parameter,
    read_c_text, read_key_object, read_key_value, set_named_value,
};
use crate::request_function::{RequestConfig, parse_request_config};

/// php-src's `MIN_KEY_LENGTH`.
const MIN_KEY_LENGTH: i64 = 384;

/// php-src's `OPENSSL_KEYTYPE_*`.
pub(crate) const OPENSSL_KEYTYPE_RSA: i64 = 0;
const OPENSSL_KEYTYPE_DSA: i64 = 1;
const OPENSSL_KEYTYPE_DH: i64 = 2;
const OPENSSL_KEYTYPE_EC: i64 = 3;
const OPENSSL_KEYTYPE_X25519: i64 = 4;
const OPENSSL_KEYTYPE_ED25519: i64 = 5;
const OPENSSL_KEYTYPE_X448: i64 = 6;
const OPENSSL_KEYTYPE_ED448: i64 = 7;

/// php-src's `OPENSSL_PKEY_SET_BN`: a big number from a string element.
fn read_bignum_item(data_array: &PhpArray, item_name: &str) -> OwnedBignum {
    match find_named_value(data_array, item_name) {
        Some(PhpValue::String(number_bytes)) => {
            let number_bytes = number_bytes.get_byte_slice();
            // SAFETY: plain OpenSSL call.
            OwnedBignum::create_from(unsafe {
                ssl::BN_bin2bn(
                    number_bytes.as_ptr(),
                    number_bytes.len() as c_int,
                    std::ptr::null_mut(),
                )
            })
        }
        _ => OwnedBignum::create_from(std::ptr::null_mut()),
    }
}

fn push_bignum(
    parameter_builder: &OwnedParameterBuilder,
    parameter_name: &[u8],
    bignum: &OwnedBignum,
) -> bool {
    // SAFETY: plain OpenSSL call; the name is NUL-terminated.
    unsafe {
        ssl::OSSL_PARAM_BLD_push_BN(
            parameter_builder.get_pointer(),
            parameter_name.as_ptr().cast(),
            bignum.get_pointer(),
        ) != 0
    }
}

fn create_key_context_by_name(
    native_context: &dyn NativeContext,
    key_type: &CStr,
) -> OwnedKeyContext {
    // SAFETY: plain OpenSSL call.
    OwnedKeyContext::create_from(unsafe {
        ssl::EVP_PKEY_CTX_new_from_name(
            get_library_context(native_context),
            key_type.as_ptr(),
            std::ptr::null(),
        )
    })
}

fn create_key_context_from_key(
    native_context: &dyn NativeContext,
    key_pointer: *mut ssl::EVP_PKEY,
) -> OwnedKeyContext {
    // SAFETY: plain OpenSSL call.
    OwnedKeyContext::create_from(unsafe {
        ssl::EVP_PKEY_CTX_new_from_pkey(
            get_library_context(native_context),
            key_pointer,
            std::ptr::null(),
        )
    })
}

/// `EVP_PKEY_fromdata()` with a key pair selection.
fn make_key_from_parameters(
    key_context: &OwnedKeyContext,
    parameter_list: &OwnedParameterList,
) -> Option<OwnedKey> {
    let mut key_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
    // SAFETY: plain OpenSSL calls.
    let is_made = unsafe {
        ssl::EVP_PKEY_fromdata_init(key_context.get_pointer()) > 0
            && ssl::EVP_PKEY_fromdata(
                key_context.get_pointer(),
                &raw mut key_pointer,
                ssl::EVP_PKEY_KEYPAIR,
                parameter_list.get_pointer(),
            ) > 0
    };
    (is_made && !key_pointer.is_null()).then(|| OwnedKey::create_from(key_pointer))
}

fn generate_key(key_context: &OwnedKeyContext) -> Option<OwnedKey> {
    let mut key_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
    // SAFETY: plain OpenSSL calls.
    let is_made = unsafe {
        !key_context.is_null()
            && ssl::EVP_PKEY_keygen_init(key_context.get_pointer()) > 0
            && ssl::EVP_PKEY_keygen(key_context.get_pointer(), &raw mut key_pointer) > 0
    };
    (is_made && !key_pointer.is_null()).then(|| OwnedKey::create_from(key_pointer))
}

/// php-src's `php_openssl_pkey_init_rsa()`.
fn make_rsa_key(native_context: &dyn NativeContext, data_array: &PhpArray) -> Option<OwnedKey> {
    let key_context = create_key_context_by_name(native_context, c"RSA");
    // SAFETY: plain OpenSSL call.
    let parameter_builder =
        OwnedParameterBuilder::create_from(unsafe { ssl::OSSL_PARAM_BLD_new() });
    let modulus = read_bignum_item(data_array, "n");
    let public_exponent = read_bignum_item(data_array, "e");
    let private_exponent = read_bignum_item(data_array, "d");
    let first_prime = read_bignum_item(data_array, "p");
    let second_prime = read_bignum_item(data_array, "q");
    let first_exponent = read_bignum_item(data_array, "dmp1");
    let second_exponent = read_bignum_item(data_array, "dmq1");
    let coefficient = read_bignum_item(data_array, "iqmp");
    let made_key = (|| {
        if key_context.is_null()
            || parameter_builder.is_null()
            || modulus.is_null()
            || private_exponent.is_null()
        {
            return None;
        }
        push_bignum(&parameter_builder, ssl::OSSL_PKEY_PARAM_RSA_N, &modulus);
        push_bignum(
            &parameter_builder,
            ssl::OSSL_PKEY_PARAM_RSA_D,
            &private_exponent,
        );
        for (parameter_name, bignum) in [
            (ssl::OSSL_PKEY_PARAM_RSA_E, &public_exponent),
            (ssl::OSSL_PKEY_PARAM_RSA_FACTOR1, &first_prime),
            (ssl::OSSL_PKEY_PARAM_RSA_FACTOR2, &second_prime),
            (ssl::OSSL_PKEY_PARAM_RSA_EXPONENT1, &first_exponent),
            (ssl::OSSL_PKEY_PARAM_RSA_EXPONENT2, &second_exponent),
            (ssl::OSSL_PKEY_PARAM_RSA_COEFFICIENT1, &coefficient),
        ] {
            if !bignum.is_null() {
                push_bignum(&parameter_builder, parameter_name, bignum);
            }
        }
        // SAFETY: plain OpenSSL call.
        let parameter_list = OwnedParameterList::create_from(unsafe {
            ssl::OSSL_PARAM_BLD_to_param(parameter_builder.get_pointer())
        });
        if parameter_list.is_null() {
            return None;
        }
        make_key_from_parameters(&key_context, &parameter_list)
    })();
    store_errors();
    made_key
}

/// php-src's `php_openssl_pkey_init_dsa()` and `php_openssl_pkey_init_dh()`:
/// the key and whether it is private.
fn make_ffc_key(
    native_context: &dyn NativeContext,
    data_array: &PhpArray,
    is_dh: bool,
) -> Option<(OwnedKey, bool)> {
    let key_context =
        create_key_context_by_name(native_context, if is_dh { c"DH" } else { c"DSA" });
    // SAFETY: plain OpenSSL call.
    let parameter_builder =
        OwnedParameterBuilder::create_from(unsafe { ssl::OSSL_PARAM_BLD_new() });
    let prime_value = read_bignum_item(data_array, "p");
    let subprime_value = read_bignum_item(data_array, "q");
    let generator_value = read_bignum_item(data_array, "g");
    let private_value = read_bignum_item(data_array, "priv_key");
    let mut public_value = read_bignum_item(data_array, "pub_key");
    let made_key = (|| {
        if key_context.is_null()
            || parameter_builder.is_null()
            || prime_value.is_null()
            || generator_value.is_null()
            || (!is_dh && subprime_value.is_null())
        {
            return None;
        }
        push_bignum(&parameter_builder, ssl::OSSL_PKEY_PARAM_FFC_P, &prime_value);
        if is_dh {
            push_bignum(
                &parameter_builder,
                ssl::OSSL_PKEY_PARAM_FFC_G,
                &generator_value,
            );
            if !subprime_value.is_null() {
                push_bignum(
                    &parameter_builder,
                    ssl::OSSL_PKEY_PARAM_FFC_Q,
                    &subprime_value,
                );
            }
            if !private_value.is_null() {
                push_bignum(
                    &parameter_builder,
                    ssl::OSSL_PKEY_PARAM_PRIV_KEY,
                    &private_value,
                );
                if public_value.is_null() {
                    public_value =
                        compute_dh_public_value(&private_value, &generator_value, &prime_value)?;
                }
            }
            if !public_value.is_null() {
                push_bignum(
                    &parameter_builder,
                    ssl::OSSL_PKEY_PARAM_PUB_KEY,
                    &public_value,
                );
            }
        } else {
            push_bignum(
                &parameter_builder,
                ssl::OSSL_PKEY_PARAM_FFC_Q,
                &subprime_value,
            );
            push_bignum(
                &parameter_builder,
                ssl::OSSL_PKEY_PARAM_FFC_G,
                &generator_value,
            );
            if !public_value.is_null() {
                push_bignum(
                    &parameter_builder,
                    ssl::OSSL_PKEY_PARAM_PUB_KEY,
                    &public_value,
                );
                if !private_value.is_null() {
                    push_bignum(
                        &parameter_builder,
                        ssl::OSSL_PKEY_PARAM_PRIV_KEY,
                        &private_value,
                    );
                }
            }
        }
        // SAFETY: plain OpenSSL call.
        let parameter_list = OwnedParameterList::create_from(unsafe {
            ssl::OSSL_PARAM_BLD_to_param(parameter_builder.get_pointer())
        });
        if parameter_list.is_null() {
            return None;
        }
        let parameter_key = make_key_from_parameters(&key_context, &parameter_list)?;
        let has_given_key = if is_dh {
            !public_value.is_null() || !private_value.is_null()
        } else {
            !public_value.is_null()
        };
        if has_given_key {
            return Some((parameter_key, !private_value.is_null()));
        }
        let generate_context =
            create_key_context_from_key(native_context, parameter_key.get_pointer());
        generate_key(&generate_context).map(|generated_key| (generated_key, true))
    })();
    store_errors();
    made_key
}

/// php-src's `php_openssl_dh_pub_from_priv()`.
fn compute_dh_public_value(
    private_value: &OwnedBignum,
    generator_value: &OwnedBignum,
    prime_value: &OwnedBignum,
) -> Option<OwnedBignum> {
    // SAFETY: plain OpenSSL calls.
    unsafe {
        let public_value = OwnedBignum::create_from(ssl::BN_new());
        if public_value.is_null() {
            store_errors();
            return None;
        }
        let constant_time_value = OwnedBignum::create_from(ssl::BN_new());
        if constant_time_value.is_null() {
            store_errors();
            return None;
        }
        let bn_context = ssl::BN_CTX_new();
        if bn_context.is_null() {
            store_errors();
            return None;
        }
        ssl::BN_with_flags(
            constant_time_value.get_pointer(),
            private_value.get_pointer(),
            ssl::BN_FLG_CONSTTIME,
        );
        let is_computed = ssl::BN_mod_exp_mont(
            public_value.get_pointer(),
            generator_value.get_pointer(),
            constant_time_value.get_pointer(),
            prime_value.get_pointer(),
            bn_context,
            std::ptr::null_mut(),
        ) != 0;
        ssl::BN_CTX_free(bn_context);
        if !is_computed {
            store_errors();
            return None;
        }
        Some(public_value)
    }
}

/// php-src's `php_openssl_pkey_init_ec()`.
fn make_ec_key(
    native_context: &mut dyn NativeContext,
    data_array: &PhpArray,
) -> Option<(OwnedKey, bool)> {
    let library_context = get_library_context(native_context);
    let mut key_context = create_key_context_by_name(native_context, c"EC");
    // SAFETY: plain OpenSSL calls.
    let bn_context = unsafe { ssl::BN_CTX_new() };
    // SAFETY: plain OpenSSL call.
    let parameter_builder =
        OwnedParameterBuilder::create_from(unsafe { ssl::OSSL_PARAM_BLD_new() });
    let mut group_pointer: *mut ssl::EC_GROUP = std::ptr::null_mut();
    let mut generator_point: *mut ssl::EC_POINT = std::ptr::null_mut();
    let mut public_point: *mut ssl::EC_POINT = std::ptr::null_mut();
    let mut generator_buffer: *mut u8 = std::ptr::null_mut();
    let mut public_buffer: *mut u8 = std::ptr::null_mut();
    let private_value = read_bignum_item(data_array, "d");
    let x_value = read_bignum_item(data_array, "x");
    let y_value = read_bignum_item(data_array, "y");
    let mut kept_bignums: Vec<OwnedBignum> = Vec::new();
    // SAFETY: plain OpenSSL calls; every pointer is freed below.
    let made_key = unsafe {
        (|| {
            if key_context.is_null() || parameter_builder.is_null() || bn_context.is_null() {
                return None;
            }
            let curve_nid;
            let curve_name = match find_named_value(data_array, "curve_name") {
                Some(PhpValue::String(curve_name)) if !curve_name.is_empty() => Some(curve_name),
                _ => None,
            };
            if let Some(curve_name) = curve_name {
                let curve_text = crate::openssl_support::make_c_text(curve_name.get_byte_slice());
                curve_nid = ssl::OBJ_sn2nid(curve_text.as_ptr());
                if curve_nid == ssl::NID_undef {
                    native_context.report_warning(&format!(
                        "Unknown elliptic curve (short) name {}",
                        String::from_utf8_lossy(curve_text.as_bytes())
                    ));
                    return None;
                }
                group_pointer = ssl::EC_GROUP_new_by_curve_name_ex(
                    library_context,
                    std::ptr::null(),
                    curve_nid,
                );
                if group_pointer.is_null() {
                    return None;
                }
                if ssl::OSSL_PARAM_BLD_push_utf8_string(
                    parameter_builder.get_pointer(),
                    ssl::OSSL_PKEY_PARAM_GROUP_NAME.as_ptr().cast(),
                    curve_name.get_byte_slice().as_ptr().cast(),
                    curve_name.get_length(),
                ) == 0
                {
                    return None;
                }
            } else {
                let prime_value = read_bignum_item(data_array, "p");
                let a_value = read_bignum_item(data_array, "a");
                let b_value = read_bignum_item(data_array, "b");
                let order_value = read_bignum_item(data_array, "order");
                if prime_value.is_null()
                    || a_value.is_null()
                    || b_value.is_null()
                    || order_value.is_null()
                {
                    if prime_value.is_null()
                        && a_value.is_null()
                        && b_value.is_null()
                        && order_value.is_null()
                    {
                        native_context.report_warning("Missing params: curve_name");
                    } else {
                        native_context
                            .report_warning("Missing params: curve_name or p, a, b, order");
                    }
                    return None;
                }
                if !push_bignum(&parameter_builder, ssl::OSSL_PKEY_PARAM_EC_P, &prime_value)
                    || !push_bignum(&parameter_builder, ssl::OSSL_PKEY_PARAM_EC_A, &a_value)
                    || !push_bignum(&parameter_builder, ssl::OSSL_PKEY_PARAM_EC_B, &b_value)
                    || !push_bignum(
                        &parameter_builder,
                        ssl::OSSL_PKEY_PARAM_EC_ORDER,
                        &order_value,
                    )
                    || ssl::OSSL_PARAM_BLD_push_utf8_string(
                        parameter_builder.get_pointer(),
                        ssl::OSSL_PKEY_PARAM_EC_FIELD_TYPE.as_ptr().cast(),
                        ssl::SN_X9_62_prime_field.as_ptr().cast(),
                        0,
                    ) == 0
                {
                    return None;
                }
                group_pointer = ssl::EC_GROUP_new_curve_GFp(
                    prime_value.get_pointer(),
                    a_value.get_pointer(),
                    b_value.get_pointer(),
                    bn_context,
                );
                if group_pointer.is_null() {
                    return None;
                }
                generator_point = ssl::EC_POINT_new(group_pointer);
                if generator_point.is_null() {
                    return None;
                }
                match find_named_value(data_array, "generator") {
                    Some(PhpValue::String(generator_bytes)) if !generator_bytes.is_empty() => {
                        let generator_bytes = generator_bytes.get_byte_slice();
                        if ssl::EC_POINT_oct2point(
                            group_pointer,
                            generator_point,
                            generator_bytes.as_ptr(),
                            generator_bytes.len(),
                            bn_context,
                        ) == 0
                            || ssl::OSSL_PARAM_BLD_push_octet_string(
                                parameter_builder.get_pointer(),
                                ssl::OSSL_PKEY_PARAM_EC_GENERATOR.as_ptr().cast(),
                                generator_bytes.as_ptr().cast(),
                                generator_bytes.len(),
                            ) == 0
                        {
                            return None;
                        }
                    }
                    _ => {
                        let generator_x = read_bignum_item(data_array, "g_x");
                        let generator_y = read_bignum_item(data_array, "g_y");
                        if generator_x.is_null() || generator_y.is_null() {
                            native_context
                                .report_warning("Missing params: generator or g_x and g_y");
                            return None;
                        }
                        if ssl::EC_POINT_set_affine_coordinates(
                            group_pointer,
                            generator_point,
                            generator_x.get_pointer(),
                            generator_y.get_pointer(),
                            bn_context,
                        ) == 0
                        {
                            return None;
                        }
                        let buffer_length = ssl::EC_POINT_point2buf(
                            group_pointer,
                            generator_point,
                            ssl::POINT_CONVERSION_COMPRESSED,
                            &raw mut generator_buffer,
                            bn_context,
                        );
                        if buffer_length == 0
                            || ssl::OSSL_PARAM_BLD_push_octet_string(
                                parameter_builder.get_pointer(),
                                ssl::OSSL_PKEY_PARAM_EC_GENERATOR.as_ptr().cast(),
                                generator_buffer.cast(),
                                buffer_length,
                            ) == 0
                        {
                            return None;
                        }
                    }
                }
                if let Some(PhpValue::String(seed_bytes)) = find_named_value(data_array, "seed")
                    && !seed_bytes.is_empty()
                {
                    let seed_bytes = seed_bytes.get_byte_slice();
                    if ssl::EC_GROUP_set_seed(group_pointer, seed_bytes.as_ptr(), seed_bytes.len())
                        == 0
                        || ssl::OSSL_PARAM_BLD_push_octet_string(
                            parameter_builder.get_pointer(),
                            ssl::OSSL_PKEY_PARAM_EC_SEED.as_ptr().cast(),
                            seed_bytes.as_ptr().cast(),
                            seed_bytes.len(),
                        ) == 0
                    {
                        return None;
                    }
                }
                let cofactor_value = read_bignum_item(data_array, "cofactor");
                if (!cofactor_value.is_null()
                    && !push_bignum(
                        &parameter_builder,
                        ssl::OSSL_PKEY_PARAM_EC_COFACTOR,
                        &cofactor_value,
                    ))
                    || ssl::EC_GROUP_set_generator(
                        group_pointer,
                        generator_point,
                        order_value.get_pointer(),
                        cofactor_value.get_pointer(),
                    ) == 0
                {
                    return None;
                }
                curve_nid = ssl::EC_GROUP_check_named_curve(group_pointer, 0, bn_context);
                kept_bignums.extend([prime_value, a_value, b_value, order_value, cofactor_value]);
            }
            if curve_nid != ssl::NID_sm2 {
                if !private_value.is_null() {
                    public_point = ssl::EC_POINT_new(group_pointer);
                    if public_point.is_null()
                        || ssl::EC_POINT_mul(
                            group_pointer,
                            public_point,
                            private_value.get_pointer(),
                            std::ptr::null(),
                            std::ptr::null(),
                            bn_context,
                        ) == 0
                        || !push_bignum(
                            &parameter_builder,
                            ssl::OSSL_PKEY_PARAM_PRIV_KEY,
                            &private_value,
                        )
                    {
                        return None;
                    }
                } else if !x_value.is_null() && !y_value.is_null() {
                    public_point = ssl::EC_POINT_new(group_pointer);
                    if public_point.is_null()
                        || ssl::EC_POINT_set_affine_coordinates(
                            group_pointer,
                            public_point,
                            x_value.get_pointer(),
                            y_value.get_pointer(),
                            bn_context,
                        ) == 0
                    {
                        return None;
                    }
                }
                if !public_point.is_null() {
                    let buffer_length = ssl::EC_POINT_point2buf(
                        group_pointer,
                        public_point,
                        ssl::POINT_CONVERSION_COMPRESSED,
                        &raw mut public_buffer,
                        bn_context,
                    );
                    if buffer_length == 0
                        || ssl::OSSL_PARAM_BLD_push_octet_string(
                            parameter_builder.get_pointer(),
                            ssl::OSSL_PKEY_PARAM_PUB_KEY.as_ptr().cast(),
                            public_buffer.cast(),
                            buffer_length,
                        ) == 0
                    {
                        return None;
                    }
                }
            }
            let parameter_list = OwnedParameterList::create_from(ssl::OSSL_PARAM_BLD_to_param(
                parameter_builder.get_pointer(),
            ));
            if parameter_list.is_null() {
                return None;
            }
            let has_key_part =
                !private_value.is_null() || (!x_value.is_null() && !y_value.is_null());
            let mut parameter_key = OwnedKey::create_from(std::ptr::null_mut());
            if has_key_part {
                parameter_key = make_key_from_parameters(&key_context, &parameter_list)?;
                key_context = OwnedKeyContext::create_from(ssl::EVP_PKEY_CTX_new(
                    parameter_key.get_pointer(),
                    std::ptr::null_mut(),
                ));
                if key_context.is_null() {
                    return None;
                }
            }
            if ssl::EVP_PKEY_check(key_context.get_pointer()) > 0
                || ssl::EVP_PKEY_public_check_quick(key_context.get_pointer()) > 0
            {
                if parameter_key.is_null() {
                    return None;
                }
                return Some((parameter_key, !private_value.is_null()));
            }
            let mut generated_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
            if ssl::EVP_PKEY_keygen_init(key_context.get_pointer()) != 1
                || ssl::EVP_PKEY_CTX_set_params(
                    key_context.get_pointer(),
                    parameter_list.get_pointer(),
                ) != 1
                || ssl::EVP_PKEY_generate(key_context.get_pointer(), &raw mut generated_pointer)
                    != 1
            {
                return None;
            }
            Some((OwnedKey::create_from(generated_pointer), true))
        })()
    };
    store_errors();
    // SAFETY: frees what the steps above made.
    unsafe {
        ssl::BN_CTX_free(bn_context);
        ssl::EC_GROUP_free(group_pointer);
        ssl::EC_POINT_free(generator_point);
        ssl::EC_POINT_free(public_point);
        ssl::OPENSSL_free(generator_buffer.cast());
        ssl::OPENSSL_free(public_buffer.cast());
    }
    drop(kept_bignums);
    made_key
}

/// php-src's `php_openssl_pkey_object_curve_25519_448()`.
fn make_curve_key(
    native_context: &mut dyn NativeContext,
    curve_name: &CStr,
    data_array: &PhpArray,
) -> NativeResult {
    // SAFETY: plain OpenSSL call.
    let parameter_builder =
        OwnedParameterBuilder::create_from(unsafe { ssl::OSSL_PARAM_BLD_new() });
    let mut made_key: Option<(OwnedKey, bool)> = None;
    if !parameter_builder.is_null() {
        let private_bytes = find_named_value(data_array, "priv_key");
        let public_bytes = find_named_value(data_array, "pub_key");
        let mut is_pushed = true;
        for (parameter_name, item_value) in [
            (ssl::OSSL_PKEY_PARAM_PRIV_KEY, &private_bytes),
            (ssl::OSSL_PKEY_PARAM_PUB_KEY, &public_bytes),
        ] {
            if let Some(PhpValue::String(item_bytes)) = item_value
                && !item_bytes.is_empty()
                // SAFETY: plain OpenSSL call.
                && unsafe {
                    ssl::OSSL_PARAM_BLD_push_octet_string(
                        parameter_builder.get_pointer(),
                        parameter_name.as_ptr().cast(),
                        item_bytes.get_byte_slice().as_ptr().cast(),
                        item_bytes.get_length(),
                    )
                } == 0
            {
                is_pushed = false;
                break;
            }
        }
        if is_pushed {
            // SAFETY: plain OpenSSL call.
            let parameter_list = OwnedParameterList::create_from(unsafe {
                ssl::OSSL_PARAM_BLD_to_param(parameter_builder.get_pointer())
            });
            let key_context = create_key_context_by_name(native_context, curve_name);
            if !parameter_list.is_null() && !key_context.is_null() {
                made_key = if private_bytes.is_some() || public_bytes.is_some() {
                    make_key_from_parameters(&key_context, &parameter_list)
                        .map(|made_key| (made_key, private_bytes.is_some()))
                } else {
                    generate_key(&key_context).map(|made_key| (made_key, true))
                };
            }
        }
    }
    store_errors();
    match made_key {
        Some((made_key, is_private)) => make_key_object(native_context, made_key, is_private),
        None => Ok(PhpValue::Bool(false)),
    }
}

/// php-src's `php_openssl_generate_private_key()`: the key in
/// `request_config.private_key`, or `None` after a warning or error.
pub(crate) fn generate_private_key(
    native_context: &mut dyn NativeContext,
    request_config: &mut RequestConfig,
) -> bool {
    let key_type = request_config.private_key_type;
    if matches!(
        key_type,
        OPENSSL_KEYTYPE_RSA | OPENSSL_KEYTYPE_DH | OPENSSL_KEYTYPE_DSA
    ) && request_config.private_key_bits < MIN_KEY_LENGTH
    {
        native_context.report_warning(&format!(
            "Private key length must be at least {MIN_KEY_LENGTH} bits, configured to {}",
            request_config.private_key_bits
        ));
        return false;
    }
    let (evp_type, type_name): (c_int, &CStr) = match key_type {
        OPENSSL_KEYTYPE_RSA => (ssl::EVP_PKEY_RSA, c"RSA"),
        OPENSSL_KEYTYPE_DSA => (ssl::EVP_PKEY_DSA, c"DSA"),
        OPENSSL_KEYTYPE_DH => (ssl::EVP_PKEY_DH, c"DH"),
        OPENSSL_KEYTYPE_EC => (ssl::EVP_PKEY_EC, c"EC"),
        OPENSSL_KEYTYPE_X25519 => (ssl::EVP_PKEY_X25519, c"X25519"),
        OPENSSL_KEYTYPE_ED25519 => (ssl::EVP_PKEY_ED25519, c"ED25519"),
        OPENSSL_KEYTYPE_X448 => (ssl::EVP_PKEY_X448, c"X448"),
        OPENSSL_KEYTYPE_ED448 => (ssl::EVP_PKEY_ED448, c"ED448"),
        _ => {
            native_context.report_warning("Unsupported private key type");
            return false;
        }
    };
    let random_file =
        request_config.read_config_text(Some(&request_config.section_name), c"RANDFILE");
    let (random_file_name, is_seeded) = load_random_file(native_context, random_file.as_deref());
    let generated_key = generate_key_of_type(native_context, request_config, evp_type, type_name);
    if is_seeded && let Some(random_file_name) = random_file_name {
        // SAFETY: plain OpenSSL call.
        if unsafe { ssl::RAND_write_file(random_file_name.as_ptr()) } < 0 {
            store_errors();
            native_context.report_warning("Unable to write random state");
        }
    }
    match generated_key {
        Some(generated_key) => {
            request_config.private_key = Some(generated_key);
            true
        }
        None => false,
    }
}

fn generate_key_of_type(
    native_context: &mut dyn NativeContext,
    request_config: &RequestConfig,
    evp_type: c_int,
    type_name: &CStr,
) -> Option<OwnedKey> {
    let mut key_context = create_key_context_by_name(native_context, type_name);
    if key_context.is_null() {
        store_errors();
        return None;
    }
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if evp_type != ssl::EVP_PKEY_RSA {
            if ssl::EVP_PKEY_paramgen_init(key_context.get_pointer()) <= 0 {
                store_errors();
                return None;
            }
            let bit_count = request_config.private_key_bits as c_int;
            match evp_type {
                ssl::EVP_PKEY_DSA => {
                    if ssl::EVP_PKEY_CTX_set_dsa_paramgen_bits(key_context.get_pointer(), bit_count)
                        <= 0
                    {
                        store_errors();
                        return None;
                    }
                }
                ssl::EVP_PKEY_DH => {
                    if ssl::EVP_PKEY_CTX_set_dh_paramgen_prime_len(
                        key_context.get_pointer(),
                        bit_count,
                    ) <= 0
                    {
                        store_errors();
                        return None;
                    }
                }
                ssl::EVP_PKEY_EC => {
                    if request_config.curve_nid == ssl::NID_undef {
                        native_context
                            .report_warning("Missing configuration value: \"curve_name\" not set");
                        return None;
                    }
                    if ssl::EVP_PKEY_CTX_set_ec_paramgen_curve_nid(
                        key_context.get_pointer(),
                        request_config.curve_nid,
                    ) <= 0
                        || ssl::EVP_PKEY_CTX_set_ec_param_enc(
                            key_context.get_pointer(),
                            ssl::OPENSSL_EC_NAMED_CURVE,
                        ) <= 0
                    {
                        store_errors();
                        return None;
                    }
                }
                _ => {}
            }
            let mut parameter_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
            if ssl::EVP_PKEY_paramgen(key_context.get_pointer(), &raw mut parameter_pointer) <= 0 {
                store_errors();
                return None;
            }
            let parameter_key = OwnedKey::create_from(parameter_pointer);
            key_context = create_key_context_from_key(native_context, parameter_key.get_pointer());
            if key_context.is_null() {
                store_errors();
                return None;
            }
        }
        if ssl::EVP_PKEY_keygen_init(key_context.get_pointer()) <= 0 {
            store_errors();
            return None;
        }
        if evp_type == ssl::EVP_PKEY_RSA
            && ssl::EVP_PKEY_CTX_set_rsa_keygen_bits(
                key_context.get_pointer(),
                request_config.private_key_bits as c_int,
            ) <= 0
        {
            store_errors();
            return None;
        }
        let mut key_pointer: *mut ssl::EVP_PKEY = std::ptr::null_mut();
        if ssl::EVP_PKEY_keygen(key_context.get_pointer(), &raw mut key_pointer) <= 0 {
            store_errors();
            return None;
        }
        Some(OwnedKey::create_from(key_pointer))
    }
}

/// php-src's `php_openssl_load_rand_file()`: the file to write back and
/// whether it seeded the generator.
fn load_random_file(
    native_context: &mut dyn NativeContext,
    random_file: Option<&CStr>,
) -> (Option<std::ffi::CString>, bool) {
    let mut name_buffer = [0 as c_char; 4096];
    let file_name = match random_file {
        Some(random_file) => Some(random_file.to_owned()),
        None => {
            // SAFETY: the buffer holds MAXPATHLEN bytes.
            let name_pointer =
                unsafe { ssl::RAND_file_name(name_buffer.as_mut_ptr(), name_buffer.len()) };
            (!name_pointer.is_null())
                .then(|| std::ffi::CString::new(read_c_text(name_pointer)).unwrap_or_default())
        }
    };
    // SAFETY: plain OpenSSL calls.
    let is_loaded = file_name
        .as_ref()
        .is_some_and(|file_name| unsafe { ssl::RAND_load_file(file_name.as_ptr(), -1) } >= 0);
    if !is_loaded {
        // SAFETY: plain OpenSSL call.
        if unsafe { ssl::RAND_status() } == 0 {
            store_errors();
            native_context.report_warning("Unable to load random state; not enough random data!");
        }
        return (file_name, false);
    }
    (file_name, true)
}

/// `openssl_pkey_new()`.
pub(crate) fn run_openssl_pkey_new(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let option_array = match native_context.read_argument(0).resolve_reference() {
        PhpValue::Array(option_array) => Some(option_array),
        _ => None,
    };
    if let Some(option_array) = &option_array {
        if let Some(PhpValue::Array(data_array)) = find_named_value(option_array, "rsa") {
            return match make_rsa_key(native_context, &data_array) {
                Some(made_key) => make_key_object(native_context, made_key, true),
                None => Ok(PhpValue::Bool(false)),
            };
        }
        for (option_name, is_dh) in [("dsa", false), ("dh", true)] {
            if let Some(PhpValue::Array(data_array)) = find_named_value(option_array, option_name) {
                return match make_ffc_key(native_context, &data_array, is_dh) {
                    Some((made_key, is_private)) => {
                        make_key_object(native_context, made_key, is_private)
                    }
                    None => Ok(PhpValue::Bool(false)),
                };
            }
        }
        if let Some(PhpValue::Array(data_array)) = find_named_value(option_array, "ec") {
            return match make_ec_key(native_context, &data_array) {
                Some((made_key, is_private)) => {
                    make_key_object(native_context, made_key, is_private)
                }
                None => Ok(PhpValue::Bool(false)),
            };
        }
        for (option_name, curve_name) in [
            ("x25519", c"X25519"),
            ("ed25519", c"ED25519"),
            ("x448", c"X448"),
            ("ed448", c"ED448"),
        ] {
            if let Some(PhpValue::Array(data_array)) = find_named_value(option_array, option_name) {
                return make_curve_key(native_context, curve_name, &data_array);
            }
        }
    }
    let Some(mut request_config) = parse_request_config(native_context, option_array.as_ref())?
    else {
        return Ok(PhpValue::Bool(false));
    };
    if generate_private_key(native_context, &mut request_config)
        && let Some(private_key) = request_config.private_key.take()
    {
        return make_key_object(native_context, private_key, true);
    }
    Ok(PhpValue::Bool(false))
}

/// The cipher `openssl_pkey_export()` encrypts with: the configured one,
/// Triple DES by default, none without a passphrase.
fn pick_export_cipher(
    request_config: &RequestConfig,
    has_passphrase: bool,
) -> *const ssl::EVP_CIPHER {
    if !has_passphrase || !request_config.encrypt_private_key {
        return std::ptr::null();
    }
    match &request_config.private_key_cipher {
        Some(cipher_handle) => cipher_handle.get_pointer(),
        None => {
            // SAFETY: a built-in cipher.
            unsafe { ssl::EVP_des_ede3_cbc() }
        }
    }
}

fn write_private_key_pem(
    bio_pointer: *mut ssl::BIO,
    key_pointer: *mut ssl::EVP_PKEY,
    cipher_pointer: *const ssl::EVP_CIPHER,
    passphrase_bytes: Option<&[u8]>,
) -> bool {
    let (passphrase_pointer, passphrase_length) = match passphrase_bytes {
        Some(passphrase_bytes) => (passphrase_bytes.as_ptr(), passphrase_bytes.len() as c_int),
        None => (std::ptr::null(), 0),
    };
    // SAFETY: plain OpenSSL call.
    unsafe {
        ssl::PEM_write_bio_PrivateKey(
            bio_pointer,
            key_pointer,
            cipher_pointer,
            passphrase_pointer,
            passphrase_length,
            None,
            std::ptr::null_mut(),
        ) != 0
    }
}

/// `openssl_pkey_export_to_file()`.
pub(crate) fn run_openssl_pkey_export_to_file(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    ensure_library_ready();
    let output_path = crate::openssl_support::read_path_parameter(native_context, 1)?;
    let passphrase_bytes = native_context
        .read_optional_string_argument(2)
        .map(|passphrase_text| passphrase_text.get_byte_slice().to_vec());
    let option_array = match native_context.read_argument(3).resolve_reference() {
        PhpValue::Array(option_array) => Some(option_array),
        _ => None,
    };
    check_int_length(
        native_context,
        passphrase_bytes.as_ref().map_or(0, Vec::len),
        "passphrase",
        3,
    )?;
    let key_value = native_context.read_argument(0);
    let Some(key_handle) = read_key_value(
        native_context,
        &key_value,
        false,
        passphrase_bytes.as_deref(),
        1,
    )?
    else {
        if !has_pending_error() {
            native_context.report_warning("Cannot get key from parameter 1");
        }
        return Ok(PhpValue::Bool(false));
    };
    let Some(file_path) = check_file_path(native_context, &output_path, 2, false, false, None)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(request_config) = parse_request_config(native_context, option_array.as_ref())? else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(output_file) = open_output_file(native_context, &file_path) else {
        store_errors();
        return Ok(PhpValue::Bool(false));
    };
    let cipher_pointer = pick_export_cipher(&request_config, passphrase_bytes.is_some());
    let is_written = write_private_key_pem(
        output_file.get_pointer(),
        key_handle.get_pointer(),
        cipher_pointer,
        passphrase_bytes.as_deref(),
    );
    if !is_written {
        store_errors();
    }
    Ok(PhpValue::Bool(is_written))
}

/// `openssl_pkey_export()`.
pub(crate) fn run_openssl_pkey_export(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let passphrase_bytes = native_context
        .read_optional_string_argument(2)
        .map(|passphrase_text| passphrase_text.get_byte_slice().to_vec());
    let option_array = match native_context.read_argument(3).resolve_reference() {
        PhpValue::Array(option_array) => Some(option_array),
        _ => None,
    };
    check_int_length(
        native_context,
        passphrase_bytes.as_ref().map_or(0, Vec::len),
        "passphrase",
        3,
    )?;
    let key_value = native_context.read_argument(0);
    let Some(key_handle) = read_key_value(
        native_context,
        &key_value,
        false,
        passphrase_bytes.as_deref(),
        1,
    )?
    else {
        if !has_pending_error() {
            native_context.report_warning("Cannot get key from parameter 1");
        }
        return Ok(PhpValue::Bool(false));
    };
    let Some(request_config) = parse_request_config(native_context, option_array.as_ref())? else {
        return Ok(PhpValue::Bool(false));
    };
    let output_bio = create_memory_bio();
    if output_bio.is_null() {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    let cipher_pointer = pick_export_cipher(&request_config, passphrase_bytes.is_some());
    if !write_private_key_pem(
        output_bio.get_pointer(),
        key_handle.get_pointer(),
        cipher_pointer,
        passphrase_bytes.as_deref(),
    ) {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    native_context.write_reference_argument(
        1,
        make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
    );
    Ok(PhpValue::Bool(true))
}

/// `openssl_pkey_get_public()` and `openssl_get_publickey()`.
pub(crate) fn run_openssl_pkey_get_public(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let key_value = native_context.read_argument(0);
    match read_key_value(native_context, &key_value, true, None, 1)? {
        Some(public_key) => make_key_object(native_context, public_key, false),
        None => Ok(PhpValue::Bool(false)),
    }
}

/// `openssl_pkey_free()` and `openssl_free_key()`: nothing since PHP 8.0.
pub(crate) fn run_openssl_pkey_free(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// `openssl_pkey_get_private()` and `openssl_get_privatekey()`.
pub(crate) fn run_openssl_pkey_get_private(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let passphrase_bytes = match native_context.read_argument(1).resolve_reference() {
        PhpValue::String(passphrase_text) => Some(passphrase_text.get_byte_slice().to_vec()),
        PhpValue::Null if native_context.is_argument_passed(1) => None,
        _ => Some(Vec::new()),
    };
    if let Some(passphrase_bytes) = &passphrase_bytes {
        check_int_length(native_context, passphrase_bytes.len(), "passphrase", 2)?;
    }
    let key_value = native_context.read_argument(0);
    match read_key_value(
        native_context,
        &key_value,
        false,
        passphrase_bytes.as_deref(),
        1,
    )? {
        Some(private_key) => make_key_object(native_context, private_key, true),
        None => Ok(PhpValue::Bool(false)),
    }
}

fn copy_bignum_parameter(
    target_array: &mut PhpArray,
    key_pointer: *mut ssl::EVP_PKEY,
    parameter_name: &[u8],
    item_name: &[u8],
) {
    let mut bignum_pointer: *mut ssl::BIGNUM = std::ptr::null_mut();
    // SAFETY: plain OpenSSL calls; the number is freed after.
    unsafe {
        if ssl::EVP_PKEY_get_bn_param(
            key_pointer,
            parameter_name.as_ptr().cast(),
            &raw mut bignum_pointer,
        ) > 0
        {
            if !bignum_pointer.is_null() {
                let byte_count = (ssl::BN_num_bits(bignum_pointer) + 7) / 8;
                let mut number_bytes = vec![0u8; byte_count.max(0) as usize];
                ssl::BN_bn2bin(bignum_pointer, number_bytes.as_mut_ptr());
                set_named_value(target_array, item_name, make_bytes_value(number_bytes));
            }
            ssl::BN_free(bignum_pointer);
        }
    }
}

fn copy_octet_parameter(
    target_array: &mut PhpArray,
    key_pointer: *mut ssl::EVP_PKEY,
    parameter_name: &[u8],
    item_name: &[u8],
) {
    let mut value_buffer = [0u8; 64];
    let mut value_length: usize = 0;
    // SAFETY: the buffer holds 64 bytes.
    if unsafe {
        ssl::EVP_PKEY_get_octet_string_param(
            key_pointer,
            parameter_name.as_ptr().cast(),
            value_buffer.as_mut_ptr(),
            value_buffer.len(),
            &raw mut value_length,
        )
    } > 0
    {
        set_named_value(
            target_array,
            item_name,
            make_bytes_value(value_buffer[..value_length].to_vec()),
        );
    }
}

/// php-src's `php_openssl_pkey_get_details()`: adds the key's parts and
/// returns its `OPENSSL_KEYTYPE_*`.
fn add_key_details(detail_array: &mut PhpArray, key_pointer: *mut ssl::EVP_PKEY) -> i64 {
    // SAFETY: plain OpenSSL calls on a valid key.
    let base_id = unsafe {
        if ssl::EVP_PKEY_get_id(key_pointer) != ssl::EVP_PKEY_KEYMGMT {
            ssl::EVP_PKEY_get_base_id(key_pointer)
        } else {
            let type_name = ssl::EVP_PKEY_get0_type_name(key_pointer);
            let mut base_id = 0;
            if !type_name.is_null() {
                let type_nid = ssl::OBJ_txt2nid(type_name);
                if type_nid != ssl::NID_undef {
                    base_id = ssl::EVP_PKEY_type(type_nid);
                }
            }
            base_id
        }
    };
    let mut part_array = PhpArray::create_empty();
    let (key_type, part_name): (i64, &[u8]) = match base_id {
        ssl::EVP_PKEY_RSA => {
            for (parameter_name, item_name) in [
                (ssl::OSSL_PKEY_PARAM_RSA_N, b"n".as_slice()),
                (ssl::OSSL_PKEY_PARAM_RSA_E, b"e"),
                (ssl::OSSL_PKEY_PARAM_RSA_D, b"d"),
                (ssl::OSSL_PKEY_PARAM_RSA_FACTOR1, b"p"),
                (ssl::OSSL_PKEY_PARAM_RSA_FACTOR2, b"q"),
                (ssl::OSSL_PKEY_PARAM_RSA_EXPONENT1, b"dmp1"),
                (ssl::OSSL_PKEY_PARAM_RSA_EXPONENT2, b"dmq1"),
                (ssl::OSSL_PKEY_PARAM_RSA_COEFFICIENT1, b"iqmp"),
            ] {
                copy_bignum_parameter(&mut part_array, key_pointer, parameter_name, item_name);
            }
            (OPENSSL_KEYTYPE_RSA, b"rsa")
        }
        ssl::EVP_PKEY_DSA => {
            for (parameter_name, item_name) in [
                (ssl::OSSL_PKEY_PARAM_FFC_P, b"p".as_slice()),
                (ssl::OSSL_PKEY_PARAM_FFC_Q, b"q"),
                (ssl::OSSL_PKEY_PARAM_FFC_G, b"g"),
                (ssl::OSSL_PKEY_PARAM_PRIV_KEY, b"priv_key"),
                (ssl::OSSL_PKEY_PARAM_PUB_KEY, b"pub_key"),
            ] {
                copy_bignum_parameter(&mut part_array, key_pointer, parameter_name, item_name);
            }
            (OPENSSL_KEYTYPE_DSA, b"dsa")
        }
        ssl::EVP_PKEY_DH => {
            for (parameter_name, item_name) in [
                (ssl::OSSL_PKEY_PARAM_FFC_P, b"p".as_slice()),
                (ssl::OSSL_PKEY_PARAM_FFC_G, b"g"),
                (ssl::OSSL_PKEY_PARAM_PRIV_KEY, b"priv_key"),
                (ssl::OSSL_PKEY_PARAM_PUB_KEY, b"pub_key"),
            ] {
                copy_bignum_parameter(&mut part_array, key_pointer, parameter_name, item_name);
            }
            (OPENSSL_KEYTYPE_DH, b"dh")
        }
        ssl::EVP_PKEY_EC => {
            let mut name_buffer = [0 as c_char; 64];
            let mut name_length: usize = 0;
            // SAFETY: the buffer holds 64 bytes.
            if unsafe {
                ssl::EVP_PKEY_get_utf8_string_param(
                    key_pointer,
                    ssl::OSSL_PKEY_PARAM_GROUP_NAME.as_ptr().cast(),
                    name_buffer.as_mut_ptr(),
                    name_buffer.len(),
                    &raw mut name_length,
                )
            } > 0
            {
                let curve_name: Vec<u8> = name_buffer[..name_length]
                    .iter()
                    .map(|name_byte| *name_byte as u8)
                    .collect();
                set_named_value(
                    &mut part_array,
                    b"curve_name",
                    make_bytes_value(curve_name.clone()),
                );
                let curve_text = crate::openssl_support::make_c_text(&curve_name);
                // SAFETY: plain OpenSSL calls.
                unsafe {
                    let curve_nid = ssl::OBJ_sn2nid(curve_text.as_ptr());
                    if curve_nid != ssl::NID_undef {
                        let curve_object = ssl::OBJ_nid2obj(curve_nid);
                        if !curve_object.is_null() {
                            let mut oid_buffer = [0 as c_char; 80];
                            let oid_length = ssl::OBJ_obj2txt(
                                oid_buffer.as_mut_ptr(),
                                oid_buffer.len() as c_int,
                                curve_object,
                                1,
                            );
                            let oid_bytes: Vec<u8> = oid_buffer[..oid_length.clamp(0, 79) as usize]
                                .iter()
                                .map(|oid_byte| *oid_byte as u8)
                                .collect();
                            set_named_value(
                                &mut part_array,
                                b"curve_oid",
                                make_bytes_value(oid_bytes),
                            );
                            ssl::ASN1_OBJECT_free(curve_object);
                        }
                    }
                }
            }
            for (parameter_name, item_name) in [
                (ssl::OSSL_PKEY_PARAM_EC_PUB_X, b"x".as_slice()),
                (ssl::OSSL_PKEY_PARAM_EC_PUB_Y, b"y"),
                (ssl::OSSL_PKEY_PARAM_PRIV_KEY, b"d"),
            ] {
                copy_bignum_parameter(&mut part_array, key_pointer, parameter_name, item_name);
            }
            (OPENSSL_KEYTYPE_EC, b"ec")
        }
        ssl::EVP_PKEY_X25519 | ssl::EVP_PKEY_ED25519 | ssl::EVP_PKEY_X448 | ssl::EVP_PKEY_ED448 => {
            copy_octet_parameter(
                &mut part_array,
                key_pointer,
                ssl::OSSL_PKEY_PARAM_PRIV_KEY,
                b"priv_key",
            );
            copy_octet_parameter(
                &mut part_array,
                key_pointer,
                ssl::OSSL_PKEY_PARAM_PUB_KEY,
                b"pub_key",
            );
            match base_id {
                ssl::EVP_PKEY_X25519 => (OPENSSL_KEYTYPE_X25519, b"x25519"),
                ssl::EVP_PKEY_ED25519 => (OPENSSL_KEYTYPE_ED25519, b"ed25519"),
                ssl::EVP_PKEY_X448 => (OPENSSL_KEYTYPE_X448, b"x448"),
                _ => (OPENSSL_KEYTYPE_ED448, b"ed448"),
            }
        }
        _ => return -1,
    };
    set_named_value(detail_array, part_name, PhpValue::Array(part_array));
    key_type
}

/// `openssl_pkey_get_details()`.
pub(crate) fn run_openssl_pkey_get_details(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let Some((key_pointer, _)) = read_key_object(&native_context.read_argument(0)) else {
        return Ok(PhpValue::Bool(false));
    };
    let output_bio = create_memory_bio();
    // SAFETY: plain OpenSSL call.
    if output_bio.is_null()
        || unsafe { ssl::PEM_write_bio_PUBKEY(output_bio.get_pointer(), key_pointer) } == 0
    {
        store_errors();
        return Ok(PhpValue::Bool(false));
    }
    let mut detail_array = PhpArray::create_empty();
    // SAFETY: plain OpenSSL call.
    let bit_count = unsafe { ssl::EVP_PKEY_get_bits(key_pointer) };
    set_named_value(
        &mut detail_array,
        b"bits",
        PhpValue::Int(i64::from(bit_count)),
    );
    set_named_value(
        &mut detail_array,
        b"key",
        make_bytes_value(read_bio_bytes(output_bio.get_pointer())),
    );
    let key_type = add_key_details(&mut detail_array, key_pointer);
    set_named_value(&mut detail_array, b"type", PhpValue::Int(key_type));
    Ok(PhpValue::Array(detail_array))
}

/// php-src's `php_openssl_pkey_derive()`.
fn derive_shared_key(
    key_pointer: *mut ssl::EVP_PKEY,
    peer_key_pointer: *mut ssl::EVP_PKEY,
    requested_size: usize,
) -> Option<Vec<u8>> {
    // SAFETY: plain OpenSSL calls on valid keys.
    unsafe {
        let key_context =
            OwnedKeyContext::create_from(ssl::EVP_PKEY_CTX_new(key_pointer, std::ptr::null_mut()));
        if key_context.is_null() {
            return None;
        }
        let mut key_size = requested_size;
        if ssl::EVP_PKEY_derive_init(key_context.get_pointer()) <= 0
            || ssl::EVP_PKEY_derive_set_peer(key_context.get_pointer(), peer_key_pointer) <= 0
            || (key_size == 0
                && ssl::EVP_PKEY_derive(
                    key_context.get_pointer(),
                    std::ptr::null_mut(),
                    &raw mut key_size,
                ) <= 0)
        {
            store_errors();
            return None;
        }
        let mut shared_key = vec![0u8; key_size + 1];
        if ssl::EVP_PKEY_derive(
            key_context.get_pointer(),
            shared_key.as_mut_ptr(),
            &raw mut key_size,
        ) <= 0
        {
            store_errors();
            return None;
        }
        shared_key.truncate(key_size);
        Some(shared_key)
    }
}

/// `openssl_dh_compute_key()`.
pub(crate) fn run_openssl_dh_compute_key(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let public_bytes = read_bytes_parameter(native_context, 0);
    check_int_length(native_context, public_bytes.len(), "pub_key", 1)?;
    let Some((key_pointer, _)) = read_key_object(&native_context.read_argument(1)) else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: plain OpenSSL calls.
    unsafe {
        if ssl::EVP_PKEY_get_base_id(key_pointer) != ssl::EVP_PKEY_DH {
            return Ok(PhpValue::Bool(false));
        }
        let peer_key = OwnedKey::create_from(ssl::EVP_PKEY_new());
        if peer_key.is_null()
            || ssl::EVP_PKEY_copy_parameters(peer_key.get_pointer(), key_pointer) <= 0
            || ssl::EVP_PKEY_set1_encoded_public_key(
                peer_key.get_pointer(),
                public_bytes.as_ptr(),
                public_bytes.len(),
            ) <= 0
        {
            store_errors();
            return Ok(PhpValue::Bool(false));
        }
        Ok(
            match derive_shared_key(key_pointer, peer_key.get_pointer(), 0) {
                Some(shared_key) => make_bytes_value(shared_key),
                None => PhpValue::Bool(false),
            },
        )
    }
}

/// `openssl_pkey_derive()`.
pub(crate) fn run_openssl_pkey_derive(native_context: &mut dyn NativeContext) -> NativeResult {
    ensure_library_ready();
    let key_length = native_context.read_int_argument(2);
    if native_context.get_argument_count() == 3 {
        native_context.report_deprecation(
            "the $key_length parameter is deprecated as it is either ignored or truncates the key",
        );
    }
    if key_length < 0 {
        return Err(create_value_error(
            native_context,
            3,
            "must be greater than or equal to 0",
        ));
    }
    let private_value = native_context.read_argument(1);
    let Some(private_key) = read_key_value(native_context, &private_value, false, Some(b""), 2)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let peer_value = native_context.read_argument(0);
    let Some(peer_key) = read_key_value(native_context, &peer_value, true, None, 1)? else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(
        match derive_shared_key(
            private_key.get_pointer(),
            peer_key.get_pointer(),
            key_length as usize,
        ) {
            Some(shared_key) => make_bytes_value(shared_key),
            None => PhpValue::Bool(false),
        },
    )
}
