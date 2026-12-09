//! INI settings: every directive the engine and the loaded extensions
//! own, with its value, its value at startup (php.ini and `-d`), and who
//! may change it (php-src's `zend_ini.c`: `INI_USER`, `INI_PERDIR`,
//! `INI_SYSTEM`).
//!
//! `ini_set()` changes only settings with `INI_USER` access, after the
//! setting's check accepts the value (php-src's `on_modify` handlers,
//! [`IniValueRule`]); `ini_restore()` and the end of the request put the
//! startup value back. `ini_get_all()` lists them sorted by name, as PHP
//! does (ignoring case).

use std::collections::HashMap;

use nphp_ext_api::ini_syntax::parse_quantity_with_error;
use nphp_runtime::{PhpString, RuntimeDiagnostic};

/// `INI_PERDIR`: `.user.ini` and `.htaccess` may change the setting.
pub const INI_PERDIR: u8 = 2;

/// Whether the engine itself owns a setting (php-src's `main.c` and
/// `zend.c`); an extension's settings are in its `ini_items`.
pub fn is_engine_setting(setting_name: &str) -> bool {
    ENGINE_INI_ITEMS
        .iter()
        .any(|engine_entry| engine_entry.setting_name == setting_name)
}

/// Who may change a setting: a mask of `INI_USER` (1), [`INI_PERDIR`]
/// (2) and `INI_SYSTEM` (4). An extension's setting is `INI_ALL` unless
/// PHP makes it stricter.
pub fn find_access_level(setting_name: &str) -> u8 {
    ENGINE_INI_ITEMS
        .iter()
        .find(|engine_entry| engine_entry.setting_name == setting_name)
        .map(|engine_entry| engine_entry.access_level)
        .or_else(|| {
            EXTENSION_ACCESS_ITEMS
                .iter()
                .find(|(access_name, _)| *access_name == setting_name)
                .map(|(_, access_level)| *access_level)
        })
        .unwrap_or(INI_ALL)
}

/// `INI_USER`: `ini_set()` may change the setting.
pub(super) const INI_USER: u8 = 1;
/// `INI_ALL`.
const INI_ALL: u8 = 7;

/// How a setting checks a new value (php-src's `on_modify` handlers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IniValueRule {
    /// Any value (`OnUpdateBool`, `OnUpdateString`, no handler).
    AnyValue,
    /// `OnUpdateLong`: any value; a malformed quantity warns.
    QuantityValue,
    /// `OnUpdateLongGEZero`: a negative quantity is refused.
    NonNegativeQuantity,
    /// `OnUpdateStringUnempty`: an empty string is refused.
    UnemptyString,
    /// `OnUpdateStrNotEmpty`: an empty string is refused.
    NotEmptyString,
    /// `OnSetPrecision` and `OnSetSerializePrecision`: below -1 is refused.
    PrecisionValue,
    /// `OnChangeMemoryLimit`.
    MemoryLimit,
    /// `OnUpdateAssertions`: -1 can't be switched to or from at runtime.
    AssertionLevel,
    /// `OnSetExceptionStringParamMaxLen`: 0 to 1000000.
    ParameterLength,
    /// `OnSetLogFilter`: `all`, `no-ctrl`, `ascii` or `raw`.
    LogFilter,
    /// `OnUpdateMailCrLfMode`: `crlf`, `lf`, `mixed` or `os`.
    LineEndingMode,
    /// `OnUpdateDefaultMimeTye`: no NUL, CR or LF.
    MimeType,
}

/// A setting the engine itself owns (php-src's `main.c` and `zend.c`):
/// name, default value, access, check.
pub(super) struct EngineIniEntry {
    setting_name: &'static str,
    default_value: Option<&'static str>,
    access_level: u8,
    value_rule: IniValueRule,
}

const fn define_entry(
    setting_name: &'static str,
    default_value: Option<&'static str>,
    access_level: u8,
    value_rule: IniValueRule,
) -> EngineIniEntry {
    EngineIniEntry {
        setting_name,
        default_value,
        access_level,
        value_rule,
    }
}

use IniValueRule::*;

/// The engine's settings with the CLI's defaults (the reference PHP's
/// `php -n`: `ini_get_all()` without the settings of extensions nphp
/// doesn't have).
const ENGINE_INI_ITEMS: &[EngineIniEntry] = &[
    define_entry("allow_url_fopen", Some("1"), 4, AnyValue),
    define_entry("allow_url_include", Some("0"), 4, AnyValue),
    define_entry("arg_separator.input", Some("&"), 6, NotEmptyString),
    define_entry("arg_separator.output", Some("&"), 7, NotEmptyString),
    define_entry("auto_append_file", None, 6, AnyValue),
    define_entry("auto_globals_jit", Some("1"), 6, AnyValue),
    define_entry("auto_prepend_file", None, 6, AnyValue),
    define_entry("browscap", None, 4, AnyValue),
    define_entry("default_mimetype", Some("text/html"), 7, MimeType),
    define_entry("disable_functions", Some(""), 4, AnyValue),
    define_entry("display_errors", Some("1"), 7, AnyValue),
    define_entry("display_startup_errors", Some("1"), 7, AnyValue),
    define_entry("doc_root", None, 4, UnemptyString),
    define_entry("docref_ext", Some(""), 7, AnyValue),
    define_entry("docref_root", Some(""), 7, AnyValue),
    define_entry("enable_dl", Some("1"), 4, AnyValue),
    define_entry("enable_post_data_reading", Some("1"), 6, AnyValue),
    define_entry("error_append_string", None, 7, AnyValue),
    define_entry("error_log", None, 7, AnyValue),
    define_entry("error_log_mode", Some("0644"), 7, QuantityValue),
    define_entry("error_prepend_string", None, 7, AnyValue),
    define_entry("error_reporting", None, 7, AnyValue),
    define_entry("expose_php", Some("1"), 4, AnyValue),
    define_entry(
        "extension_dir",
        Some("/usr/local/lib/php/extensions/no-debug-non-zts-20250925"),
        4,
        UnemptyString,
    ),
    define_entry("fatal_error_backtraces", Some("1"), 7, AnyValue),
    define_entry("fiber.stack_size", None, 7, QuantityValue),
    define_entry("file_uploads", Some("1"), 4, AnyValue),
    define_entry("hard_timeout", Some("2"), 4, QuantityValue),
    define_entry("highlight.comment", Some("#FF8000"), 7, AnyValue),
    define_entry("highlight.default", Some("#0000BB"), 7, AnyValue),
    define_entry("highlight.html", Some("#000000"), 7, AnyValue),
    define_entry("highlight.keyword", Some("#007700"), 7, AnyValue),
    define_entry("highlight.string", Some("#DD0000"), 7, AnyValue),
    define_entry("html_errors", Some("1"), 7, AnyValue),
    define_entry("ignore_repeated_errors", Some("0"), 7, AnyValue),
    define_entry("ignore_repeated_source", Some("0"), 7, AnyValue),
    define_entry("ignore_user_abort", Some("0"), 7, AnyValue),
    define_entry("implicit_flush", Some("0"), 7, AnyValue),
    define_entry(
        "include_path",
        Some(".:/usr/local/lib/php"),
        7,
        UnemptyString,
    ),
    define_entry("log_errors", Some("0"), 7, AnyValue),
    define_entry("mail.add_x_header", Some("0"), 6, AnyValue),
    define_entry("mail.cr_lf_mode", Some("crlf"), 6, LineEndingMode),
    define_entry("mail.force_extra_parameters", None, 6, AnyValue),
    define_entry("mail.log", None, 6, AnyValue),
    define_entry("mail.mixed_lf_and_crlf", Some("0"), 6, AnyValue),
    define_entry("max_execution_time", Some("30"), 7, AnyValue),
    define_entry("max_file_uploads", Some("20"), 6, AnyValue),
    define_entry(
        "max_input_nesting_level",
        Some("64"),
        6,
        NonNegativeQuantity,
    ),
    define_entry("max_input_time", Some("-1"), 6, QuantityValue),
    define_entry("max_input_vars", Some("1000"), 6, NonNegativeQuantity),
    define_entry("max_memory_limit", Some("-1"), 4, AnyValue),
    define_entry("max_multipart_body_parts", Some("-1"), 6, AnyValue),
    define_entry("memory_hard_limit_percent", None, 7, AnyValue),
    define_entry("memory_limit", Some("128M"), 7, MemoryLimit),
    define_entry("open_basedir", None, 7, AnyValue),
    define_entry("output_buffering", Some("0"), 6, QuantityValue),
    define_entry("output_handler", None, 6, AnyValue),
    define_entry("post_max_size", Some("8M"), 6, QuantityValue),
    define_entry("precision", Some("14"), 7, PrecisionValue),
    define_entry("realpath_cache_size", Some("4096K"), 4, QuantityValue),
    define_entry("realpath_cache_ttl", Some("120"), 4, QuantityValue),
    define_entry("register_argc_argv", Some("0"), 6, AnyValue),
    define_entry("report_memleaks", Some("1"), 7, AnyValue),
    define_entry("report_zend_debug", Some("0"), 7, AnyValue),
    define_entry("request_order", None, 6, AnyValue),
    define_entry("sendmail_from", None, 7, AnyValue),
    define_entry(
        "sendmail_path",
        Some("/usr/sbin/sendmail -t -i"),
        4,
        AnyValue,
    ),
    define_entry("serialize_precision", Some("-1"), 7, PrecisionValue),
    define_entry("short_open_tag", Some("1"), 6, AnyValue),
    define_entry("SMTP", Some("localhost"), 7, AnyValue),
    define_entry("smtp_port", Some("25"), 7, AnyValue),
    define_entry("sys_temp_dir", None, 4, UnemptyString),
    define_entry("syslog.facility", Some("LOG_USER"), 4, AnyValue),
    define_entry("syslog.filter", Some("no-ctrl"), 7, LogFilter),
    define_entry("syslog.ident", Some("php"), 4, AnyValue),
    define_entry("unserialize_callback_func", None, 7, AnyValue),
    define_entry("upload_max_filesize", Some("2M"), 6, QuantityValue),
    define_entry("upload_tmp_dir", None, 4, UnemptyString),
    define_entry("user_dir", None, 4, AnyValue),
    define_entry("user_ini.cache_ttl", Some("300"), 4, QuantityValue),
    define_entry("user_ini.filename", Some(".user.ini"), 4, AnyValue),
    define_entry("variables_order", Some("EGPCS"), 6, UnemptyString),
    define_entry("xmlrpc_error_number", Some("0"), 7, QuantityValue),
    define_entry("xmlrpc_errors", Some("0"), 4, AnyValue),
    define_entry("zend.assertions", Some("1"), 7, AssertionLevel),
    define_entry("zend.detect_unicode", Some("1"), 7, AnyValue),
    define_entry("zend.enable_gc", Some("1"), 7, AnyValue),
    define_entry("zend.exception_ignore_args", Some("0"), 7, AnyValue),
    define_entry(
        "zend.exception_string_param_max_len",
        Some("15"),
        7,
        ParameterLength,
    ),
    define_entry("zend.multibyte", Some("0"), 2, AnyValue),
    define_entry("zend.script_encoding", None, 7, AnyValue),
    define_entry("zend.signal_check", Some("0"), 4, AnyValue),
];

/// The access of extension settings that aren't `INI_ALL`.
const EXTENSION_ACCESS_ITEMS: &[(&str, u8)] = &[
    ("filter.default", 6),
    ("filter.default_flags", 6),
    ("mbstring.encoding_translation", 6),
    ("mysqli.allow_local_infile", 4),
    ("mysqli.allow_persistent", 4),
    ("mysqli.local_infile_directory", 4),
    ("mysqli.max_links", 4),
    ("mysqli.max_persistent", 4),
    ("mysqli.rollback_on_cached_plink", 4),
    ("opcache.blacklist_filename", 4),
    ("opcache.enable_cli", 4),
    ("opcache.enable_file_override", 4),
    ("opcache.error_log", 4),
    ("opcache.file_cache", 4),
    ("opcache.file_cache_consistency_checks", 4),
    ("opcache.file_cache_only", 4),
    ("opcache.file_cache_read_only", 4),
    ("opcache.force_restart_timeout", 4),
    ("opcache.huge_code_pages", 4),
    ("opcache.interned_strings_buffer", 4),
    ("opcache.jit_buffer_size", 4),
    ("opcache.jit_hot_func", 4),
    ("opcache.jit_hot_loop", 4),
    ("opcache.jit_hot_return", 4),
    ("opcache.jit_max_exit_counters", 4),
    ("opcache.jit_max_root_traces", 4),
    ("opcache.jit_max_side_traces", 4),
    ("opcache.lockfile_path", 4),
    ("opcache.log_verbosity_level", 4),
    ("opcache.max_accelerated_files", 4),
    ("opcache.max_file_size", 4),
    ("opcache.max_wasted_percentage", 4),
    ("opcache.memory_consumption", 4),
    ("opcache.opt_debug_level", 4),
    ("opcache.optimization_level", 4),
    ("opcache.preferred_memory_model", 4),
    ("opcache.preload", 4),
    ("opcache.preload_user", 4),
    ("opcache.protect_memory", 4),
    ("opcache.record_warnings", 4),
    ("opcache.restrict_api", 4),
    ("opcache.save_comments", 4),
    ("opcache.use_cwd", 4),
    ("opcache.validate_permission", 4),
    ("opcache.validate_root", 4),
    ("session.auto_start", 2),
    ("session.upload_progress.cleanup", 2),
    ("session.upload_progress.enabled", 2),
    ("session.upload_progress.freq", 2),
    ("session.upload_progress.min_freq", 2),
    ("session.upload_progress.name", 2),
    ("session.upload_progress.prefix", 2),
    ("zend.max_allowed_stack_size", 4),
    ("zend.reserved_stack_size", 4),
];

/// The checks of extension settings that have one (`OnUpdateLong`).
const EXTENSION_RULE_ITEMS: &[(&str, IniValueRule)] = &[
    ("default_socket_timeout", QuantityValue),
    ("unserialize_max_depth", QuantityValue),
    ("pcre.backtrack_limit", QuantityValue),
    ("pcre.recursion_limit", QuantityValue),
    ("mbstring.regex_retry_limit", QuantityValue),
    ("mbstring.regex_stack_limit", QuantityValue),
    ("session.gc_maxlifetime", QuantityValue),
    ("session.cache_expire", QuantityValue),
    ("session.cookie_lifetime", NonNegativeQuantity),
];

/// Extension settings whose default is no value (`NULL` in
/// `ini_get_all()`, the empty string in `ini_get()`).
const NULL_DEFAULT_ITEMS: &[&str] = &[
    "opcache.file_cache",
    "assert.callback",
    "filter.default_flags",
    "from",
    "input_encoding",
    "internal_encoding",
    "mbstring.detect_order",
    "mbstring.http_input",
    "mbstring.http_output",
    "mbstring.internal_encoding",
    "mbstring.substitute_character",
    "mysqli.default_host",
    "mysqli.default_pw",
    "mysqli.default_user",
    "mysqli.local_infile_directory",
    "output_encoding",
    "user_agent",
];

/// One setting.
pub(super) struct IniDirective {
    /// The owner's module name in lower case (`core`, `date`, ...).
    pub(super) owner_name: String,
    pub(super) current_value: Option<PhpString>,
    /// The startup value, once the script has changed the setting.
    pub(super) original_value: Option<Option<PhpString>>,
    pub(super) access_level: u8,
    pub(super) value_rule: IniValueRule,
}

impl IniDirective {
    /// The value at startup (`global_value`).
    pub(super) fn get_startup_value(&self) -> Option<&PhpString> {
        match &self.original_value {
            Some(original_value) => original_value.as_ref(),
            None => self.current_value.as_ref(),
        }
    }
}

/// Every setting, by name.
#[derive(Default)]
pub(super) struct IniStore {
    pub(super) directive_map: HashMap<String, IniDirective>,
}

impl IniStore {
    /// The engine's settings, with their startup values from php.ini and
    /// `-d` (a value the setting's check refuses keeps the default).
    pub(super) fn create_store(configured_items: &[(String, String)]) -> Self {
        let mut directive_map = HashMap::with_capacity(ENGINE_INI_ITEMS.len() + 64);
        for engine_entry in ENGINE_INI_ITEMS {
            let configured_value = configured_items
                .iter()
                .rev()
                .find(|(configured_name, _)| configured_name == engine_entry.setting_name)
                .map(|(_, configured_value)| configured_value.as_str());
            let mut current_value = engine_entry.default_value.map(PhpString::from);
            if let Some(configured_value) = configured_value {
                let new_value = PhpString::from(configured_value);
                let mut ignored_items = Vec::new();
                if check_rule_value(
                    engine_entry.value_rule,
                    engine_entry.setting_name,
                    &new_value,
                    current_value.as_ref(),
                    true,
                    &mut ignored_items,
                ) {
                    current_value = Some(new_value);
                }
            }
            directive_map.insert(
                engine_entry.setting_name.to_string(),
                IniDirective {
                    owner_name: "core".to_string(),
                    current_value,
                    original_value: None,
                    access_level: engine_entry.access_level,
                    value_rule: engine_entry.value_rule,
                },
            );
        }
        Self { directive_map }
    }

    /// Adds an extension's setting with its startup value.
    pub(super) fn insert_extension_directive(
        &mut self,
        owner_name: &str,
        setting_name: &str,
        startup_value: PhpString,
        is_configured: bool,
    ) {
        let access_level = EXTENSION_ACCESS_ITEMS
            .iter()
            .find(|(access_name, _)| *access_name == setting_name)
            .map_or(INI_ALL, |(_, access_level)| *access_level);
        let current_value = if !is_configured
            && startup_value.is_empty()
            && NULL_DEFAULT_ITEMS.contains(&setting_name)
        {
            None
        } else {
            Some(startup_value)
        };
        self.directive_map.insert(
            setting_name.to_string(),
            IniDirective {
                owner_name: owner_name.to_ascii_lowercase(),
                current_value,
                original_value: None,
                access_level,
                value_rule: EXTENSION_RULE_ITEMS
                    .iter()
                    .find(|(rule_name, _)| *rule_name == setting_name)
                    .map_or(IniValueRule::AnyValue, |(_, value_rule)| *value_rule),
            },
        );
    }

    /// A setting's value as `ini_get()` returns it (no value reads as
    /// the empty string); `None` when there is no such setting.
    pub(super) fn read_value(&self, setting_name: &str) -> Option<PhpString> {
        self.directive_map.get(setting_name).map(|ini_directive| {
            ini_directive
                .current_value
                .clone()
                .unwrap_or_else(|| PhpString::from(""))
        })
    }

    /// Stores a new value (the checks were done); remembers the startup
    /// value the first time.
    pub(super) fn store_value(&mut self, setting_name: &str, new_value: PhpString) -> bool {
        let Some(ini_directive) = self.directive_map.get_mut(setting_name) else {
            return false;
        };
        if ini_directive.original_value.is_none() {
            ini_directive.original_value = Some(ini_directive.current_value.clone());
        }
        ini_directive.current_value = Some(new_value);
        true
    }
}

/// Runs a setting's check on a new value; false refuses it. Warnings
/// (without a function prefix: php-src reports them with `zend_error()`)
/// go to `diagnostic_items`.
pub(super) fn check_rule_value(
    value_rule: IniValueRule,
    setting_name: &str,
    new_value: &PhpString,
    current_value: Option<&PhpString>,
    is_startup: bool,
    diagnostic_items: &mut Vec<RuntimeDiagnostic>,
) -> bool {
    let value_bytes = new_value.get_byte_slice();
    let mut warn_quantity = |is_unsigned: bool| -> i64 {
        let (quantity_value, error_text) = parse_quantity_with_error(value_bytes, is_unsigned);
        if let Some(error_text) = error_text {
            diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                "Invalid \"{setting_name}\" setting. {error_text}"
            )));
        }
        quantity_value
    };
    match value_rule {
        AnyValue => true,
        QuantityValue => {
            warn_quantity(false);
            true
        }
        NonNegativeQuantity => warn_quantity(false) >= 0,
        UnemptyString | NotEmptyString => !value_bytes.is_empty(),
        PrecisionValue => parse_leading_long(value_bytes) >= -1,
        ParameterLength => (0..=1_000_000).contains(&parse_leading_long(value_bytes)),
        MemoryLimit => {
            let limit_value = warn_quantity(true);
            if is_startup || limit_value == -1 {
                return true;
            }
            // php-src's `zend_set_memory_limit()`: not below what the
            // request uses, in whole 2 MiB chunks.
            let real_usage = nphp_runtime::allocation_counter::read_real_usage() as u64;
            if (limit_value as u64) < real_usage {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                    "Failed to set memory limit to {} bytes (Current memory usage is {real_usage} bytes)",
                    limit_value as u64
                )));
                return false;
            }
            true
        }
        AssertionLevel => {
            let new_level = warn_quantity(false);
            let current_level = current_value.map_or(1, |current_value| {
                parse_quantity_with_error(current_value.get_byte_slice(), false).0
            });
            if !is_startup && new_level != current_level && (current_level < 0 || new_level < 0) {
                diagnostic_items.push(RuntimeDiagnostic::create_warning(
                    "zend.assertions may be completely enabled or disabled only in php.ini",
                ));
                return false;
            }
            true
        }
        LogFilter => matches!(value_bytes, b"all" | b"no-ctrl" | b"ascii" | b"raw"),
        LineEndingMode => {
            if value_bytes.is_empty() || matches!(value_bytes, b"crlf" | b"lf" | b"mixed" | b"os") {
                return true;
            }
            diagnostic_items.push(RuntimeDiagnostic::create_warning(format!(
                "ini_set(): Invalid value \"{}\" for mail.cr_lf_mode. Must be one of: \"crlf\", \"lf\", \"mixed\", \"os\"",
                new_value.convert_to_lossy_text()
            )));
            false
        }
        MimeType => !value_bytes
            .iter()
            .any(|mime_byte| matches!(mime_byte, 0 | b'\r' | b'\n')),
    }
}

/// C's `atoll()`.
fn parse_leading_long(value_bytes: &[u8]) -> i64 {
    let trimmed_bytes = value_bytes.trim_ascii_start();
    let (is_negative, digit_bytes) = match trimmed_bytes.first() {
        Some(b'-') => (true, &trimmed_bytes[1..]),
        Some(b'+') => (false, &trimmed_bytes[1..]),
        _ => (false, trimmed_bytes),
    };
    let mut parsed_value: i64 = 0;
    for digit_byte in digit_bytes
        .iter()
        .take_while(|digit_byte| digit_byte.is_ascii_digit())
    {
        parsed_value = parsed_value
            .saturating_mul(10)
            .saturating_add(i64::from(digit_byte - b'0'));
    }
    if is_negative {
        -parsed_value
    } else {
        parsed_value
    }
}
