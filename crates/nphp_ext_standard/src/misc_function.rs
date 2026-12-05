//! Time, environment, process and request functions; `version_compare()`
//! and `error_log()`.

use std::ffi::{CStr, CString};
use std::io::Write;

use nphp_ext_api::nphp_runtime::allocation_counter;
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

fn read_unix_time() -> std::time::Duration {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
}

/// `microtime(bool $as_float = false): string|float`
pub fn run_microtime(native_context: &mut dyn NativeContext) -> NativeResult {
    let elapsed_time = read_unix_time();
    if native_context.read_bool_argument(0) {
        return Ok(PhpValue::Float(elapsed_time.as_secs_f64()));
    }
    Ok(PhpValue::from(
        format!(
            "{:.8} {}",
            f64::from(elapsed_time.subsec_micros()) / 1_000_000.0,
            elapsed_time.as_secs()
        )
        .as_str(),
    ))
}

/// `gettimeofday(bool $as_float = false): array|float`
pub fn run_gettimeofday(native_context: &mut dyn NativeContext) -> NativeResult {
    let elapsed_time = read_unix_time();
    if native_context.read_bool_argument(0) {
        return Ok(PhpValue::Float(elapsed_time.as_secs_f64()));
    }
    let mut time_array = PhpArray::create_empty();
    for (field_name, field_value) in [
        ("sec", elapsed_time.as_secs() as i64),
        ("usec", i64::from(elapsed_time.subsec_micros())),
        ("minuteswest", 0),
        ("dsttime", 0),
    ] {
        time_array.set_value(
            ArrayKey::String(PhpString::from(field_name)),
            PhpValue::Int(field_value),
        );
    }
    Ok(PhpValue::Array(time_array))
}

/// `getrusage(int $mode = 0): array|false`: mode 1 asks about the
/// children, any other value about the process itself, as in php-src.
pub fn run_getrusage(native_context: &mut dyn NativeContext) -> NativeResult {
    let usage_target = if native_context.read_int_argument(0) == 1 {
        libc::RUSAGE_CHILDREN
    } else {
        libc::RUSAGE_SELF
    };
    // SAFETY: rusage is plain data, so all zeroes is a valid value.
    let mut resource_usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: getrusage fills the struct it is given.
    if unsafe { libc::getrusage(usage_target, &mut resource_usage) } == -1 {
        return Ok(PhpValue::Bool(false));
    }
    let mut usage_array = PhpArray::create_empty();
    for (field_name, field_value) in [
        ("ru_oublock", resource_usage.ru_oublock),
        ("ru_inblock", resource_usage.ru_inblock),
        ("ru_msgsnd", resource_usage.ru_msgsnd),
        ("ru_msgrcv", resource_usage.ru_msgrcv),
        ("ru_maxrss", resource_usage.ru_maxrss),
        ("ru_ixrss", resource_usage.ru_ixrss),
        ("ru_idrss", resource_usage.ru_idrss),
        ("ru_minflt", resource_usage.ru_minflt),
        ("ru_majflt", resource_usage.ru_majflt),
        ("ru_nsignals", resource_usage.ru_nsignals),
        ("ru_nvcsw", resource_usage.ru_nvcsw),
        ("ru_nivcsw", resource_usage.ru_nivcsw),
        ("ru_nswap", resource_usage.ru_nswap),
        ("ru_utime.tv_usec", resource_usage.ru_utime.tv_usec),
        ("ru_utime.tv_sec", resource_usage.ru_utime.tv_sec),
        ("ru_stime.tv_usec", resource_usage.ru_stime.tv_usec),
        ("ru_stime.tv_sec", resource_usage.ru_stime.tv_sec),
    ] {
        usage_array.set_value(
            ArrayKey::String(PhpString::from(field_name)),
            PhpValue::Int(field_value),
        );
    }
    Ok(PhpValue::Array(usage_array))
}

/// `hrtime(bool $as_number = false): array|int|float|false`
pub fn run_hrtime(native_context: &mut dyn NativeContext) -> NativeResult {
    let mut clock_value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime fills the struct.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut clock_value) };
    if native_context.read_bool_argument(0) {
        return Ok(PhpValue::Int(
            clock_value.tv_sec * 1_000_000_000 + clock_value.tv_nsec,
        ));
    }
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::Int(clock_value.tv_sec),
        PhpValue::Int(clock_value.tv_nsec),
    ])))
}

pub fn run_sleep(native_context: &mut dyn NativeContext) -> NativeResult {
    let sleep_seconds = native_context.read_int_argument(0);
    if sleep_seconds < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "seconds",
            "must be greater than or equal to 0",
        ));
    }
    std::thread::sleep(std::time::Duration::from_secs(sleep_seconds as u64));
    Ok(PhpValue::Int(0))
}

pub fn run_usleep(native_context: &mut dyn NativeContext) -> NativeResult {
    let sleep_microseconds = native_context.read_int_argument(0);
    if sleep_microseconds < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "microseconds",
            "must be greater than or equal to 0",
        ));
    }
    std::thread::sleep(std::time::Duration::from_micros(sleep_microseconds as u64));
    Ok(PhpValue::Null)
}

/// `time_nanosleep(int $seconds, int $nanoseconds): array|bool`
pub fn run_time_nanosleep(native_context: &mut dyn NativeContext) -> NativeResult {
    let sleep_seconds = native_context.read_int_argument(0);
    let sleep_nanoseconds = native_context.read_int_argument(1);
    if sleep_seconds < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "seconds",
            "must be greater than or equal to 0",
        ));
    }
    if sleep_nanoseconds < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "nanoseconds",
            "must be greater than or equal to 0",
        ));
    }
    std::thread::sleep(std::time::Duration::new(
        sleep_seconds as u64,
        sleep_nanoseconds.min(999_999_999) as u32,
    ));
    Ok(PhpValue::Bool(true))
}

/// `uniqid(string $prefix = "", bool $more_entropy = false): string`:
/// the time in hex, waiting a microsecond so two calls differ.
pub fn run_uniqid(native_context: &mut dyn NativeContext) -> NativeResult {
    let prefix_text = native_context.read_string_argument(0);
    let more_entropy = native_context.read_bool_argument(1);
    #[derive(Default)]
    struct UniqidState {
        last_micros: u128,
    }
    let mut elapsed_time = read_unix_time();
    if !more_entropy {
        loop {
            let unique_state = native_context
                .get_extension_state()
                .get_state::<UniqidState>();
            if elapsed_time.as_micros() != unique_state.last_micros {
                unique_state.last_micros = elapsed_time.as_micros();
                break;
            }
            std::thread::sleep(std::time::Duration::from_micros(1));
            elapsed_time = read_unix_time();
        }
    }
    let mut result_bytes = prefix_text.get_byte_slice().to_vec();
    result_bytes.extend_from_slice(
        format!(
            "{:08x}{:05x}",
            elapsed_time.as_secs(),
            elapsed_time.subsec_micros()
        )
        .as_bytes(),
    );
    if more_entropy {
        let random_index = crate::random_source::pick_random_index(native_context, 1_000_000_000)?;
        result_bytes
            .extend_from_slice(format!("{:.8}", random_index as f64 / 100_000_000.0).as_bytes());
    }
    Ok(make_string_value(&result_bytes))
}

/// `getenv(?string $name = null, bool $local_only = false): array|string|false`
pub fn run_getenv(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_local_only = native_context.read_bool_argument(1);
    let sapi_request = native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_request
        .clone();
    let Some(variable_name) = native_context.read_optional_string_argument(0) else {
        // A server's whole environment: the worker's, then the request's
        // parameters (php-fpm's `cgi_php_import_environment_variables()`).
        let mut environment_items = read_request_environment(native_context);
        if sapi_request.process_environment_items.is_some() {
            environment_items.extend(sapi_request.sapi_environment_items.iter().cloned());
        }
        let mut environment_array = PhpArray::create_empty();
        for (variable_name, variable_value) in environment_items {
            environment_array.set_value(
                ArrayKey::create_from_string(PhpString::from(variable_name)),
                make_string_value(&variable_value),
            );
        }
        return Ok(PhpValue::Array(environment_array));
    };
    if variable_name.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    // php-src's `sapi_getenv()` first: a FastCGI request's parameters.
    if !is_local_only
        && let Some((_, variable_value)) = sapi_request
            .sapi_environment_items
            .iter()
            .rev()
            .find(|(item_name, _)| item_name == variable_name.get_byte_slice())
    {
        return Ok(make_string_value(variable_value));
    }
    Ok(
        find_environment_value(native_context, variable_name.get_byte_slice())
            .map_or(PhpValue::Bool(false), |variable_value| {
                make_string_value(&variable_value)
            }),
    )
}

/// One variable of [`read_request_environment`], found without copying
/// the whole environment (Laravel's `env()` reads many, one at a time).
fn find_environment_value(
    native_context: &mut dyn NativeContext,
    variable_name: &[u8],
) -> Option<Vec<u8>> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let sapi_request = native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_request
        .clone();
    let Some(base_items) = &sapi_request.process_environment_items else {
        // `getenv()` of the C library: the first entry of that name.
        if variable_name.contains(&b'=') || variable_name.contains(&0) {
            return std::env::vars_os()
                .find(|(item_name, _)| item_name.as_bytes() == variable_name)
                .map(|(_, variable_value)| variable_value.into_vec());
        }
        return std::env::var_os(std::ffi::OsStr::from_bytes(variable_name))
            .map(OsStringExt::into_vec);
    };
    // The last `putenv()` of the name decides; else the first entry.
    let request_environment = native_context
        .get_extension_state()
        .get_state::<RequestEnvironment>();
    if let Some((_, changed_value)) = request_environment
        .changed_items
        .iter()
        .rev()
        .find(|(item_name, _)| item_name == variable_name)
    {
        return changed_value.clone();
    }
    base_items
        .iter()
        .find(|(item_name, _)| item_name == variable_name)
        .map(|(_, variable_value)| variable_value.clone())
}

/// The changes `putenv()` made to a server request's own environment
/// (the process's environment is shared by every worker thread).
#[derive(Default)]
struct RequestEnvironment {
    changed_items: Vec<(Vec<u8>, Option<Vec<u8>>)>,
}

/// The environment the request sees: the process's, or a server
/// request's own copy with its `putenv()` changes.
fn read_request_environment(native_context: &mut dyn NativeContext) -> Vec<(Vec<u8>, Vec<u8>)> {
    use std::os::unix::ffi::OsStrExt;
    let sapi_request = native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_request
        .clone();
    let Some(base_items) = &sapi_request.process_environment_items else {
        return std::env::vars_os()
            .map(|(variable_name, variable_value)| {
                (
                    variable_name.as_bytes().to_vec(),
                    variable_value.as_bytes().to_vec(),
                )
            })
            .collect();
    };
    let mut environment_items = base_items.clone();
    let request_environment = native_context
        .get_extension_state()
        .get_state::<RequestEnvironment>();
    for (variable_name, variable_value) in &request_environment.changed_items {
        match variable_value {
            Some(variable_value) => {
                match environment_items
                    .iter_mut()
                    .find(|(item_name, _)| item_name == variable_name)
                {
                    Some(environment_item) => environment_item.1 = variable_value.clone(),
                    None => environment_items.push((variable_name.clone(), variable_value.clone())),
                }
            }
            None => environment_items.retain(|(item_name, _)| item_name != variable_name),
        }
    }
    environment_items
}

/// `putenv(string $assignment): bool`
pub fn run_putenv(native_context: &mut dyn NativeContext) -> NativeResult {
    let assignment_text = native_context.read_string_argument(0);
    let assignment_bytes = assignment_text.get_byte_slice();
    if assignment_bytes.is_empty() || assignment_bytes[0] == b'=' {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "assignment",
            "must have a valid syntax",
        ));
    }
    let equals_index = assignment_bytes
        .iter()
        .position(|assignment_byte| *assignment_byte == b'=');
    let is_server_request = native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_request
        .process_environment_items
        .is_some();
    if is_server_request {
        let (variable_name, variable_value) = match equals_index {
            Some(equals_index) => (
                assignment_bytes[..equals_index].to_vec(),
                Some(assignment_bytes[equals_index + 1..].to_vec()),
            ),
            None => (assignment_bytes.to_vec(), None),
        };
        native_context
            .get_extension_state()
            .get_state::<RequestEnvironment>()
            .changed_items
            .push((variable_name, variable_value));
        return Ok(PhpValue::Bool(true));
    }
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: the command line runs one request on one thread; nothing
    // else reads the environment while it changes.
    unsafe {
        match assignment_bytes
            .iter()
            .position(|assignment_byte| *assignment_byte == b'=')
        {
            Some(equals_index) => std::env::set_var(
                std::ffi::OsStr::from_bytes(&assignment_bytes[..equals_index]),
                std::ffi::OsStr::from_bytes(&assignment_bytes[equals_index + 1..]),
            ),
            None => std::env::remove_var(std::ffi::OsStr::from_bytes(assignment_bytes)),
        }
    }
    Ok(PhpValue::Bool(true))
}

/// `php_uname(string $mode = "a"): string`
pub fn run_php_uname(native_context: &mut dyn NativeContext) -> NativeResult {
    let mode_text = native_context.read_string_argument(0);
    // SAFETY: uname fills the zeroed struct.
    let mut system_name: libc::utsname = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    unsafe { libc::uname(&mut system_name) };
    let read_field = |field_items: &[libc::c_char]| {
        // SAFETY: uname's fields are NUL-terminated.
        unsafe { CStr::from_ptr(field_items.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    let mode_byte = match mode_text.get_byte_slice() {
        [mode_byte] => *mode_byte,
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "mode",
                "must be a single character",
            ));
        }
    };
    let uname_text = match mode_byte {
        b's' => read_field(&system_name.sysname),
        b'n' => read_field(&system_name.nodename),
        b'r' => read_field(&system_name.release),
        b'v' => read_field(&system_name.version),
        b'm' => read_field(&system_name.machine),
        b'a' => format!(
            "{} {} {} {} {}",
            read_field(&system_name.sysname),
            read_field(&system_name.nodename),
            read_field(&system_name.release),
            read_field(&system_name.version),
            read_field(&system_name.machine)
        ),
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "mode",
                "must be one of \"a\", \"m\", \"n\", \"r\", \"s\", or \"v\"",
            ));
        }
    };
    Ok(PhpValue::from(uname_text.as_str()))
}

pub fn run_gethostname(_native_context: &mut dyn NativeContext) -> NativeResult {
    let mut name_buffer = [0 as libc::c_char; 256];
    // SAFETY: gethostname writes at most the buffer's length.
    if unsafe { libc::gethostname(name_buffer.as_mut_ptr(), name_buffer.len()) } != 0 {
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: the buffer is NUL-terminated.
    Ok(make_string_value(
        unsafe { CStr::from_ptr(name_buffer.as_ptr()) }.to_bytes(),
    ))
}

/// PHP's memory manager takes memory from the system in 2 MiB chunks
/// (`ZEND_MM_CHUNK_SIZE`); `real_usage` counts whole chunks.
const MEMORY_CHUNK_SIZE: usize = 2 * 1024 * 1024;

/// The process's resident set size from `/proc`, used when nphp's counting
/// allocator isn't installed.
fn read_resident_memory() -> i64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|statm_text| {
            statm_text
                .split_whitespace()
                .nth(1)
                .and_then(|page_text| page_text.parse::<i64>().ok())
        })
        .map_or(2 * 1024 * 1024, |page_count| page_count * 4096)
}

/// A size as `memory_get_usage()` reports it: the bytes allocated, or, for
/// `real_usage`, the whole chunks they need.
fn report_memory_size(allocated_size: Option<usize>, is_real_usage: bool) -> PhpValue {
    let Some(allocated_size) = allocated_size else {
        return PhpValue::Int(read_resident_memory());
    };
    let reported_size = if is_real_usage {
        allocated_size
            .div_ceil(MEMORY_CHUNK_SIZE)
            .max(1)
            .saturating_mul(MEMORY_CHUNK_SIZE)
    } else {
        allocated_size
    };
    PhpValue::Int(i64::try_from(reported_size).unwrap_or(i64::MAX))
}

pub fn run_memory_get_usage(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(report_memory_size(
        allocation_counter::read_allocated_size(),
        native_context.read_bool_argument(0),
    ))
}

pub fn run_memory_get_peak_usage(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(report_memory_size(
        allocation_counter::read_peak_size(),
        native_context.read_bool_argument(0),
    ))
}

pub fn run_memory_reset_peak_usage(_native_context: &mut dyn NativeContext) -> NativeResult {
    allocation_counter::reset_peak_size();
    Ok(PhpValue::Null)
}

pub fn run_getmypid(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(i64::from(std::process::id())))
}

pub fn run_getmyuid(_native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: getuid has no side effects.
    Ok(PhpValue::Int(i64::from(unsafe { libc::getuid() })))
}

pub fn run_getmygid(_native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: getgid has no side effects.
    Ok(PhpValue::Int(i64::from(unsafe { libc::getgid() })))
}

pub fn run_get_current_user(_native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: getpwuid returns a static entry or null; it is read at once.
    let user_name = unsafe {
        let user_entry = libc::getpwuid(libc::geteuid());
        if user_entry.is_null() {
            String::new()
        } else {
            CStr::from_ptr((*user_entry).pw_name)
                .to_string_lossy()
                .into_owned()
        }
    };
    Ok(PhpValue::from(user_name.as_str()))
}

pub fn run_php_sapi_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let sapi_state = native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>();
    Ok(PhpValue::from(sapi_state.sapi_request.sapi_name.as_str()))
}

/// `set_time_limit(int $seconds): bool`: `max_execution_time` changed
/// to `$seconds`, counting from now (php-src's `PHP_FUNCTION(set_time_limit)`).
pub fn run_set_time_limit(native_context: &mut dyn NativeContext) -> NativeResult {
    let timeout_seconds = native_context.read_int_argument(0);
    let is_changed = native_context.change_ini_value(
        "max_execution_time",
        &PhpString::from(timeout_seconds.to_string()),
    );
    Ok(PhpValue::Bool(is_changed))
}

/// The request state the header functions keep (the CLI sends no
/// headers, but remembers the response code).
#[derive(Default)]
struct ResponseState {
    ignore_abort: bool,
}

pub fn run_ignore_user_abort(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_setting = native_context
        .is_argument_passed(0)
        .then(|| native_context.read_argument(0));
    let response_state = native_context
        .get_extension_state()
        .get_state::<ResponseState>();
    let old_setting = i64::from(response_state.ignore_abort);
    if let Some(PhpValue::Bool(new_setting)) = new_setting {
        response_state.ignore_abort = new_setting;
        if let Some(sapi_connection) = find_sapi_connection(native_context) {
            sapi_connection.set_ignore_user_abort(new_setting);
        }
    }
    Ok(PhpValue::Int(old_setting))
}

/// The connection of a front end that streams the response (`nphp fpm`).
fn find_sapi_connection(
    native_context: &mut dyn NativeContext,
) -> Option<std::rc::Rc<dyn nphp_ext_api::sapi_request::SapiConnection>> {
    native_context
        .get_extension_state()
        .get_state::<nphp_ext_api::sapi_request::SapiState>()
        .sapi_response
        .borrow()
        .sapi_connection
        .0
        .clone()
}

/// `connection_aborted(): int`: 1 once writing to the client failed.
pub fn run_connection_aborted(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(i64::from(
        find_sapi_connection(native_context)
            .is_some_and(|sapi_connection| sapi_connection.is_connection_aborted()),
    )))
}

/// `connection_status(): int`: `CONNECTION_ABORTED` (1) once writing to
/// the client failed.
pub fn run_connection_status(native_context: &mut dyn NativeContext) -> NativeResult {
    run_connection_aborted(native_context)
}

/// `headers_sent(&$filename = null, &$line = null): bool`
pub fn run_headers_sent(native_context: &mut dyn NativeContext) -> NativeResult {
    let output_start = native_context.find_output_start();
    if native_context.is_argument_passed(0) {
        let (output_path, output_line) = output_start.clone().unwrap_or_default();
        native_context.write_reference_argument(0, PhpValue::from(output_path.as_str()));
        native_context.write_reference_argument(1, PhpValue::Int(i64::from(output_line)));
    }
    Ok(PhpValue::Bool(output_start.is_some()))
}

pub fn run_header_register_callback(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}

/// `error_log(string $message, int $message_type = 0, ?string $destination = null, ?string $additional_headers = null): bool`
pub fn run_error_log(native_context: &mut dyn NativeContext) -> NativeResult {
    let message_text = native_context.read_string_argument(0);
    let message_type = native_context.read_int_argument(1);
    let destination_path = native_context.read_optional_string_argument(2);
    let file_access = native_context.get_file_access();
    let append_line = |file_path: &[u8], line_bytes: &[u8]| -> bool {
        use std::os::unix::ffi::OsStrExt;
        file_access
            .write_file_bytes(
                std::path::Path::new(std::ffi::OsStr::from_bytes(file_path)),
                line_bytes,
                nphp_ext_api::FileWriteMode::AppendContent,
            )
            .is_ok()
    };
    match message_type {
        3 => {
            let Some(destination_path) = destination_path else {
                return Ok(PhpValue::Bool(false));
            };
            let is_written = append_line(
                destination_path.get_byte_slice(),
                message_text.get_byte_slice(),
            );
            if is_written {
                nphp_ext_api::php_stream::consume_stream_id();
            }
            Ok(PhpValue::Bool(is_written))
        }
        1 => Ok(PhpValue::Bool(false)),
        _ => {
            let log_path = native_context
                .read_ini_value("error_log")
                .filter(|log_path| !log_path.is_empty());
            let mut line_bytes = Vec::new();
            match log_path {
                Some(log_path) if log_path.get_byte_slice() != b"syslog" => {
                    let elapsed_seconds = read_unix_time().as_secs() as i64;
                    line_bytes.extend_from_slice(
                        nphp_ext_api::log_time::format_log_time(elapsed_seconds).as_bytes(),
                    );
                    line_bytes.extend_from_slice(message_text.get_byte_slice());
                    line_bytes.push(b'\n');
                    Ok(PhpValue::Bool(append_line(
                        log_path.get_byte_slice(),
                        &line_bytes,
                    )))
                }
                _ => {
                    line_bytes.extend_from_slice(message_text.get_byte_slice());
                    line_bytes.push(b'\n');
                    let _ = std::io::stderr().write_all(&line_bytes);
                    Ok(PhpValue::Bool(true))
                }
            }
        }
    }
}

/// php-src's `php_canonicalize_version()`: `1.0rc1` becomes `1.0.rc.1`.
fn canonicalize_version(version_bytes: &[u8]) -> Vec<u8> {
    if version_bytes.is_empty() {
        return Vec::new();
    }
    let is_digit = |source_byte: u8| source_byte.is_ascii_digit();
    let is_non_digit = |source_byte: u8| !source_byte.is_ascii_digit() && source_byte != b'.';
    let mut canonical_bytes = vec![version_bytes[0]];
    let mut previous_byte = version_bytes[0];
    for current_byte in &version_bytes[1..] {
        let last_written = *canonical_bytes.last().unwrap_or(&0);
        if matches!(current_byte, b'-' | b'_' | b'+') {
            if last_written != b'.' {
                canonical_bytes.push(b'.');
            }
        } else if (is_non_digit(previous_byte) && is_digit(*current_byte))
            || (is_digit(previous_byte) && is_non_digit(*current_byte))
        {
            if last_written != b'.' {
                canonical_bytes.push(b'.');
            }
            canonical_bytes.push(*current_byte);
        } else if !current_byte.is_ascii_alphanumeric() {
            if last_written != b'.' {
                canonical_bytes.push(b'.');
            }
        } else {
            canonical_bytes.push(*current_byte);
        }
        previous_byte = *current_byte;
    }
    if canonical_bytes.last() == Some(&b'.') {
        canonical_bytes.pop();
    }
    canonical_bytes
}

fn find_special_order(version_part: &[u8]) -> i64 {
    for (form_name, form_order) in [
        (&b"dev"[..], 0),
        (b"alpha", 1),
        (b"a", 1),
        (b"beta", 2),
        (b"b", 2),
        (b"RC", 3),
        (b"rc", 3),
        (b"#", 4),
        (b"pl", 5),
        (b"p", 5),
    ] {
        if version_part.starts_with(form_name) {
            return form_order;
        }
    }
    -1
}

fn compare_special_forms(left_part: &[u8], right_part: &[u8]) -> i64 {
    (find_special_order(left_part) - find_special_order(right_part)).signum()
}

/// php-src's `php_version_compare()`.
pub fn compare_versions(left_version: &[u8], right_version: &[u8]) -> i64 {
    if left_version.is_empty() || right_version.is_empty() {
        return match (left_version.is_empty(), right_version.is_empty()) {
            (true, true) => 0,
            (false, true) => 1,
            _ => -1,
        };
    }
    let left_canonical = if left_version[0] == b'#' {
        left_version.to_vec()
    } else {
        canonicalize_version(left_version)
    };
    let right_canonical = if right_version[0] == b'#' {
        right_version.to_vec()
    } else {
        canonicalize_version(right_version)
    };
    let left_part_items: Vec<&[u8]> = left_canonical
        .split(|version_byte| *version_byte == b'.')
        .collect();
    let right_part_items: Vec<&[u8]> = right_canonical
        .split(|version_byte| *version_byte == b'.')
        .collect();
    let starts_with_digit =
        |version_part: &[u8]| version_part.first().is_some_and(u8::is_ascii_digit);
    let mut part_index = 0;
    let mut compare_result = 0;
    while part_index < left_part_items.len() && part_index < right_part_items.len() {
        let left_part = left_part_items[part_index];
        let right_part = right_part_items[part_index];
        if left_part.is_empty() || right_part.is_empty() {
            break;
        }
        compare_result = match (starts_with_digit(left_part), starts_with_digit(right_part)) {
            (true, true) => {
                let read_number = |version_part: &[u8]| {
                    std::str::from_utf8(version_part)
                        .ok()
                        .and_then(|number_text| number_text.parse::<i64>().ok())
                        .unwrap_or(i64::MAX)
                };
                (read_number(left_part).cmp(&read_number(right_part))) as i64
            }
            (false, false) => compare_special_forms(left_part, right_part),
            (true, false) => compare_special_forms(b"#N#", right_part),
            (false, true) => compare_special_forms(left_part, b"#N#"),
        };
        if compare_result != 0 {
            return compare_result;
        }
        part_index += 1;
    }
    if part_index < left_part_items.len() && !left_part_items[part_index].is_empty() {
        return if starts_with_digit(left_part_items[part_index]) {
            1
        } else {
            compare_versions(&left_part_items[part_index..].join(&b'.'), b"#N#")
        };
    }
    if part_index < right_part_items.len() && !right_part_items[part_index].is_empty() {
        return if starts_with_digit(right_part_items[part_index]) {
            -1
        } else {
            compare_versions(b"#N#", &right_part_items[part_index..].join(&b'.'))
        };
    }
    compare_result
}

/// `version_compare(string $version1, string $version2, ?string $operator = null): int|bool`
pub fn run_version_compare(native_context: &mut dyn NativeContext) -> NativeResult {
    let left_version = native_context.read_string_argument(0);
    let right_version = native_context.read_string_argument(1);
    let compare_result = compare_versions(
        left_version.get_byte_slice(),
        right_version.get_byte_slice(),
    );
    let Some(operator_text) = native_context.read_optional_string_argument(2) else {
        return Ok(PhpValue::Int(compare_result));
    };
    let is_true = match operator_text.get_byte_slice() {
        b"<" | b"lt" => compare_result == -1,
        b"<=" | b"le" => compare_result != 1,
        b">" | b"gt" => compare_result == 1,
        b">=" | b"ge" => compare_result != -1,
        b"==" | b"=" | b"eq" => compare_result == 0,
        b"!=" | b"<>" | b"ne" => compare_result != 0,
        _ => {
            return Err(NativeError::create_value_error(
                "version_compare(): Argument #3 ($operator) must be a valid comparison operator",
            ));
        }
    };
    Ok(PhpValue::Bool(is_true))
}

pub fn run_sys_getloadavg(_native_context: &mut dyn NativeContext) -> NativeResult {
    let mut load_items = [0f64; 3];
    // SAFETY: getloadavg writes up to three values.
    if unsafe { libc::getloadavg(load_items.as_mut_ptr(), 3) } != 3 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        load_items
            .iter()
            .map(|load_value| PhpValue::Float(*load_value))
            .collect(),
    )))
}

pub fn run_get_include_path(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(native_context
        .read_ini_value("include_path")
        .map_or(PhpValue::Bool(false), PhpValue::String))
}

pub fn run_set_include_path(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_path = native_context.read_string_argument(0);
    if new_path.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(native_context
        .write_ini_value("include_path", &new_path)
        .map_or(PhpValue::Bool(false), PhpValue::String))
}

/// PHP starts with LC_CTYPE set to C.UTF-8 (php-src's
/// `zend_reset_lc_ctype_locale()`, at startup): done once, before the
/// first function that depends on it (`setlocale()`, iconv's
/// transliteration).
pub fn prepare_ctype_locale() {
    static CTYPE_SETUP: std::sync::Once = std::sync::Once::new();
    // SAFETY: the locale names are NUL-terminated.
    CTYPE_SETUP.call_once(|| unsafe {
        if libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr()).is_null() {
            libc::setlocale(libc::LC_CTYPE, c"C".as_ptr());
        }
    });
}

/// `setlocale(int $category, $locales, ...$rest): string|false`, through
/// the C library.
pub fn run_setlocale(native_context: &mut dyn NativeContext) -> NativeResult {
    prepare_ctype_locale();
    let locale_category = native_context.read_int_argument(0) as libc::c_int;
    let mut candidate_items = Vec::new();
    for locale_value in std::iter::once(native_context.read_argument(1)).chain(match native_context
        .read_argument(2)
    {
        PhpValue::Array(rest_array) => rest_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.resolve_reference())
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    }) {
        match locale_value {
            PhpValue::Array(locale_array) => candidate_items.extend(
                locale_array
                    .iterate_entry_items()
                    .map(|(_, element_value)| element_value.resolve_reference()),
            ),
            other_value => candidate_items.push(other_value),
        }
    }
    for candidate_value in candidate_items {
        let locale_text = native_context.convert_to_string(&candidate_value)?;
        let locale_bytes = if locale_text.get_byte_slice() == b"0" {
            None
        } else {
            Some(locale_text.get_byte_slice().to_vec())
        };
        let c_locale =
            locale_bytes.map(|locale_bytes| CString::new(locale_bytes).unwrap_or_default());
        // SAFETY: the locale name is NUL-terminated or null (query).
        let result_pointer = unsafe {
            libc::setlocale(
                locale_category,
                c_locale
                    .as_ref()
                    .map_or(std::ptr::null(), |c_locale| c_locale.as_ptr()),
            )
        };
        if !result_pointer.is_null() {
            // SAFETY: setlocale returned a NUL-terminated string.
            return Ok(make_string_value(
                unsafe { CStr::from_ptr(result_pointer) }.to_bytes(),
            ));
        }
    }
    Ok(PhpValue::Bool(false))
}

/// `localeconv(): array` for the C locale.
pub fn run_localeconv(_native_context: &mut dyn NativeContext) -> NativeResult {
    let mut locale_array = PhpArray::create_empty();
    let string_items = [
        ("decimal_point", "."),
        ("thousands_sep", ""),
        ("int_curr_symbol", ""),
        ("currency_symbol", ""),
        ("mon_decimal_point", ""),
        ("mon_thousands_sep", ""),
        ("positive_sign", ""),
        ("negative_sign", ""),
    ];
    for (field_name, field_value) in &string_items[..2] {
        locale_array.set_value(
            ArrayKey::String(PhpString::from(*field_name)),
            PhpValue::from(*field_value),
        );
    }
    for (field_name, field_value) in &string_items[2..] {
        locale_array.set_value(
            ArrayKey::String(PhpString::from(*field_name)),
            PhpValue::from(*field_value),
        );
    }
    for field_name in [
        "int_frac_digits",
        "frac_digits",
        "p_cs_precedes",
        "p_sep_by_space",
        "n_cs_precedes",
        "n_sep_by_space",
        "p_sign_posn",
        "n_sign_posn",
    ] {
        locale_array.set_value(
            ArrayKey::String(PhpString::from(field_name)),
            PhpValue::Int(127),
        );
    }
    locale_array.set_value(
        ArrayKey::String(PhpString::from("grouping")),
        PhpValue::Array(PhpArray::create_empty()),
    );
    locale_array.set_value(
        ArrayKey::String(PhpString::from("mon_grouping")),
        PhpValue::Array(PhpArray::create_empty()),
    );
    Ok(PhpValue::Array(locale_array))
}

/// `php_strip_whitespace(string $filename): string`: the file's source
/// with comments removed and each run of whitespace made one space
/// (php-src's `zend_strip()`), the heredoc ends kept on their lines.
pub fn run_php_strip_whitespace(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let open_flag = nphp_ext_api::php_stream::StreamOpenFlag {
        report_errors: true,
        ..nphp_ext_api::php_stream::StreamOpenFlag::default()
    };
    let Some(resource_handle) = nphp_ext_api::php_stream::open_stream(
        native_context,
        path_text.get_byte_slice(),
        b"rb",
        open_flag,
        None,
    )?
    else {
        return Ok(PhpValue::from(""));
    };
    let source_bytes =
        match nphp_ext_api::php_stream::PhpStream::find_resource_stream(&resource_handle) {
            Some(php_stream) => php_stream.read_remaining(native_context, None),
            None => Vec::new(),
        };
    nphp_ext_api::php_stream::close_stream_resource(native_context, &resource_handle);
    Ok(nphp_ext_api::make_string_value(&strip_source_whitespace(
        &source_bytes,
    )))
}

/// php-src's `zend_strip()` over the tokens `token_get_all()` gives.
fn strip_source_whitespace(source_bytes: &[u8]) -> Vec<u8> {
    let token_items = nphp_syntax::php_token_stream::split_into_stream_tokens(source_bytes);
    let read_text = |token_index: usize| {
        let source_span = token_items[token_index].source_span;
        &source_bytes[source_span.start_offset as usize..source_span.end_offset as usize]
    };
    let mut stripped_bytes = Vec::with_capacity(source_bytes.len());
    let mut is_after_space = false;
    let mut token_index = 0;
    while token_index < token_items.len() {
        match token_items[token_index].token_name {
            Some("T_WHITESPACE") => {
                if !is_after_space {
                    stripped_bytes.push(b' ');
                    is_after_space = true;
                }
            }
            Some("T_COMMENT") | Some("T_DOC_COMMENT") => {}
            Some("T_END_HEREDOC") => {
                stripped_bytes.extend_from_slice(read_text(token_index));
                // The character after it: a line end, or `;`.
                if token_index + 1 < token_items.len() {
                    token_index += 1;
                    if token_items[token_index].token_name != Some("T_WHITESPACE") {
                        stripped_bytes.extend_from_slice(read_text(token_index));
                    }
                }
                stripped_bytes.push(b'\n');
                is_after_space = true;
            }
            _ => {
                stripped_bytes.extend_from_slice(read_text(token_index));
                is_after_space = false;
            }
        }
        token_index += 1;
    }
    stripped_bytes
}

/// `highlight_string(string $string, bool $return = false): string|true`
pub fn run_highlight_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let highlighted_bytes = highlight_source_code(native_context, source_text.get_byte_slice());
    finish_highlight(native_context, &highlighted_bytes)
}

/// `highlight_file(string $filename, bool $return = false): string|bool`,
/// also `show_source()`.
pub fn run_highlight_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    let open_flag = nphp_ext_api::php_stream::StreamOpenFlag {
        report_errors: true,
        ..nphp_ext_api::php_stream::StreamOpenFlag::default()
    };
    let Some(resource_handle) = nphp_ext_api::php_stream::open_stream(
        native_context,
        path_text.get_byte_slice(),
        b"rb",
        open_flag,
        None,
    )?
    else {
        native_context.report_warning(&format!(
            "Failed opening '{}' for highlighting",
            path_text.convert_to_lossy_text()
        ));
        return Ok(PhpValue::Bool(false));
    };
    let source_bytes =
        match nphp_ext_api::php_stream::PhpStream::find_resource_stream(&resource_handle) {
            Some(php_stream) => php_stream.read_remaining(native_context, None),
            None => Vec::new(),
        };
    nphp_ext_api::php_stream::close_stream_resource(native_context, &resource_handle);
    let highlighted_bytes = highlight_source_code(native_context, &source_bytes);
    finish_highlight(native_context, &highlighted_bytes)
}

/// The highlighted code returned (`$return`), or printed and `true`.
fn finish_highlight(
    native_context: &mut dyn NativeContext,
    highlighted_bytes: &[u8],
) -> NativeResult {
    if native_context.read_bool_argument(1) {
        return Ok(make_string_value(highlighted_bytes));
    }
    native_context.write_output(highlighted_bytes);
    Ok(PhpValue::Bool(true))
}

/// The tokens php-src's lexer gives a value (`RETURN_TOKEN_WITH_VAL` and
/// `RETURN_TOKEN_WITH_STR`): `zend_highlight()` shows them in the default
/// colour, and the other tokens (keywords, operators) as keywords.
const VALUED_TOKEN_NAMES: &[&str] = &[
    "T_LNUMBER",
    "T_DNUMBER",
    "T_STRING",
    "T_NAME_QUALIFIED",
    "T_NAME_FULLY_QUALIFIED",
    "T_NAME_RELATIVE",
    "T_VARIABLE",
    "T_STRING_VARNAME",
    "T_NUM_STRING",
];

/// php-src's `zend_highlight()`: the code as HTML, each run of tokens in
/// the colour the `highlight.*` settings give its kind.
fn highlight_source_code(native_context: &dyn NativeContext, source_bytes: &[u8]) -> Vec<u8> {
    let read_color = |setting_name: &str| {
        native_context
            .read_ini_value(setting_name)
            .map(|setting_value| setting_value.get_byte_slice().to_vec())
            .unwrap_or_default()
    };
    let html_color = read_color("highlight.html");
    let comment_color = read_color("highlight.comment");
    let default_color = read_color("highlight.default");
    let string_color = read_color("highlight.string");
    let keyword_color = read_color("highlight.keyword");
    let mut highlighted_bytes = b"<pre><code style=\"color: ".to_vec();
    highlighted_bytes.extend_from_slice(&html_color);
    highlighted_bytes.extend_from_slice(b"\">");
    // Which colour is open: none for the HTML one (the `<code>`'s own).
    let mut open_color: Option<&[u8]> = None;
    for stream_token in nphp_syntax::php_token_stream::split_into_stream_tokens(source_bytes) {
        let token_text = &source_bytes[stream_token.source_span.start_offset as usize
            ..stream_token.source_span.end_offset as usize];
        let next_color: Option<&[u8]> = match stream_token.token_name {
            Some("T_WHITESPACE") => {
                push_html_text(&mut highlighted_bytes, token_text);
                continue;
            }
            Some("T_INLINE_HTML") => None,
            Some("T_COMMENT" | "T_DOC_COMMENT") => Some(&comment_color),
            Some(
                "T_OPEN_TAG"
                | "T_OPEN_TAG_WITH_ECHO"
                | "T_CLOSE_TAG"
                | "T_LINE"
                | "T_FILE"
                | "T_DIR"
                | "T_TRAIT_C"
                | "T_METHOD_C"
                | "T_FUNC_C"
                | "T_PROPERTY_C"
                | "T_NS_C"
                | "T_CLASS_C",
            ) => Some(&default_color),
            Some("T_ENCAPSED_AND_WHITESPACE" | "T_CONSTANT_ENCAPSED_STRING") => Some(&string_color),
            None if token_text == b"\"" => Some(&string_color),
            Some(token_name) if VALUED_TOKEN_NAMES.contains(&token_name) => Some(&default_color),
            _ => Some(&keyword_color),
        };
        // php-src compares the settings' pointers, so two settings with
        // the same colour still change the span.
        if !std::ptr::eq(
            open_color.map_or(std::ptr::null(), <[u8]>::as_ptr),
            next_color.map_or(std::ptr::null(), <[u8]>::as_ptr),
        ) {
            if open_color.is_some() {
                highlighted_bytes.extend_from_slice(b"</span>");
            }
            open_color = next_color;
            if let Some(span_color) = open_color {
                highlighted_bytes.extend_from_slice(b"<span style=\"color: ");
                highlighted_bytes.extend_from_slice(span_color);
                highlighted_bytes.extend_from_slice(b"\">");
            }
        }
        push_html_text(&mut highlighted_bytes, token_text);
    }
    if open_color.is_some() {
        highlighted_bytes.extend_from_slice(b"</span>");
    }
    highlighted_bytes.extend_from_slice(b"</code></pre>");
    highlighted_bytes
}

/// php-src's `zend_html_puts()`: `<`, `>` and `&` escaped, a tab as four
/// spaces.
fn push_html_text(highlighted_bytes: &mut Vec<u8>, token_text: &[u8]) {
    for text_byte in token_text {
        match text_byte {
            b'<' => highlighted_bytes.extend_from_slice(b"&lt;"),
            b'>' => highlighted_bytes.extend_from_slice(b"&gt;"),
            b'&' => highlighted_bytes.extend_from_slice(b"&amp;"),
            b'\t' => highlighted_bytes.extend_from_slice(b"    "),
            _ => highlighted_bytes.push(*text_byte),
        }
    }
}
