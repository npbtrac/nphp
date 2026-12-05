//! What `phpinfo()` shows for one module (php-src's `MINFO` functions in
//! the text form of the command line), shared by `phpinfo()` and
//! `ReflectionExtension::info()`.

use crate::{NativeContext, PhpString};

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
    "zlib.output_compression",
];

/// What each module shows above its settings.
pub fn find_module_info_items(module_name: &str) -> &'static [(&'static str, &'static str)] {
    match module_name {
        "ctype" => &[("ctype functions", "enabled")],
        "date" => &[
            ("date/time support", "enabled"),
            ("Timezone Database", "internal"),
        ],
        "fileinfo" => &[("fileinfo support", "enabled"), ("libmagic", "546")],
        "filter" => &[("Input Validation and Filtering", "enabled")],
        "ftp" => &[("FTP support", "enabled"), ("FTPS support", "enabled")],
        "hash" => &[("hash support", "enabled")],
        "iconv" => &[("iconv support", "enabled")],
        "json" => &[("json support", "enabled")],
        "mbstring" => &[
            ("Multibyte Support", "enabled"),
            ("Multibyte string engine", "libmbfl"),
            ("HTTP input encoding translation", "disabled"),
        ],
        // The bundled OpenSSL (nphp_openssl_sys), and the configuration
        // file its OPENSSLDIR gives when OPENSSL_CONF isn't set.
        // The client of pdo_mysql and mysqli, mysqlnd, is nphp's Rust port
        // of it.
        "mysqlnd" => &[
            ("mysqlnd", "enabled"),
            ("Version", "mysqlnd 8.5.13"),
            (
                "Loaded plugins",
                "mysqlnd,auth_plugin_mysql_native_password,auth_plugin_caching_sha2_password,auth_plugin_sha256_password",
            ),
            ("API Extensions", "mysqli,pdo_mysql"),
        ],
        "mysqli" => &[
            ("MysqlI Support", "enabled"),
            ("Client API library version", "mysqlnd 8.5.13"),
            ("Active Persistent Links", "0"),
            ("Inactive Persistent Links", "0"),
            ("Active Links", "0"),
        ],
        "pdo_mysql" => &[
            ("PDO Driver for MySQL", "enabled"),
            ("Client API version", "mysqlnd 8.5.13"),
        ],
        // The bundled libpq (nphp_libpq_sys).
        "pdo_pgsql" => &[
            ("PDO Driver for PostgreSQL", "enabled"),
            ("PostgreSQL(libpq) Version", "18.6"),
        ],
        "openssl" => &[
            ("OpenSSL support", "enabled"),
            ("OpenSSL Library Version", "OpenSSL 3.5.10 1 Dec 2026"),
            ("OpenSSL Header Version", "OpenSSL 3.5.10 1 Dec 2026"),
            ("Openssl default config", "/usr/lib/ssl/openssl.cnf"),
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
        // The bundled libxslt and libexslt (nphp_libxslt_sys), built
        // against the bundled libxml2.
        "xsl" => &[
            ("XSL", "enabled"),
            ("libxslt Version", "1.1.45"),
            ("libxslt compiled against libxml Version", "2.13.9"),
            ("EXSLT", "enabled"),
            ("libexslt Version", "0.8.25"),
        ],
        _ => &[],
    }
}

/// A module's section: its name, what it shows above its settings, and
/// its settings' table.
pub fn write_module_info(
    native_context: &mut dyn NativeContext,
    module_name: &str,
    info_text: &mut String,
) {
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
        info_text,
    );
}

/// The `Directive => Local Value => Master Value` table of a module's
/// settings (nothing when it has none). For `core`, only the engine's
/// own settings.
pub fn write_directive_table(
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
