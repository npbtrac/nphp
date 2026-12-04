//! INI settings and configuration files: `ini_get_all()`,
//! `ini_restore()`, `get_cfg_var()`, `ini_parse_quantity()`,
//! `php_ini_loaded_file()`, `php_ini_scanned_files()`, `parse_ini_string()`
//! and `parse_ini_file()`; and `phpversion()`. (`ini_get()` and
//! `ini_set()` are run by the engine.)

use std::path::Path;

use nphp_ext_api::ini_syntax::{
    IniEvent, IniLookup, IniScannerMode, IniValue, parse_ini_source, parse_quantity_with_error,
};
use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, IniEntry, NativeContext, NativeContextShortcut, NativeResult,
    PhpArray, PhpString, PhpValue,
};

/// The settings the `standard` extension owns (php-src's
/// `basic_functions.c`, `assert.c`, `file.c`, `var.c` and
/// `url_scanner_ex.re`).
pub const STANDARD_INI_ITEMS: &[IniEntry] = &[
    define_setting("assert.active", "1"),
    define_setting("assert.bail", "0"),
    define_setting("assert.warning", "1"),
    define_setting("assert.callback", ""),
    define_setting("assert.exception", "1"),
    define_setting("user_agent", ""),
    define_setting("from", ""),
    define_setting("default_socket_timeout", "60"),
    define_setting("auto_detect_line_endings", "0"),
    define_setting("unserialize_max_depth", "4096"),
    IniEntry {
        check_value: Some(check_trans_sid_tags),
        ..define_setting("session.trans_sid_tags", TRANS_SID_TAGS_DEFAULT)
    },
    IniEntry {
        check_value: Some(check_trans_sid_hosts),
        ..define_setting("session.trans_sid_hosts", "")
    },
    define_setting("url_rewriter.tags", "form="),
    define_setting("url_rewriter.hosts", ""),
];

/// `session.trans_sid_tags`' default: the only value not deprecated.
const TRANS_SID_TAGS_DEFAULT: &str = "a=href,area=href,frame=src,form=";

/// `session.trans_sid_tags` (GET/POST sessions, deprecated in PHP 8.4):
/// any value but the default reports the deprecation.
fn check_trans_sid_tags(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    if new_value.get_byte_slice() != TRANS_SID_TAGS_DEFAULT.as_bytes() {
        report_trans_sid_deprecation("session.trans_sid_tags");
    }
    Ok(())
}

/// `session.trans_sid_hosts`: any value but empty is deprecated.
fn check_trans_sid_hosts(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    if !new_value.is_empty() {
        report_trans_sid_deprecation("session.trans_sid_hosts");
    }
    Ok(())
}

fn report_trans_sid_deprecation(setting_name: &str) {
    nphp_ext_api::report_ini_diagnostic(nphp_ext_api::IniCheckDiagnostic {
        diagnostic_level: DiagnosticLevel::Deprecated,
        diagnostic_message: format!("Usage of {setting_name} INI setting is deprecated"),
        has_function_prefix: true,
    });
}

const fn define_setting(setting_name: &'static str, default_value: &'static str) -> IniEntry {
    IniEntry {
        setting_name,
        default_value,
        check_value: None,
        setting_deprecation: None,
    }
}

/// `ini_get_all(?string $extension = null, bool $details = true): array|false`
pub fn run_ini_get_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let extension_name = native_context
        .read_optional_string_argument(0)
        .map(|extension_name| extension_name.convert_to_lossy_text());
    let has_details = native_context.read_bool_argument(1);
    let Some(state_items) = native_context
        .get_engine_inspector()
        .collect_ini_states(extension_name.as_deref())
    else {
        native_context.report_warning(&format!(
            "Extension \"{}\" cannot be found",
            extension_name.unwrap_or_default()
        ));
        return Ok(PhpValue::Bool(false));
    };
    let make_value =
        |setting_value: Option<PhpString>| setting_value.map_or(PhpValue::Null, PhpValue::String);
    let mut result_array = PhpArray::create_empty();
    for ini_state in state_items {
        let setting_key =
            ArrayKey::create_from_string(PhpString::from(ini_state.setting_name.as_str()));
        if has_details {
            let mut detail_array = PhpArray::create_empty();
            detail_array.set_value(
                ArrayKey::String(PhpString::from("global_value")),
                make_value(ini_state.global_value),
            );
            detail_array.set_value(
                ArrayKey::String(PhpString::from("local_value")),
                make_value(ini_state.local_value),
            );
            detail_array.set_value(
                ArrayKey::String(PhpString::from("access")),
                PhpValue::Int(ini_state.access_level),
            );
            result_array.set_value(setting_key, PhpValue::Array(detail_array));
        } else {
            result_array.set_value(setting_key, make_value(ini_state.local_value));
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// `ini_restore(string $option): void`
pub fn run_ini_restore(native_context: &mut dyn NativeContext) -> NativeResult {
    let setting_name = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    native_context
        .get_engine_inspector()
        .restore_ini_value(&setting_name);
    Ok(PhpValue::Null)
}

/// `get_cfg_var(string $option): array|string|false`
pub fn run_get_cfg_var(native_context: &mut dyn NativeContext) -> NativeResult {
    let setting_name = native_context
        .read_string_argument(0)
        .convert_to_lossy_text();
    Ok(native_context
        .get_engine_inspector()
        .read_configured_value(&setting_name)
        .map_or(PhpValue::Bool(false), PhpValue::String))
}

/// `ini_parse_quantity(string $shorthand): int`
pub fn run_ini_parse_quantity(native_context: &mut dyn NativeContext) -> NativeResult {
    let shorthand_text = native_context.read_string_argument(0);
    let (quantity_value, error_text) =
        parse_quantity_with_error(shorthand_text.get_byte_slice(), false);
    if let Some(error_text) = error_text {
        // php-src reports it with `zend_error()`: no function prefix.
        native_context.report_diagnostic(DiagnosticLevel::Warning, error_text);
    }
    Ok(PhpValue::Int(quantity_value))
}

/// `php_ini_loaded_file(): string|false`
pub fn run_php_ini_loaded_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let (loaded_path, _) = native_context.get_engine_inspector().read_ini_file_paths();
    Ok(loaded_path.map_or(PhpValue::Bool(false), |loaded_path| {
        PhpValue::from(loaded_path.as_str())
    }))
}

/// `php_ini_scanned_files(): string|false`: the files, each followed by
/// `,\n`, the last by `\n`.
pub fn run_php_ini_scanned_files(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, scanned_path_items) = native_context.get_engine_inspector().read_ini_file_paths();
    if scanned_path_items.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let mut scanned_text = scanned_path_items.join(",\n");
    scanned_text.push('\n');
    Ok(PhpValue::from(scanned_text.as_str()))
}

/// `phpversion(?string $extension = null): string|false`
pub fn run_phpversion(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(extension_name) = native_context.read_optional_string_argument(0) else {
        return Ok(PhpValue::from("8.5.13"));
    };
    let extension_text = extension_name.convert_to_lossy_text();
    Ok(native_context
        .get_engine_inspector()
        .describe_extension(&extension_text)
        .map_or(PhpValue::Bool(false), |extension_description| {
            PhpValue::from(extension_description.extension_version.as_str())
        }))
}

/// Constants by the script's definitions, `${name}` by php.ini then the
/// environment (php-src's `zend_ini_get_constant()` and
/// `zend_ini_get_var()`).
struct ScriptLookup<'context> {
    native_context: std::cell::RefCell<&'context mut dyn NativeContext>,
}

impl IniLookup for ScriptLookup<'_> {
    fn find_constant(&self, constant_name: &[u8]) -> Option<Vec<u8>> {
        let constant_text = String::from_utf8_lossy(constant_name).into_owned();
        let mut native_context = self.native_context.borrow_mut();
        let constant_value = native_context.read_constant(&constant_text)?;
        let constant_text = native_context.convert_to_string(&constant_value).ok()?;
        Some(constant_text.get_byte_slice().to_vec())
    }

    fn find_variable(&self, variable_name: &[u8]) -> Option<Vec<u8>> {
        let variable_text = String::from_utf8_lossy(variable_name).into_owned();
        if let Some(configured_value) = self
            .native_context
            .borrow_mut()
            .get_engine_inspector()
            .read_configured_value(&variable_text)
        {
            return Some(configured_value.get_byte_slice().to_vec());
        }
        nphp_ext_api::ini_syntax::EnvironmentLookup.find_variable(variable_name)
    }
}

/// `parse_ini_string(string $ini_string, bool $process_sections = false, int $scanner_mode = INI_SCANNER_NORMAL): array|false`
pub fn run_parse_ini_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    parse_ini_into_array(native_context, source_text.get_byte_slice(), "Unknown")
}

/// `parse_ini_file(string $filename, bool $process_sections = false, int $scanner_mode = INI_SCANNER_NORMAL): array|false`
pub fn run_parse_ini_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context.read_string_argument(0);
    if file_name.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "cannot be empty",
        ));
    }
    if file_name.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    use std::os::unix::ffi::OsStrExt;
    let file_path = Path::new(std::ffi::OsStr::from_bytes(file_name.get_byte_slice()));
    let source_bytes = match native_context.get_file_access().read_file_bytes(file_path) {
        Ok(source_bytes) => source_bytes,
        Err(read_error) => {
            let reason_text = match read_error.kind() {
                std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
                std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
                _ => match read_error.raw_os_error() {
                    Some(21) => "Is a directory".to_string(),
                    _ => read_error.to_string(),
                },
            };
            native_context.report_diagnostic(
                DiagnosticLevel::Warning,
                format!(
                    "parse_ini_file({}): Failed to open stream: {reason_text}",
                    file_name.convert_to_lossy_text()
                ),
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    let file_text = file_name.convert_to_lossy_text();
    parse_ini_into_array(native_context, &source_bytes, &file_text)
}

/// The array of `parse_ini_string()` and `parse_ini_file()` (php-src's
/// `php_simple_ini_parser_cb()` and `php_ini_parser_cb_with_sections()`).
fn parse_ini_into_array(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    source_name: &str,
) -> NativeResult {
    let has_sections = native_context.read_bool_argument(1);
    let mode_number = native_context.read_int_argument(2);
    let Some(scanner_mode) = IniScannerMode::from_mode_number(mode_number) else {
        native_context
            .report_diagnostic(DiagnosticLevel::Warning, "Invalid scanner mode".to_string());
        return Ok(PhpValue::Bool(false));
    };
    let mut event_items = Vec::new();
    let parse_result = {
        let script_lookup = ScriptLookup {
            native_context: std::cell::RefCell::new(&mut *native_context),
        };
        parse_ini_source(
            source_bytes,
            scanner_mode,
            &script_lookup,
            &mut |ini_event| event_items.push(ini_event),
        )
    };
    if let Err(syntax_error) = parse_result {
        native_context.report_diagnostic(
            DiagnosticLevel::Warning,
            format!(
                "{} in {source_name} on line {}\n",
                syntax_error.error_message, syntax_error.line_number
            ),
        );
        return Ok(PhpValue::Bool(false));
    }
    let mut result_array = PhpArray::create_empty();
    let mut section_key: Option<ArrayKey> = None;
    for ini_event in event_items {
        match ini_event {
            IniEvent::Section(section_name) => {
                if has_sections {
                    let new_key = ArrayKey::create_from_string(PhpString::from(section_name));
                    result_array
                        .set_value(new_key.clone(), PhpValue::Array(PhpArray::create_empty()));
                    section_key = Some(new_key);
                }
            }
            IniEvent::Entry {
                entry_name,
                entry_value: Some(entry_value),
            } => update_target_array(&mut result_array, section_key.as_ref(), |target_array| {
                target_array.set_value(
                    ArrayKey::create_from_string(PhpString::from(entry_name)),
                    convert_ini_value(entry_value),
                );
            }),
            IniEvent::Entry { .. } => {}
            IniEvent::OffsetEntry {
                entry_name,
                entry_offset,
                entry_value,
            } => update_target_array(&mut result_array, section_key.as_ref(), |target_array| {
                let name_key = make_offset_name_key(&entry_name);
                let mut option_array = match target_array.get_value(&name_key) {
                    Some(PhpValue::Array(option_array)) => option_array.clone(),
                    _ => PhpArray::create_empty(),
                };
                target_array.set_value(name_key.clone(), PhpValue::Null);
                let option_value = convert_ini_value(entry_value);
                if entry_offset.is_empty() {
                    let _ = option_array.push_value(option_value);
                } else {
                    option_array.set_value(
                        ArrayKey::create_from_string(PhpString::from(entry_offset)),
                        option_value,
                    );
                }
                target_array.set_value(name_key, PhpValue::Array(option_array));
            }),
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// The key of `name[...]`: a decimal integer without a leading zero is
/// an integer key (php-src checks `is_numeric_string()` for `IS_LONG`).
fn make_offset_name_key(entry_name: &[u8]) -> ArrayKey {
    let name_text = String::from_utf8_lossy(entry_name);
    let trimmed_text = name_text.trim_start();
    let is_integer = !(entry_name.len() > 1 && entry_name[0] == b'0')
        && !trimmed_text.is_empty()
        && trimmed_text
            .strip_prefix(['-', '+'])
            .unwrap_or(trimmed_text)
            .trim_end()
            .bytes()
            .all(|name_byte| name_byte.is_ascii_digit());
    if is_integer && let Ok(int_key) = trimmed_text.trim_end().parse::<i64>() {
        return ArrayKey::Int(int_key);
    }
    ArrayKey::create_from_string(PhpString::from(entry_name))
}

/// Runs `update_array` on the active section's array, or the result.
fn update_target_array(
    result_array: &mut PhpArray,
    section_key: Option<&ArrayKey>,
    update_array: impl FnOnce(&mut PhpArray),
) {
    let Some(section_key) = section_key else {
        update_array(result_array);
        return;
    };
    let mut section_array = match result_array.get_value(section_key) {
        Some(PhpValue::Array(section_array)) => section_array.clone(),
        _ => PhpArray::create_empty(),
    };
    result_array.set_value(section_key.clone(), PhpValue::Null);
    update_array(&mut section_array);
    result_array.set_value(section_key.clone(), PhpValue::Array(section_array));
}

fn convert_ini_value(ini_value: IniValue) -> PhpValue {
    match ini_value {
        IniValue::Text(text_bytes) => PhpValue::String(PhpString::from(text_bytes)),
        IniValue::Int(int_value) => PhpValue::Int(int_value),
        IniValue::Float(float_value) => PhpValue::Float(float_value),
        IniValue::Bool(bool_value) => PhpValue::Bool(bool_value),
        IniValue::Null => PhpValue::Null,
    }
}
