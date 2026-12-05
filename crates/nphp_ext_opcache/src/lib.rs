//! PHP's `Zend OPcache` extension: its functions and settings, answered
//! from nphp's own compiled-unit cache (`nphp_vm::unit_cache`, through
//! `nphp_ext_api::code_cache`), ported from php-src's
//! `ext/opcache/zend_accelerator_module.c`.
//!
//! PHP 8.5 always includes OPcache, and applications call it:
//! WordPress calls `opcache_invalidate()` after every update and reads
//! `opcache_get_status()` in Site Health; Laravel calls
//! `opcache_invalidate()` after it rewrites a PHP file. On the command line
//! OPcache is off (`opcache.enable_cli=0`): there is no running cache, and
//! the functions return false as PHP's do. A server (`nphp fpm`, `nphp -S`)
//! runs the cache, and they work on it.

use std::path::{Path, PathBuf};

use nphp_ext_api::code_cache::{CodeCacheStatus, find_code_cache};
use nphp_ext_api::sapi_request::SapiState;
use nphp_ext_api::{
    ArrayKey, ExtensionModule, IniEntry, NativeContext, NativeContextShortcut, NativeHandler,
    NativeResult, PhpArray, PhpString, PhpValue,
};

pub static OPCACHE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "Zend OPcache",
    extension_version: "8.5.13",
    stub_source: include_str!("opcache.stub.php"),
    function_items: OPCACHE_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: OPCACHE_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const OPCACHE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("opcache_reset", run_opcache_reset),
    ("opcache_get_status", run_opcache_get_status),
    ("opcache_compile_file", run_opcache_compile_file),
    ("opcache_invalidate", run_opcache_invalidate),
    ("opcache_jit_blacklist", run_opcache_jit_blacklist),
    ("opcache_get_configuration", run_opcache_get_configuration),
    ("opcache_is_script_cached", run_opcache_is_script_cached),
    (
        "opcache_is_script_cached_in_file_cache",
        run_opcache_is_script_cached_in_file_cache,
    ),
];

/// How `opcache_get_configuration()` shows a setting.
#[derive(Clone, Copy)]
enum DirectiveKind {
    Flag,
    Number,
    /// A size in megabytes, shown in bytes.
    Megabytes,
    /// A percentage, shown as a fraction.
    Percentage,
    /// A size with an optional `K`/`M`/`G` suffix, shown in bytes.
    Quantity,
    Decimal,
    Text,
}

use DirectiveKind::{Decimal, Flag, Megabytes, Number, Percentage, Quantity, Text};

/// The settings, in `opcache_get_configuration()`'s order, with php-src's
/// defaults.
const DIRECTIVE_ITEMS: &[(&str, &str, DirectiveKind)] = &[
    ("opcache.enable", "1", Flag),
    ("opcache.enable_cli", "0", Flag),
    ("opcache.use_cwd", "1", Flag),
    ("opcache.validate_timestamps", "1", Flag),
    ("opcache.validate_permission", "0", Flag),
    ("opcache.validate_root", "0", Flag),
    ("opcache.dups_fix", "0", Flag),
    ("opcache.revalidate_path", "0", Flag),
    ("opcache.log_verbosity_level", "1", Number),
    ("opcache.memory_consumption", "128", Megabytes),
    ("opcache.interned_strings_buffer", "8", Number),
    ("opcache.max_accelerated_files", "10000", Number),
    ("opcache.max_wasted_percentage", "5", Percentage),
    ("opcache.force_restart_timeout", "180", Number),
    ("opcache.revalidate_freq", "2", Number),
    ("opcache.preferred_memory_model", "", Text),
    ("opcache.blacklist_filename", "", Text),
    ("opcache.max_file_size", "0", Number),
    ("opcache.error_log", "", Text),
    ("opcache.protect_memory", "0", Flag),
    ("opcache.save_comments", "1", Flag),
    ("opcache.record_warnings", "0", Flag),
    ("opcache.enable_file_override", "0", Flag),
    ("opcache.optimization_level", "0x7FFEBFFF", Number),
    ("opcache.lockfile_path", "/tmp", Text),
    ("opcache.file_cache", "", Text),
    ("opcache.file_cache_read_only", "0", Flag),
    ("opcache.file_cache_only", "0", Flag),
    ("opcache.file_cache_consistency_checks", "1", Flag),
    ("opcache.file_update_protection", "2", Number),
    ("opcache.opt_debug_level", "0", Number),
    ("opcache.restrict_api", "", Text),
    ("opcache.huge_code_pages", "0", Flag),
    ("opcache.preload", "", Text),
    ("opcache.preload_user", "", Text),
    ("opcache.jit", "disable", Text),
    ("opcache.jit_buffer_size", "64M", Quantity),
    ("opcache.jit_debug", "0", Number),
    ("opcache.jit_bisect_limit", "0", Number),
    ("opcache.jit_blacklist_root_trace", "16", Number),
    ("opcache.jit_blacklist_side_trace", "8", Number),
    ("opcache.jit_hot_func", "127", Number),
    ("opcache.jit_hot_loop", "61", Number),
    ("opcache.jit_hot_return", "8", Number),
    ("opcache.jit_hot_side_exit", "8", Number),
    ("opcache.jit_max_exit_counters", "8192", Number),
    ("opcache.jit_max_loop_unrolls", "8", Number),
    ("opcache.jit_max_polymorphic_calls", "2", Number),
    ("opcache.jit_max_recursive_calls", "2", Number),
    ("opcache.jit_max_recursive_returns", "2", Number),
    ("opcache.jit_max_root_traces", "1024", Number),
    ("opcache.jit_max_side_traces", "128", Number),
    ("opcache.jit_prof_threshold", "0.005", Decimal),
    ("opcache.jit_max_trace_length", "1024", Number),
];

macro_rules! define_ini_items {
    ($($setting_name:literal => $default_value:literal),* $(,)?) => {
        const OPCACHE_INI_ITEMS: &[IniEntry] = &[
            $(IniEntry {
                setting_name: $setting_name,
                default_value: $default_value,
                check_value: None,
                setting_deprecation: None,
            },)*
        ];
    };
}

// The settings in `ini_get_all()`'s order (sorted by name).
define_ini_items! {
    "opcache.blacklist_filename" => "",
    "opcache.dups_fix" => "0",
    "opcache.enable" => "1",
    "opcache.enable_cli" => "0",
    "opcache.enable_file_override" => "0",
    "opcache.error_log" => "",
    "opcache.file_cache" => "",
    "opcache.file_cache_consistency_checks" => "1",
    "opcache.file_cache_only" => "0",
    "opcache.file_cache_read_only" => "0",
    "opcache.file_update_protection" => "2",
    "opcache.force_restart_timeout" => "180",
    "opcache.huge_code_pages" => "0",
    "opcache.interned_strings_buffer" => "8",
    "opcache.jit" => "disable",
    "opcache.jit_bisect_limit" => "0",
    "opcache.jit_blacklist_root_trace" => "16",
    "opcache.jit_blacklist_side_trace" => "8",
    "opcache.jit_buffer_size" => "64M",
    "opcache.jit_debug" => "0",
    "opcache.jit_hot_func" => "127",
    "opcache.jit_hot_loop" => "61",
    "opcache.jit_hot_return" => "8",
    "opcache.jit_hot_side_exit" => "8",
    "opcache.jit_max_exit_counters" => "8192",
    "opcache.jit_max_loop_unrolls" => "8",
    "opcache.jit_max_polymorphic_calls" => "2",
    "opcache.jit_max_recursive_calls" => "2",
    "opcache.jit_max_recursive_returns" => "2",
    "opcache.jit_max_root_traces" => "1024",
    "opcache.jit_max_side_traces" => "128",
    "opcache.jit_max_trace_length" => "1024",
    "opcache.jit_prof_threshold" => "0.005",
    "opcache.lockfile_path" => "/tmp",
    "opcache.log_verbosity_level" => "1",
    "opcache.max_accelerated_files" => "10000",
    "opcache.max_file_size" => "0",
    "opcache.max_wasted_percentage" => "5",
    "opcache.memory_consumption" => "128",
    "opcache.opt_debug_level" => "0",
    "opcache.optimization_level" => "0x7FFEBFFF",
    "opcache.preferred_memory_model" => "",
    "opcache.preload" => "",
    "opcache.preload_user" => "",
    "opcache.protect_memory" => "0",
    "opcache.record_warnings" => "0",
    "opcache.restrict_api" => "",
    "opcache.revalidate_freq" => "2",
    "opcache.revalidate_path" => "0",
    "opcache.save_comments" => "1",
    "opcache.use_cwd" => "1",
    "opcache.validate_permission" => "0",
    "opcache.validate_root" => "0",
    "opcache.validate_timestamps" => "1",
}

/// php-src's `validate_api_restriction()`: with `opcache.restrict_api`
/// set, only scripts under that path may call the API; others get a
/// warning and false.
fn check_api_restriction(native_context: &mut dyn NativeContext) -> bool {
    let restrict_path = native_context
        .read_ini_value("opcache.restrict_api")
        .unwrap_or_default();
    if restrict_path.is_empty() {
        return true;
    }
    let sapi_state = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .clone();
    let script_path = sapi_state
        .sapi_request
        .server_variable_items
        .iter()
        .rev()
        .find(|(variable_name, _)| variable_name == b"SCRIPT_FILENAME")
        .map(|(_, variable_value)| variable_value.clone());
    if script_path
        .is_some_and(|script_path| script_path.starts_with(restrict_path.get_byte_slice()))
    {
        return true;
    }
    native_context.report_diagnostic(
        nphp_ext_api::DiagnosticLevel::Warning,
        "Zend OPcache API is restricted by \"restrict_api\" configuration directive".to_string(),
    );
    false
}

/// The full path of a file, as OPcache keys its cache (the real path;
/// the path as given when the file is gone).
fn resolve_script_path(file_name: &PhpString) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let given_path = Path::new(std::ffi::OsStr::from_bytes(file_name.get_byte_slice()));
    std::fs::canonicalize(given_path).unwrap_or_else(|_| given_path.to_path_buf())
}

fn set_entry(target_array: &mut PhpArray, entry_name: &str, entry_value: PhpValue) {
    target_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
}

/// `opcache_reset(): bool`
fn run_opcache_reset(native_context: &mut dyn NativeContext) -> NativeResult {
    if !check_api_restriction(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let Some(code_cache) = find_code_cache() else {
        return Ok(PhpValue::Bool(false));
    };
    code_cache.reset_code_cache();
    Ok(PhpValue::Bool(true))
}

/// `opcache_invalidate(string $filename, bool $force = false): bool`
fn run_opcache_invalidate(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context.read_string_argument(0);
    let is_forced = native_context.read_bool_argument(1);
    if !check_api_restriction(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let Some(code_cache) = find_code_cache() else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Bool(code_cache.invalidate_cached_script(
        &resolve_script_path(&file_name),
        is_forced,
    )))
}

/// `opcache_is_script_cached(string $filename): bool`
fn run_opcache_is_script_cached(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context.read_string_argument(0);
    if !check_api_restriction(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let Some(code_cache) = find_code_cache() else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Bool(
        code_cache.is_script_cached(&resolve_script_path(&file_name)),
    ))
}

/// `opcache_is_script_cached_in_file_cache(string $filename): bool`:
/// nphp has no file cache (`opcache.file_cache`).
fn run_opcache_is_script_cached_in_file_cache(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    if !check_api_restriction(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(false))
}

/// `opcache_jit_blacklist(Closure $closure): void`: nphp has no JIT yet.
fn run_opcache_jit_blacklist(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// `opcache_compile_file(string $filename): bool`: compiles a file into
/// the cache without running it.
fn run_opcache_compile_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context.read_string_argument(0);
    if find_code_cache().is_none() {
        native_context.report_diagnostic(
            nphp_ext_api::DiagnosticLevel::Notice,
            "Zend OPcache has not been properly started, can't compile file".to_string(),
        );
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(
        native_context.compile_cached_file(file_name.get_byte_slice()),
    ))
}

/// `opcache_get_status(bool $include_scripts = true): array|false`, with
/// the fields of php-src's (WordPress's Site Health reads
/// `opcache_enabled`, `cache_full`, `memory_usage`,
/// `interned_strings_usage` and `opcache_statistics`).
fn run_opcache_get_status(native_context: &mut dyn NativeContext) -> NativeResult {
    let include_scripts =
        !native_context.is_argument_passed(0) || native_context.read_bool_argument(0);
    if !check_api_restriction(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let Some(code_cache) = find_code_cache() else {
        return Ok(PhpValue::Bool(false));
    };
    let cache_status = code_cache.read_cache_status(include_scripts);
    let interned_buffer_size = read_ini_number(native_context, "opcache.interned_strings_buffer")
        .max(0) as usize
        * 1024
        * 1024;
    Ok(PhpValue::Array(build_status_array(
        &cache_status,
        include_scripts,
        interned_buffer_size,
    )))
}

fn build_status_array(
    cache_status: &CodeCacheStatus,
    include_scripts: bool,
    interned_buffer_size: usize,
) -> PhpArray {
    let mut status_array = PhpArray::create_empty();
    set_entry(&mut status_array, "opcache_enabled", PhpValue::Bool(true));
    set_entry(
        &mut status_array,
        "cache_full",
        PhpValue::Bool(cache_status.is_cache_full),
    );
    set_entry(&mut status_array, "restart_pending", PhpValue::Bool(false));
    set_entry(
        &mut status_array,
        "restart_in_progress",
        PhpValue::Bool(false),
    );
    let mut memory_array = PhpArray::create_empty();
    let free_size = cache_status
        .memory_limit_size
        .saturating_sub(cache_status.used_memory_size + cache_status.wasted_memory_size);
    set_entry(
        &mut memory_array,
        "used_memory",
        PhpValue::Int(cache_status.used_memory_size as i64),
    );
    set_entry(
        &mut memory_array,
        "free_memory",
        PhpValue::Int(free_size as i64),
    );
    set_entry(
        &mut memory_array,
        "wasted_memory",
        PhpValue::Int(cache_status.wasted_memory_size as i64),
    );
    set_entry(
        &mut memory_array,
        "current_wasted_percentage",
        PhpValue::Float(
            cache_status.wasted_memory_size as f64 / cache_status.memory_limit_size.max(1) as f64
                * 100.0,
        ),
    );
    set_entry(
        &mut status_array,
        "memory_usage",
        PhpValue::Array(memory_array),
    );
    // nphp's strings aren't interned in a shared buffer: the buffer is
    // reported as configured, and unused.
    let mut interned_array = PhpArray::create_empty();
    set_entry(
        &mut interned_array,
        "buffer_size",
        PhpValue::Int(interned_buffer_size as i64),
    );
    set_entry(&mut interned_array, "used_memory", PhpValue::Int(0));
    set_entry(
        &mut interned_array,
        "free_memory",
        PhpValue::Int(interned_buffer_size as i64),
    );
    set_entry(&mut interned_array, "number_of_strings", PhpValue::Int(0));
    set_entry(
        &mut status_array,
        "interned_strings_usage",
        PhpValue::Array(interned_array),
    );
    let mut statistics_array = PhpArray::create_empty();
    let count_items: [(&str, i64); 10] = [
        (
            "num_cached_scripts",
            cache_status.cached_script_count as i64,
        ),
        ("num_cached_keys", cache_status.cached_script_count as i64),
        ("max_cached_keys", cache_status.max_cached_key_count as i64),
        ("hits", cache_status.hit_count as i64),
        ("start_time", cache_status.start_time),
        ("last_restart_time", cache_status.last_restart_time),
        ("oom_restarts", cache_status.oom_restart_count as i64),
        ("hash_restarts", cache_status.hash_restart_count as i64),
        ("manual_restarts", cache_status.manual_restart_count as i64),
        ("misses", cache_status.miss_count as i64),
    ];
    for (entry_name, entry_count) in count_items {
        set_entry(
            &mut statistics_array,
            entry_name,
            PhpValue::Int(entry_count),
        );
    }
    set_entry(&mut statistics_array, "blacklist_misses", PhpValue::Int(0));
    set_entry(
        &mut statistics_array,
        "blacklist_miss_ratio",
        PhpValue::Float(0.0),
    );
    let lookup_count = cache_status.hit_count + cache_status.miss_count;
    set_entry(
        &mut statistics_array,
        "opcache_hit_rate",
        PhpValue::Float(if lookup_count == 0 {
            0.0
        } else {
            cache_status.hit_count as f64 * 100.0 / lookup_count as f64
        }),
    );
    set_entry(
        &mut status_array,
        "opcache_statistics",
        PhpValue::Array(statistics_array),
    );
    if include_scripts {
        let mut scripts_array = PhpArray::create_empty();
        for script_status in &cache_status.script_items {
            let mut script_array = PhpArray::create_empty();
            set_entry(
                &mut script_array,
                "full_path",
                PhpValue::String(PhpString::from(script_status.full_path.as_slice())),
            );
            set_entry(
                &mut script_array,
                "hits",
                PhpValue::Int(script_status.hit_count as i64),
            );
            set_entry(
                &mut script_array,
                "memory_consumption",
                PhpValue::Int(script_status.memory_consumption as i64),
            );
            set_entry(
                &mut script_array,
                "last_used",
                PhpValue::from(format_ctime_text(script_status.last_used_time).as_str()),
            );
            set_entry(
                &mut script_array,
                "last_used_timestamp",
                PhpValue::Int(script_status.last_used_time),
            );
            set_entry(
                &mut script_array,
                "timestamp",
                PhpValue::Int(script_status.modify_time),
            );
            set_entry(
                &mut script_array,
                "revalidate",
                PhpValue::Int(script_status.revalidate_time),
            );
            scripts_array.set_value(
                ArrayKey::create_from_string(PhpString::from(script_status.full_path.as_slice())),
                PhpValue::Array(script_array),
            );
        }
        set_entry(&mut status_array, "scripts", PhpValue::Array(scripts_array));
    }
    let mut jit_array = PhpArray::create_empty();
    for (entry_name, entry_value) in [
        ("enabled", PhpValue::Bool(false)),
        ("on", PhpValue::Bool(false)),
        ("kind", PhpValue::Int(0)),
        ("opt_level", PhpValue::Int(0)),
        ("opt_flags", PhpValue::Int(0)),
        ("buffer_size", PhpValue::Int(0)),
        ("buffer_free", PhpValue::Int(0)),
    ] {
        set_entry(&mut jit_array, entry_name, entry_value);
    }
    set_entry(&mut status_array, "jit", PhpValue::Array(jit_array));
    status_array
}

/// C's `ctime()` without its line break: "Sat Dec  5 15:19:17 2026".
/// Built from `localtime_r()`, since musl's libc crate has no `ctime_r()`.
fn format_ctime_text(unix_seconds: i64) -> String {
    const DAY_NAME_ITEMS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTH_NAME_ITEMS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // musl's `time_t` alias is marked deprecated (it changed size in musl
    // 1.2); it is 64-bit on every target nphp builds for.
    #[allow(deprecated)]
    let unix_time = unix_seconds as libc::time_t;
    // SAFETY: an all-zero `tm` is a valid value for localtime_r to fill.
    let mut local_time: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    if unsafe { libc::localtime_r(&unix_time, &mut local_time) }.is_null() {
        return String::new();
    }
    let (Some(day_name), Some(month_name)) = (
        usize::try_from(local_time.tm_wday)
            .ok()
            .and_then(|day_index| DAY_NAME_ITEMS.get(day_index)),
        usize::try_from(local_time.tm_mon)
            .ok()
            .and_then(|month_index| MONTH_NAME_ITEMS.get(month_index)),
    ) else {
        return String::new();
    };
    format!(
        "{day_name} {month_name}{:3} {:02}:{:02}:{:02} {}",
        local_time.tm_mday,
        local_time.tm_hour,
        local_time.tm_min,
        local_time.tm_sec,
        i64::from(local_time.tm_year) + 1900
    )
}

/// C's `strtol(text, NULL, 0)`-like reading of a setting: decimal, or hex
/// with `0x`.
fn parse_setting_number(value_text: &str) -> i64 {
    let trimmed_text = value_text.trim();
    if let Some(hex_text) = trimmed_text
        .strip_prefix("0x")
        .or_else(|| trimmed_text.strip_prefix("0X"))
    {
        return i64::from_str_radix(hex_text, 16).unwrap_or(0);
    }
    let digit_end = trimmed_text
        .char_indices()
        .find(|(char_index, digit_char)| {
            !(digit_char.is_ascii_digit() || (*char_index == 0 && *digit_char == '-'))
        })
        .map_or(trimmed_text.len(), |(char_index, _)| char_index);
    trimmed_text[..digit_end].parse::<i64>().unwrap_or(0)
}

fn read_ini_number(native_context: &mut dyn NativeContext, setting_name: &str) -> i64 {
    native_context
        .read_ini_value(setting_name)
        .map_or(0, |setting_value| {
            parse_setting_number(&setting_value.convert_to_lossy_text())
        })
}

/// `opcache_get_configuration(): array|false`: the settings, their
/// version and the blacklist.
fn run_opcache_get_configuration(native_context: &mut dyn NativeContext) -> NativeResult {
    if !check_api_restriction(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let mut directive_array = PhpArray::create_empty();
    for (setting_name, default_value, directive_kind) in DIRECTIVE_ITEMS {
        let setting_text = native_context.read_ini_value(setting_name).map_or_else(
            || default_value.to_string(),
            |setting_value| setting_value.convert_to_lossy_text(),
        );
        let directive_value = match directive_kind {
            Flag => PhpValue::Bool(
                matches!(
                    setting_text.trim().to_ascii_lowercase().as_str(),
                    "1" | "on" | "yes" | "true"
                ) || parse_setting_number(&setting_text) != 0,
            ),
            Number => PhpValue::Int(parse_setting_number(&setting_text)),
            Megabytes => PhpValue::Int(parse_setting_number(&setting_text).max(8) * 1024 * 1024),
            Percentage => PhpValue::Float(parse_setting_number(&setting_text) as f64 / 100.0),
            Quantity => {
                let (quantity_value, _) = nphp_ext_api::ini_syntax::parse_quantity_with_error(
                    setting_text.as_bytes(),
                    false,
                );
                PhpValue::Int(quantity_value)
            }
            Decimal => PhpValue::Float(setting_text.trim().parse::<f64>().unwrap_or(0.0)),
            Text => PhpValue::from(setting_text.as_str()),
        };
        set_entry(&mut directive_array, setting_name, directive_value);
    }
    let mut configuration_array = PhpArray::create_empty();
    set_entry(
        &mut configuration_array,
        "directives",
        PhpValue::Array(directive_array),
    );
    let mut version_array = PhpArray::create_empty();
    set_entry(&mut version_array, "version", PhpValue::from("8.5.13"));
    set_entry(
        &mut version_array,
        "opcache_product_name",
        PhpValue::from("Zend OPcache"),
    );
    set_entry(
        &mut configuration_array,
        "version",
        PhpValue::Array(version_array),
    );
    set_entry(
        &mut configuration_array,
        "blacklist",
        PhpValue::Array(PhpArray::create_empty()),
    );
    Ok(PhpValue::Array(configuration_array))
}

#[cfg(test)]
mod tests {
    use super::format_ctime_text;

    /// The text is C's `ctime()` without its line break, compared with
    /// glibc's own `ctime_r()` (musl's libc crate lacks it).
    #[cfg(target_env = "gnu")]
    #[test]
    fn check_format_ctime_text_matches_ctime() {
        for unix_seconds in [0_i64, 1_000_000_000, 1_764_947_957, 1_772_323_200] {
            let unix_time = unix_seconds as libc::time_t;
            let mut time_buffer = [0 as libc::c_char; 64];
            // SAFETY: ctime_r writes at most 26 bytes into the buffer.
            let result_pointer = unsafe { libc::ctime_r(&unix_time, time_buffer.as_mut_ptr()) };
            assert!(!result_pointer.is_null());
            // SAFETY: ctime_r wrote a NUL-terminated string.
            let expected_text = unsafe { std::ffi::CStr::from_ptr(time_buffer.as_ptr()) }
                .to_string_lossy()
                .trim_end_matches('\n')
                .to_string();
            assert_eq!(format_ctime_text(unix_seconds), expected_text);
        }
    }
}
