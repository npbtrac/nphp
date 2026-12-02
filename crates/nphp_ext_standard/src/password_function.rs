//! `crypt()` and the `password_*()` functions: bcrypt (the default),
//! Argon2i and Argon2id, and the older `crypt()` formats for verifying.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

/// PHP 8.4's default bcrypt cost.
const DEFAULT_BCRYPT_COST: i64 = 12;
const DEFAULT_ARGON_MEMORY_COST: i64 = 65536;
const DEFAULT_ARGON_TIME_COST: i64 = 4;
const DEFAULT_ARGON_THREAD_COUNT: i64 = 1;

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

fn build_argon_hasher(
    algo_kind: PasswordAlgo,
    memory_cost: i64,
    time_cost: i64,
    thread_count: i64,
) -> Option<argon2::Argon2<'static>> {
    let argon_params = argon2::Params::new(
        memory_cost as u32,
        time_cost as u32,
        thread_count as u32,
        Some(32),
    )
    .ok()?;
    let argon_algorithm = if algo_kind == PasswordAlgo::Argon2i {
        argon2::Algorithm::Argon2i
    } else {
        argon2::Algorithm::Argon2id
    };
    Some(argon2::Argon2::new(
        argon_algorithm,
        argon2::Version::V0x13,
        argon_params,
    ))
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
    let memory_cost = read_int_option(
        native_context,
        &option_array,
        "memory_cost",
        DEFAULT_ARGON_MEMORY_COST,
    );
    let time_cost = read_int_option(
        native_context,
        &option_array,
        "time_cost",
        DEFAULT_ARGON_TIME_COST,
    );
    let thread_count = read_int_option(
        native_context,
        &option_array,
        "threads",
        DEFAULT_ARGON_THREAD_COUNT,
    );
    if memory_cost < 8 * thread_count || memory_cost > i64::from(u32::MAX) {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "options",
            "must contain a \"memory_cost\" value greater than or equal to 8",
        ));
    }
    if time_cost < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "options",
            "must contain a \"time_cost\" value greater than or equal to 1",
        ));
    }
    if thread_count < 1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "options",
            "must contain a \"threads\" value greater than or equal to 1",
        ));
    }
    let Some(argon_hasher) = build_argon_hasher(algo_kind, memory_cost, time_cost, thread_count)
    else {
        return Ok(PhpValue::Bool(false));
    };
    let mut salt_bytes = [0u8; 16];
    if getrandom::getrandom(&mut salt_bytes).is_err() {
        return Err(NativeError::create_throw(
            "Error",
            "Failed to generate a password salt",
        ));
    }
    let Ok(salt_string) = SaltString::encode_b64(&salt_bytes) else {
        return Ok(PhpValue::Bool(false));
    };
    match argon_hasher.hash_password(password_text.get_byte_slice(), &salt_string) {
        Ok(password_hash) => Ok(PhpValue::from(password_hash.to_string().as_str())),
        Err(_) => Ok(PhpValue::Bool(false)),
    }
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
    if hash_text.starts_with("$argon2") {
        let is_valid = PasswordHash::new(&hash_text).is_ok_and(|parsed_hash| {
            argon2::Argon2::default()
                .verify_password(password_text.get_byte_slice(), &parsed_hash)
                .is_ok()
        });
        return Ok(PhpValue::Bool(is_valid));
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
    let parsed_hash = PasswordHash::new(hash_text).ok()?;
    let read_param = |param_name: &str, default_value: i64| {
        parsed_hash
            .params
            .get_decimal(param_name)
            .map_or(default_value, i64::from)
    };
    Some((
        algo_kind,
        vec![
            ("memory_cost", read_param("m", DEFAULT_ARGON_MEMORY_COST)),
            ("time_cost", read_param("t", DEFAULT_ARGON_TIME_COST)),
            ("threads", read_param("p", DEFAULT_ARGON_THREAD_COUNT)),
        ],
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
