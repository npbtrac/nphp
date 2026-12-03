//! `phpinfo()` in the text form the command line prints (php-src's
//! `ext/standard/info.c` with `phpinfo_as_text`), which `nphp -i` shows.

use nphp_ext_api::sapi_request::SapiState;
use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeResult, PhpString, PhpValue};

const INFO_GENERAL: i64 = 1;
const INFO_CONFIGURATION: i64 = 4;
const INFO_MODULES: i64 = 8;
const INFO_ENVIRONMENT: i64 = 16;
const INFO_VARIABLES: i64 = 32;
const INFO_LICENSE: i64 = 64;

/// The settings shown as `On` or `Off` (php-src's boolean displayer).
const BOOL_SETTING_ITEMS: &[&str] = &[
    "allow_url_fopen",
    "allow_url_include",
    "assert.active",
    "assert.bail",
    "assert.exception",
    "assert.warning",
    "auto_detect_line_endings",
    "auto_globals_jit",
    "display_startup_errors",
    "enable_dl",
    "enable_post_data_reading",
    "expose_php",
    "fatal_error_backtraces",
    "file_uploads",
    "html_errors",
    "ignore_repeated_errors",
    "ignore_repeated_source",
    "ignore_user_abort",
    "implicit_flush",
    "log_errors",
    "mail.add_x_header",
    "mail.mixed_lf_and_crlf",
    "mbstring.encoding_translation",
    "mbstring.strict_detection",
    "pcre.jit",
    "register_argc_argv",
    "report_memleaks",
    "report_zend_debug",
    "short_open_tag",
    "xmlrpc_errors",
    "zend.detect_unicode",
    "zend.enable_gc",
    "zend.exception_ignore_args",
    "zend.multibyte",
    "zend.signal_check",
];

/// What each module shows above its settings.
fn find_module_info_items(module_name: &str) -> &'static [(&'static str, &'static str)] {
    match module_name {
        "ctype" => &[("ctype functions", "enabled")],
        "date" => &[
            ("date/time support", "enabled"),
            ("Timezone Database", "internal"),
        ],
        "filter" => &[("Input Validation and Filtering", "enabled")],
        "hash" => &[("hash support", "enabled")],
        "iconv" => &[("iconv support", "enabled")],
        "json" => &[("json support", "enabled")],
        "mbstring" => &[
            ("Multibyte Support", "enabled"),
            ("Multibyte string engine", "libmbfl"),
            ("HTTP input encoding translation", "disabled"),
        ],
        "pcre" => &[(
            "PCRE (Perl Compatible Regular Expressions) Support",
            "enabled",
        )],
        "random" => &[("Version", "8.5.13")],
        "Reflection" => &[("Reflection", "enabled")],
        "SPL" => &[("SPL support", "enabled")],
        "standard" => &[("Dynamic Library Support", "disabled")],
        "tokenizer" => &[("Tokenizer Support", "enabled")],
        "uri" => &[("URI support", "active")],
        _ => &[],
    }
}

/// `phpinfo(int $flags = INFO_ALL): true`
pub fn run_phpinfo(native_context: &mut dyn NativeContext) -> NativeResult {
    let info_flags = native_context.read_int_argument(0);
    let mut info_text = String::from("phpinfo()\n");
    if info_flags & INFO_GENERAL != 0 {
        write_general_section(native_context, &mut info_text);
    }
    if info_flags & INFO_CONFIGURATION != 0 {
        info_text.push_str("Configuration\n\nCore\n\nPHP Version => 8.5.13\n\n");
        write_directive_table(native_context, Some("core"), &mut info_text);
    }
    if info_flags & INFO_MODULES != 0 {
        let mut module_name_items = native_context
            .get_engine_inspector()
            .collect_extension_names();
        module_name_items.sort_by_key(|module_name| module_name.to_ascii_lowercase());
        for module_name in module_name_items
            .iter()
            .filter(|module_name| *module_name != "Core")
        {
            info_text.push_str(module_name);
            info_text.push_str("\n\n");
            let info_items = find_module_info_items(module_name);
            for (info_label, info_value) in info_items {
                info_text.push_str(&format!("{info_label} => {info_value}\n"));
            }
            if module_name == "date" {
                let timezone_value = native_context
                    .read_ini_value("date.timezone")
                    .map(|timezone_value| timezone_value.convert_to_lossy_text())
                    .filter(|timezone_value| !timezone_value.is_empty())
                    .unwrap_or_else(|| "UTC".to_string());
                info_text.push_str(&format!("Default timezone => {timezone_value}\n"));
            }
            if module_name == "standard" {
                let sendmail_path = native_context
                    .read_ini_value("sendmail_path")
                    .map(|sendmail_path| sendmail_path.convert_to_lossy_text())
                    .unwrap_or_default();
                info_text.push_str(&format!("Path to sendmail => {sendmail_path}\n"));
            }
            if !info_items.is_empty() {
                info_text.push('\n');
            }
            write_directive_table(
                native_context,
                Some(&module_name.to_ascii_lowercase()),
                &mut info_text,
            );
        }
        info_text.push_str("Additional Modules\n\nModule Name\n\n");
    }
    if info_flags & INFO_ENVIRONMENT != 0 {
        info_text.push_str("Environment\n\nVariable => Value\n");
        for (variable_name, variable_value) in std::env::vars_os() {
            info_text.push_str(&format!(
                "{} => {}\n",
                variable_name.to_string_lossy(),
                variable_value.to_string_lossy()
            ));
        }
        info_text.push('\n');
    }
    if info_flags & INFO_VARIABLES != 0 {
        info_text.push_str("PHP Variables\n\nVariable => Value\n");
        let sapi_state = native_context
            .get_extension_state()
            .get_state::<SapiState>()
            .clone();
        for (variable_name, variable_value) in &sapi_state.sapi_request.server_variable_items {
            info_text.push_str(&format!(
                "$_SERVER['{}'] => {}\n",
                String::from_utf8_lossy(variable_name),
                String::from_utf8_lossy(variable_value)
            ));
        }
        for (variable_name, variable_value) in std::env::vars_os() {
            info_text.push_str(&format!(
                "$_ENV['{}'] => {}\n",
                variable_name.to_string_lossy(),
                variable_value.to_string_lossy()
            ));
        }
        info_text.push('\n');
    }
    if info_flags & INFO_LICENSE != 0 {
        info_text.push_str(LICENSE_TEXT);
    }
    native_context.write_output(info_text.as_bytes());
    Ok(PhpValue::Bool(true))
}

fn write_general_section(native_context: &mut dyn NativeContext, info_text: &mut String) {
    let (loaded_path, scanned_path_items) =
        native_context.get_engine_inspector().read_ini_file_paths();
    let system_text = read_system_text();
    info_text.push_str(&format!(
        "PHP Version => 8.5.13\n\n\
         System => {system_text}\n\
         Build Date => Nov 24 2026 04:20:21\n\
         Build System => nphp {}\n\
         Server API => Command Line Interface\n\
         Virtual Directory Support => disabled\n\
         Configuration File (php.ini) Path => /usr/local/etc/php\n\
         Loaded Configuration File => {}\n\
         Scan this dir for additional .ini files => {}\n\
         Additional .ini files parsed => {}\n\
         PHP API => 20250925\n\
         PHP Extension => 20250925\n\
         Zend Extension => 420250925\n\
         Zend Extension Build => API420250925,NTS\n\
         PHP Extension Build => API20250925,NTS\n\
         PHP Integer Size => 64 bits\n\
         Debug Build => no\n\
         Thread Safety => disabled\n\
         Zend Signal Handling => disabled\n\
         Zend Memory Manager => disabled\n\
         Zend Multibyte Support => provided by mbstring\n\
         Zend Max Execution Timers => disabled\n\
         IPv6 Support => enabled\n\
         DTrace Support => disabled\n\n\
         Registered PHP Streams => php, file, data\n\
         Registered Stream Socket Transports => \n\
         Registered Stream Filters => string.rot13, string.toupper, string.tolower, convert.*, consumed, dechunk\n\n\
         This program makes use of the Zend Scripting Language Engine:\n\
         Zend Engine v4.5.13, Copyright (c) Zend Technologies\n\n\n \
         _______________________________________________________________________\n\n\n",
        env!("CARGO_PKG_VERSION"),
        loaded_path.unwrap_or_else(|| "(none)".to_string()),
        if scanned_path_items.is_empty() {
            "(none)".to_string()
        } else {
            "/usr/local/etc/php/conf.d".to_string()
        },
        if scanned_path_items.is_empty() {
            "(none)".to_string()
        } else {
            scanned_path_items.join(",\n")
        },
    ));
}

/// `uname -a`, as php-src's `php_get_uname('a')`.
fn read_system_text() -> String {
    // SAFETY: uname fills the zeroed struct.
    let mut uname_data: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut uname_data) } != 0 {
        return "Linux".to_string();
    }
    let read_field = |field_chars: &[libc::c_char]| {
        let field_bytes: Vec<u8> = field_chars
            .iter()
            .take_while(|field_char| **field_char != 0)
            .map(|field_char| *field_char as u8)
            .collect();
        String::from_utf8_lossy(&field_bytes).into_owned()
    };
    format!(
        "{} {} {} {} {}",
        read_field(&uname_data.sysname),
        read_field(&uname_data.nodename),
        read_field(&uname_data.release),
        read_field(&uname_data.version),
        read_field(&uname_data.machine)
    )
}

/// The `Directive => Local Value => Master Value` table of a module's
/// settings (nothing when it has none). For `core`, only the engine's
/// own settings.
fn write_directive_table(
    native_context: &mut dyn NativeContext,
    module_name: Option<&str>,
    info_text: &mut String,
) {
    let inspector = native_context.get_engine_inspector();
    let Some(mut state_items) = inspector.collect_ini_states(module_name) else {
        return;
    };
    if module_name == Some("core") {
        let mut other_name_items = std::collections::HashSet::new();
        for extension_name in inspector.collect_extension_names() {
            let lower_name = extension_name.to_ascii_lowercase();
            if lower_name == "core" {
                continue;
            }
            if let Some(other_items) = inspector.collect_ini_states(Some(&lower_name)) {
                other_name_items.extend(
                    other_items
                        .into_iter()
                        .map(|ini_state| ini_state.setting_name),
                );
            }
        }
        state_items.retain(|ini_state| !other_name_items.contains(&ini_state.setting_name));
    }
    if state_items.is_empty() {
        return;
    }
    info_text.push_str("Directive => Local Value => Master Value\n");
    for ini_state in state_items {
        info_text.push_str(&format!(
            "{} => {} => {}\n",
            ini_state.setting_name,
            format_setting_value(&ini_state.setting_name, ini_state.local_value.as_ref()),
            format_setting_value(&ini_state.setting_name, ini_state.global_value.as_ref())
        ));
    }
    info_text.push('\n');
}

/// A setting's value as php-src's displayers show it in text.
fn format_setting_value(setting_name: &str, setting_value: Option<&PhpString>) -> String {
    let value_text = setting_value
        .map(|setting_value| setting_value.convert_to_lossy_text())
        .unwrap_or_default();
    if BOOL_SETTING_ITEMS.contains(&setting_name) {
        let is_on = matches!(
            value_text.to_ascii_lowercase().as_str(),
            "on" | "yes" | "true"
        ) || value_text
            .trim()
            .parse::<i64>()
            .is_ok_and(|int_value| int_value != 0);
        return if is_on { "On" } else { "Off" }.to_string();
    }
    if setting_name == "display_errors" {
        let lower_value = value_text.to_ascii_lowercase();
        return match lower_value.as_str() {
            "stderr" => "STDERR".to_string(),
            "stdout" | "on" | "yes" | "true" => "STDOUT".to_string(),
            _ if lower_value
                .trim()
                .parse::<i64>()
                .is_ok_and(|int_value| int_value != 0) =>
            {
                "STDOUT".to_string()
            }
            _ => "Off".to_string(),
        };
    }
    if setting_name.starts_with("highlight.") && !value_text.is_empty() {
        return format!("<span style=\"color: {value_text}\">{value_text}</span>");
    }
    if value_text.is_empty() {
        return "no value".to_string();
    }
    value_text
}

const LICENSE_TEXT: &str = "PHP License
This program is free software; you can redistribute it and/or modify
it under the terms of the PHP License as published by the PHP Group
and included in the distribution in the file:  LICENSE

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.

If you did not receive a copy of the PHP license, or have any
questions about PHP licensing, please contact license@php.net.
";
