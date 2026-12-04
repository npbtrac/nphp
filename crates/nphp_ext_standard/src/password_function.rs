//! `crypt()` and the `password_*()` functions: bcrypt (the default),
//! Argon2i and Argon2id (with libargon2, as PHP), and the older `crypt()`
//! formats for verifying.

use std::ffi::{CStr, CString, c_void};

use nphp_argon2_sys as argon2_ffi;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

/// PHP 8.4's default bcrypt cost.
const DEFAULT_BCRYPT_COST: i64 = 12;
const DEFAULT_ARGON_MEMORY_COST: i64 = 65536;
const DEFAULT_ARGON_TIME_COST: i64 = 4;
const DEFAULT_ARGON_THREAD_COUNT: i64 = 1;
/// libargon2's `ARGON2_MIN_MEMORY` and `ARGON2_MAX_MEMORY` (KiB),
/// `ARGON2_MAX_TIME` and `ARGON2_MAX_LANES`.
const MIN_ARGON_MEMORY_COST: i64 = 8;
const MAX_ARGON_MEMORY_COST: i64 = 0xFFFF_FFFF;
const MAX_ARGON_TIME_COST: i64 = 0xFFFF_FFFF;
const MAX_ARGON_LANE_COUNT: i64 = 0xFF_FFFF;
/// The salt and raw hash lengths PHP uses.
const ARGON_SALT_LENGTH: usize = 16;
const ARGON_HASH_LENGTH: usize = 32;

/// `crypt()`'s hash of a password with a setting string (`$2y$10$...`,
/// `$6$salt$`, a two-character DES salt, ...). `None` when the setting
/// is invalid.
pub fn compute_crypt_hash(password_bytes: &[u8], setting_text: &str) -> Option<String> {
    let setting_bytes = setting_text.as_bytes();
    if setting_bytes.starts_with(b"$2a$")
        || setting_bytes.starts_with(b"$2b$")
        || setting_bytes.starts_with(b"$2x$")
        || setting_bytes.starts_with(b"$2y$")
    {
        // pwhash writes `$2y$` for every variant: keep the one asked for.
        let normalized_setting = format!("$2y${}", &setting_text[4..]);
        let hashed_text =
            pwhash::bcrypt::hash_with(normalized_setting.as_str(), password_bytes).ok()?;
        return Some(format!("{}{}", &setting_text[..4], &hashed_text[4..]));
    }
    #[allow(deprecated)]
    let hash_result = if setting_bytes.starts_with(b"$1$") {
        pwhash::md5_crypt::hash_with(setting_text, password_bytes)
    } else if setting_bytes.starts_with(b"$5$") {
        pwhash::sha256_crypt::hash_with(setting_text, password_bytes)
    } else if setting_bytes.starts_with(b"$6$") {
        pwhash::sha512_crypt::hash_with(setting_text, password_bytes)
    } else if setting_bytes.first() == Some(&b'_') {
        pwhash::bsdi_crypt::hash_with(setting_text, password_bytes)
    } else if setting_bytes.len() >= 2
        && setting_bytes[..2]
            .iter()
            .all(|salt_byte| salt_byte.is_ascii_alphanumeric() || matches!(salt_byte, b'.' | b'/'))
    {
        pwhash::unix_crypt::hash_with(&setting_text[..2], password_bytes)
    } else {
        return None;
    };
    hash_result.ok()
}

/// `crypt(string $string, string $salt): string`
pub fn run_crypt(native_context: &mut dyn NativeContext) -> NativeResult {
    let password_text = native_context.read_string_argument(0);
    let salt_text = native_context.read_string_argument(1);
    let setting_text = salt_text.convert_to_lossy_text();
    Ok(
        match compute_crypt_hash(password_text.get_byte_slice(), &setting_text) {
            Some(hashed_text) => PhpValue::from(hashed_text.as_str()),
            // An invalid setting gives "*0" (or "*1" when the setting is "*0").
            None => PhpValue::from(if setting_text.starts_with("*0") {
                "*1"
            } else {
                "*0"
            }),
        },
    )
}

/// The algorithm of a `password_hash()` call.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PasswordAlgo {
    Bcrypt,
    Argon2i,
    Argon2id,
}

impl PasswordAlgo {
    fn get_algo_name(self) -> &'static str {
        match self {
            PasswordAlgo::Bcrypt => "2y",
            PasswordAlgo::Argon2i => "argon2i",
            PasswordAlgo::Argon2id => "argon2id",
        }
    }
}

fn read_password_algo(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<PasswordAlgo, NativeError> {
    match native_context.read_argument(parameter_index) {
        PhpValue::Null => Ok(PasswordAlgo::Bcrypt),
        PhpValue::Int(1) => Ok(PasswordAlgo::Bcrypt),
        PhpValue::Int(2) => Ok(PasswordAlgo::Argon2i),
        PhpValue::Int(3) => Ok(PasswordAlgo::Argon2id),
        PhpValue::String(algo_name) if algo_name.get_byte_slice() == b"2y" => {
            Ok(PasswordAlgo::Bcrypt)
        }
        PhpValue::String(algo_name) if algo_name.get_byte_slice() == b"argon2i" => {
            Ok(PasswordAlgo::Argon2i)
        }
        PhpValue::String(algo_name) if algo_name.get_byte_slice() == b"argon2id" => {
            Ok(PasswordAlgo::Argon2id)
        }
        _ => Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "algo",
            "must be a valid password hashing algorithm",
        )),
    }
}

/// An int option of the `$options` array, with its default.
fn read_int_option(
    native_context: &mut dyn NativeContext,
    option_array: &PhpArray,
    option_name: &str,
    default_value: i64,
) -> i64 {
    match option_array.get_value(&ArrayKey::String(PhpString::from(option_name))) {
        Some(option_value) => native_context.convert_to_int(&option_value.resolve_reference()),
        None => default_value,
    }
}

/// `password_hash(string $password, string|int|null $algo, array $options = []): string`
pub fn run_password_hash(native_context: &mut dyn NativeContext) -> NativeResult {
    let password_text = native_context.read_string_argument(0);
    let algo_kind = read_password_algo(native_context, 1)?;
    let option_array = native_context.read_array_argument(2);
    if option_array.contains_key(&ArrayKey::String(PhpString::from("salt"))) {
        native_context.report_warning("The \"salt\" option has been ignored, since providing a custom salt is no longer supported");
    }
    if algo_kind == PasswordAlgo::Bcrypt {
        let bcrypt_cost =
            read_int_option(native_context, &option_array, "cost", DEFAULT_BCRYPT_COST);
        if !(4..=31).contains(&bcrypt_cost) {
            return Err(NativeError::create_value_error(format!(
                "Invalid bcrypt cost parameter specified: {bcrypt_cost}"
            )));
        }
        if password_text.get_byte_slice().contains(&0) {
            return Err(NativeError::create_value_error(
                "Bcrypt password must not contain null character",
            ));
        }
        let mut salt_bytes = [0u8; 16];
        if getrandom::getrandom(&mut salt_bytes).is_err() {
            return Err(NativeError::create_throw(
                "Error",
                "Failed to generate a password salt",
            ));
        }
        let salt_text = encode_bcrypt_base64(&salt_bytes);
        let setting_text = format!("$2y${bcrypt_cost:02}${}", &salt_text[..22]);
        return Ok(
            match compute_crypt_hash(password_text.get_byte_slice(), &setting_text) {
                Some(hashed_text) => PhpValue::from(hashed_text.as_str()),
                None => PhpValue::Bool(false),
            },
        );
    }
    hash_argon_password(
        native_context,
        algo_kind,
        password_text.get_byte_slice(),
        &option_array,
    )
}

/// php-src's `php_password_argon2_hash()`.
fn hash_argon_password(
    native_context: &mut dyn NativeContext,
    algo_kind: PasswordAlgo,
    password_bytes: &[u8],
    option_array: &PhpArray,
) -> NativeResult {
    let memory_cost = read_int_option(
        native_context,
        option_array,
        "memory_cost",
        DEFAULT_ARGON_MEMORY_COST,
    );
    if !(MIN_ARGON_MEMORY_COST..=MAX_ARGON_MEMORY_COST).contains(&memory_cost) {
        return Err(NativeError::create_value_error(
            "Memory cost is outside of allowed memory range",
        ));
    }
    let time_cost = read_int_option(
        native_context,
        option_array,
        "time_cost",
        DEFAULT_ARGON_TIME_COST,
    );
    if !(1..=MAX_ARGON_TIME_COST).contains(&time_cost) {
        return Err(NativeError::create_value_error(
            "Time cost is outside of allowed time range",
        ));
    }
    let thread_count = read_int_option(
        native_context,
        option_array,
        "threads",
        DEFAULT_ARGON_THREAD_COUNT,
    );
    if thread_count > MAX_ARGON_LANE_COUNT || thread_count == 0 {
        return Err(NativeError::create_value_error("Invalid number of threads"));
    }
    let mut salt_bytes = [0u8; ARGON_SALT_LENGTH];
    if getrandom::getrandom(&mut salt_bytes).is_err() {
        return Err(NativeError::create_throw(
            "Error",
            "Failed to generate a password salt",
        ));
    }
    let argon_type = get_argon_type(algo_kind);
    // php-src passes the costs as uint32_t, as here.
    let (memory_value, time_value, thread_value) =
        (memory_cost as u32, time_cost as u32, thread_count as u32);
    // SAFETY: plain arithmetic on the parameters.
    let encoded_length = unsafe {
        argon2_ffi::argon2_encodedlen(
            time_value,
            memory_value,
            thread_value,
            ARGON_SALT_LENGTH as u32,
            ARGON_HASH_LENGTH as u32,
            argon_type,
        )
    };
    let mut raw_hash = [0u8; ARGON_HASH_LENGTH];
    let mut encoded_bytes = vec![0u8; encoded_length.max(1)];
    // SAFETY: every buffer is as long as the length passed with it.
    let status_code = unsafe {
        argon2_ffi::argon2_hash(
            time_value,
            memory_value,
            thread_value,
            password_bytes.as_ptr() as *const c_void,
            password_bytes.len(),
            salt_bytes.as_ptr() as *const c_void,
            salt_bytes.len(),
            raw_hash.as_mut_ptr() as *mut c_void,
            raw_hash.len(),
            encoded_bytes.as_mut_ptr() as *mut std::ffi::c_char,
            encoded_bytes.len(),
            argon_type,
            argon2_ffi::ARGON2_VERSION_13,
        )
    };
    if status_code != argon2_ffi::ARGON2_OK {
        // SAFETY: libargon2 returns a static NUL-terminated message.
        let message_text = unsafe { CStr::from_ptr(argon2_ffi::argon2_error_message(status_code)) };
        return Err(NativeError::create_value_error(
            message_text.to_string_lossy().as_ref(),
        ));
    }
    let text_length = encoded_bytes
        .iter()
        .position(|encoded_byte| *encoded_byte == 0)
        .unwrap_or(encoded_bytes.len());
    Ok(PhpValue::String(PhpString::from(
        &encoded_bytes[..text_length],
    )))
}

/// libargon2's `argon2_type` for an algorithm.
fn get_argon_type(algo_kind: PasswordAlgo) -> argon2_ffi::argon2_type {
    if algo_kind == PasswordAlgo::Argon2i {
        argon2_ffi::ARGON2_I
    } else {
        argon2_ffi::ARGON2_ID
    }
}

/// php-src's `php_password_argon2_verify()`.
fn verify_argon_password(
    algo_kind: PasswordAlgo,
    password_bytes: &[u8],
    hash_bytes: &[u8],
) -> bool {
    let Ok(hash_text) = CString::new(hash_bytes) else {
        return false;
    };
    // SAFETY: the hash is NUL-terminated and the password's length is
    // passed with it.
    let status_code = unsafe {
        argon2_ffi::argon2_verify(
            hash_text.as_ptr(),
            password_bytes.as_ptr() as *const c_void,
            password_bytes.len(),
            get_argon_type(algo_kind),
        )
    };
    status_code == argon2_ffi::ARGON2_OK
}

/// bcrypt's own base-64 alphabet (`./A-Za-z0-9`).
fn encode_bcrypt_base64(source_bytes: &[u8]) -> String {
    const BCRYPT_ALPHABET: &[u8; 64] =
        b"./ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut encoded_text = String::new();
    for chunk_slice in source_bytes.chunks(3) {
        let combined_value = (u32::from(chunk_slice[0]) << 16)
            | (u32::from(chunk_slice.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk_slice.get(2).copied().unwrap_or(0));
        let sextet_count = chunk_slice.len() + 1;
        for sextet_index in 0..sextet_count {
            encoded_text.push(
                BCRYPT_ALPHABET[((combined_value >> (18 - 6 * sextet_index)) & 63) as usize]
                    as char,
            );
        }
    }
    encoded_text
}

/// `password_verify(string $password, string $hash): bool`
pub fn run_password_verify(native_context: &mut dyn NativeContext) -> NativeResult {
    let password_text = native_context.read_string_argument(0);
    let hash_text = native_context
        .read_string_argument(1)
        .convert_to_lossy_text();
    let hash_bytes = native_context.read_string_argument(1);
    for (hash_prefix, algo_kind) in [
        ("$argon2i$", PasswordAlgo::Argon2i),
        ("$argon2id$", PasswordAlgo::Argon2id),
    ] {
        if hash_text.starts_with(hash_prefix) {
            return Ok(PhpValue::Bool(verify_argon_password(
                algo_kind,
                password_text.get_byte_slice(),
                hash_bytes.get_byte_slice(),
            )));
        }
    }
    let Some(computed_text) = compute_crypt_hash(password_text.get_byte_slice(), &hash_text) else {
        return Ok(PhpValue::Bool(false));
    };
    // Compared in constant time.
    let is_equal = computed_text.len() == hash_text.len()
        && computed_text
            .bytes()
            .zip(hash_text.bytes())
            .fold(0u8, |difference_bits, (left_byte, right_byte)| {
                difference_bits | (left_byte ^ right_byte)
            })
            == 0;
    Ok(PhpValue::Bool(is_equal))
}

/// The algorithm and options a hash was made with.
fn describe_hash(hash_text: &str) -> Option<(PasswordAlgo, Vec<(&'static str, i64)>)> {
    if hash_text.len() == 60 && hash_text.starts_with("$2y$") {
        let bcrypt_cost = hash_text[4..6].parse::<i64>().ok()?;
        return Some((PasswordAlgo::Bcrypt, vec![("cost", bcrypt_cost)]));
    }
    let algo_kind = if hash_text.starts_with("$argon2id$") {
        PasswordAlgo::Argon2id
    } else if hash_text.starts_with("$argon2i$") {
        PasswordAlgo::Argon2i
    } else {
        return None;
    };
    let mut cost_items = [
        DEFAULT_ARGON_MEMORY_COST,
        DEFAULT_ARGON_TIME_COST,
        DEFAULT_ARGON_THREAD_COUNT,
    ];
    scan_argon_costs(hash_text.as_bytes(), &mut cost_items);
    Some((
        algo_kind,
        vec![
            ("memory_cost", cost_items[0]),
            ("time_cost", cost_items[1]),
            ("threads", cost_items[2]),
        ],
    ))
}

/// php-src's `sscanf(hash, "$%*[argon2id]$v=%ld$m=%ld,t=%ld,p=%ld", ...)`:
/// fills the memory cost, time cost and threads it reads, in that order,
/// and leaves the rest as they are.
fn scan_argon_costs(hash_bytes: &[u8], cost_items: &mut [i64; 3]) {
    let mut scan_position = 0;
    let match_literal = |scan_position: &mut usize, literal_bytes: &[u8]| {
        if hash_bytes[*scan_position..].starts_with(literal_bytes) {
            *scan_position += literal_bytes.len();
            true
        } else {
            false
        }
    };
    if !match_literal(&mut scan_position, b"$") {
        return;
    }
    let name_length = hash_bytes[scan_position..]
        .iter()
        .take_while(|name_byte| b"argon2id".contains(name_byte))
        .count();
    if name_length == 0 {
        return;
    }
    scan_position += name_length;
    let field_items: [(&[u8], Option<usize>); 4] = [
        (b"$v=", None),
        (b"$m=", Some(0)),
        (b",t=", Some(1)),
        (b",p=", Some(2)),
    ];
    for (literal_bytes, cost_index) in field_items {
        if !match_literal(&mut scan_position, literal_bytes) {
            return;
        }
        let Some((scanned_value, value_length)) = scan_decimal_long(&hash_bytes[scan_position..])
        else {
            return;
        };
        scan_position += value_length;
        if let Some(cost_index) = cost_index {
            cost_items[cost_index] = scanned_value;
        }
    }
}

/// `%ld`: optional white space, a sign and digits; the value and the
/// bytes read.
fn scan_decimal_long(source_bytes: &[u8]) -> Option<(i64, usize)> {
    let mut scan_position = source_bytes
        .iter()
        .take_while(|source_byte| source_byte.is_ascii_whitespace())
        .count();
    let is_negative = source_bytes.get(scan_position) == Some(&b'-');
    if matches!(source_bytes.get(scan_position), Some(b'-' | b'+')) {
        scan_position += 1;
    }
    let digit_count = source_bytes[scan_position..]
        .iter()
        .take_while(|source_byte| source_byte.is_ascii_digit())
        .count();
    if digit_count == 0 {
        return None;
    }
    let mut scanned_value: i64 = 0;
    for digit_byte in &source_bytes[scan_position..scan_position + digit_count] {
        scanned_value = scanned_value
            .saturating_mul(10)
            .saturating_add(i64::from(digit_byte - b'0'));
    }
    Some((
        if is_negative {
            -scanned_value
        } else {
            scanned_value
        },
        scan_position + digit_count,
    ))
}

/// `password_get_info(string $hash): array`
pub fn run_password_get_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let hash_text = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    let mut info_array = PhpArray::create_empty();
    let mut option_array = PhpArray::create_empty();
    match describe_hash(&hash_text) {
        Some((algo_kind, option_items)) => {
            info_array.set_value(
                ArrayKey::String(PhpString::from("algo")),
                PhpValue::from(algo_kind.get_algo_name()),
            );
            info_array.set_value(
                ArrayKey::String(PhpString::from("algoName")),
                PhpValue::from(if algo_kind == PasswordAlgo::Bcrypt {
                    "bcrypt"
                } else {
                    algo_kind.get_algo_name()
                }),
            );
            for (option_name, option_value) in option_items {
                option_array.set_value(
                    ArrayKey::String(PhpString::from(option_name)),
                    PhpValue::Int(option_value),
                );
            }
        }
        None => {
            info_array.set_value(ArrayKey::String(PhpString::from("algo")), PhpValue::Null);
            info_array.set_value(
                ArrayKey::String(PhpString::from("algoName")),
                PhpValue::from("unknown"),
            );
        }
    }
    info_array.set_value(
        ArrayKey::String(PhpString::from("options")),
        PhpValue::Array(option_array),
    );
    Ok(PhpValue::Array(info_array))
}

/// `password_needs_rehash(string $hash, string|int|null $algo, array $options = []): bool`
pub fn run_password_needs_rehash(native_context: &mut dyn NativeContext) -> NativeResult {
    let hash_text = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    let algo_kind = read_password_algo(native_context, 1)?;
    let option_array = native_context.read_array_argument(2);
    let Some((hash_algo, option_items)) = describe_hash(&hash_text) else {
        return Ok(PhpValue::Bool(true));
    };
    if hash_algo != algo_kind {
        return Ok(PhpValue::Bool(true));
    }
    for (option_name, option_value) in option_items {
        let default_value = match option_name {
            "cost" => DEFAULT_BCRYPT_COST,
            "memory_cost" => DEFAULT_ARGON_MEMORY_COST,
            "time_cost" => DEFAULT_ARGON_TIME_COST,
            _ => DEFAULT_ARGON_THREAD_COUNT,
        };
        if read_int_option(native_context, &option_array, option_name, default_value)
            != option_value
        {
            return Ok(PhpValue::Bool(true));
        }
    }
    Ok(PhpValue::Bool(false))
}

/// `password_algos(): array`
pub fn run_password_algos(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        make_string_value(b"2y"),
        make_string_value(b"argon2i"),
        make_string_value(b"argon2id"),
    ])))
}
