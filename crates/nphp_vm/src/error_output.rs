//! PHP's error messages and the settings that control them.
//!
//! With `display_errors=1` (the CLI default), PHP prints warnings, notices
//! and fatal errors into the normal output, in plain text:
//!
//! ```text
//!
//! Warning: Undefined variable $x in /path/file.php on line 3
//! ```
//!
//! An uncaught exception or error ends the script with exit code 255:
//!
//! ```text
//!
//! Fatal error: Uncaught DivisionByZeroError: Division by zero in /path/file.php:2
//! Stack trace:
//! #0 {main}
//!   thrown in /path/file.php on line 2
//! ```

use nphp_runtime::{DiagnosticLevel, RuntimeSetting};

/// `E_*` bit values, for `error_reporting`.
pub const E_ERROR: i64 = 1;
pub const E_WARNING: i64 = 2;
pub const E_NOTICE: i64 = 8;
pub const E_DEPRECATED: i64 = 8192;
/// `E_ALL` in PHP 8.4 and later.
pub const E_ALL: i64 = 30719;

/// Where `display_errors` sends messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorDisplay {
    /// `display_errors=0`: not shown.
    Hidden,
    /// `display_errors=1`: into the normal output (the CLI default).
    StandardOutput,
    /// `display_errors=stderr`.
    StandardError,
}

/// The INI settings the VM follows, read from `-d name=value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmSetting {
    pub runtime_setting: RuntimeSetting,
    pub error_reporting: i64,
    pub error_display: ErrorDisplay,
    /// PHP 8.5's `fatal_error_backtraces` (default on): a fatal error that
    /// isn't an uncaught exception also prints "Stack trace:".
    pub fatal_error_backtraces: bool,
    /// `include_path`: where `include 'file.php'` looks for relative paths.
    /// The default is `DEFAULT_INCLUDE_PATH` of the reference PHP (the
    /// image in `docker/Dockerfile`, see `crates/nphp_ext_core/src/core.stub.php`).
    pub include_path: String,
    /// `nphp run --unit-round-trip`: every file runs from a saved and
    /// loaded unit (see `unit_check`).
    pub is_unit_round_trip: bool,
    /// The extensions to load, in order (an extension comes after the
    /// ones whose classes it uses).
    pub extension_items: Vec<&'static nphp_ext_api::ExtensionModule>,
    /// `-d` settings of the extensions, in order.
    pub extension_ini_items: Vec<(String, String)>,
    /// Every setting of the php.ini files and `-d`, in order: PHP's
    /// configuration hash, which `get_cfg_var()` reads and which sets the
    /// INI settings' startup values.
    pub configured_ini_items: Vec<(String, String)>,
    /// `php_ini_loaded_file()`: the php.ini file read at startup.
    pub loaded_ini_path: Option<String>,
    /// `php_ini_scanned_files()`: the files read from the scan folder.
    pub scanned_ini_path_items: Vec<String>,
    /// The request: its server API, `$argv`, `$_SERVER`, the query
    /// string, cookies and body.
    pub sapi_request: nphp_ext_api::sapi_request::SapiRequest,
    /// `PHP_BINARY`: the running binary's full path, so tools that start
    /// PHP again (Composer, PHPUnit, artisan) start nphp.
    pub php_binary: Option<String>,
    /// Where the request's response (status code, headers) goes.
    pub sapi_response: std::rc::Rc<std::cell::RefCell<nphp_ext_api::sapi_request::SapiResponse>>,
}

impl Default for VmSetting {
    fn default() -> Self {
        Self {
            runtime_setting: RuntimeSetting::default(),
            error_reporting: E_ALL,
            error_display: ErrorDisplay::StandardOutput,
            fatal_error_backtraces: true,
            include_path: ".:/usr/local/lib/php".to_string(),
            is_unit_round_trip: false,
            extension_items: Vec::new(),
            extension_ini_items: Vec::new(),
            configured_ini_items: Vec::new(),
            loaded_ini_path: None,
            scanned_ini_path_items: Vec::new(),
            php_binary: None,
            sapi_request: nphp_ext_api::sapi_request::SapiRequest {
                sapi_name: "cli".to_string(),
                ..Default::default()
            },
            sapi_response: Default::default(),
        }
    }
}

impl VmSetting {
    /// Applies one `-d name=value` setting; unknown names are ignored, as
    /// they are by `php` for settings of extensions that aren't loaded.
    pub fn apply_ini_setting(&mut self, setting_name: &str, setting_value: &str) {
        self.configured_ini_items
            .push((setting_name.trim().to_string(), setting_value.to_string()));
        self.apply_followed_setting(setting_name, setting_value);
    }

    /// Follows a setting the engine reads while it runs; others are kept
    /// for the extensions.
    pub fn apply_followed_setting(&mut self, setting_name: &str, setting_value: &str) {
        let trimmed_value = setting_value.trim();
        match setting_name.trim() {
            "precision" => {
                if let Ok(precision) = trimmed_value.parse() {
                    self.runtime_setting.precision = precision;
                }
            }
            "serialize_precision" => {
                if let Ok(precision) = trimmed_value.parse() {
                    self.runtime_setting.serialize_precision = precision;
                }
            }
            "error_reporting" => {
                if let Ok(reporting_level) = trimmed_value.parse() {
                    self.error_reporting = reporting_level;
                } else if let Some(reporting_level) = evaluate_ini_expression(trimmed_value) {
                    self.error_reporting = reporting_level;
                }
            }
            "display_errors" => {
                self.error_display = if trimmed_value.eq_ignore_ascii_case("stderr") {
                    ErrorDisplay::StandardError
                } else if read_ini_bool(trimmed_value) {
                    ErrorDisplay::StandardOutput
                } else {
                    ErrorDisplay::Hidden
                };
            }
            "fatal_error_backtraces" => self.fatal_error_backtraces = read_ini_bool(trimmed_value),
            "include_path" => self.include_path = trimmed_value.to_string(),
            // An extension's setting, applied when the extension loads.
            other_name => self
                .extension_ini_items
                .push((other_name.to_string(), trimmed_value.to_string())),
        }
    }

    /// `html_errors` at startup: the last configured value, else PHP's
    /// default (on; the CLI turns it off).
    pub fn is_html_errors(&self) -> bool {
        self.configured_ini_items
            .iter()
            .rev()
            .find(|(setting_name, _)| setting_name == "html_errors")
            .is_none_or(|(_, setting_value)| read_ini_bool(setting_value.trim()))
    }

    /// Whether a diagnostic of this level is reported at all.
    pub fn is_level_reported(&self, diagnostic_level: DiagnosticLevel) -> bool {
        self.error_reporting & get_level_bit(diagnostic_level) != 0
    }
}

/// The `E_*` bit of a diagnostic level.
pub fn get_level_bit(diagnostic_level: DiagnosticLevel) -> i64 {
    match diagnostic_level {
        DiagnosticLevel::Warning => E_WARNING,
        DiagnosticLevel::Notice => E_NOTICE,
        DiagnosticLevel::Deprecated => E_DEPRECATED,
        DiagnosticLevel::UserDeprecated => 16384,
    }
}

/// One displayed error: "Warning: message in /path on line 3", and the
/// stack trace a fatal error shows after it.
#[derive(Debug, Clone, Copy)]
pub struct ErrorReport<'report> {
    pub level_label: &'report str,
    pub error_message: &'report str,
    pub script_path: &'report str,
    pub line_number: u32,
    pub trace_text: Option<&'report str>,
}

impl ErrorReport<'_> {
    /// The text `display_errors` shows: plain, or with `html_errors` the
    /// HTML of php-src's `php_error_cb()`, which escapes the message of
    /// fatal and parse errors only.
    pub fn format_report_text(&self, is_html: bool) -> String {
        let ErrorReport {
            level_label,
            error_message,
            script_path,
            line_number,
            trace_text,
        } = *self;
        let mut report_text = if is_html {
            let shown_message = if matches!(level_label, "Fatal error" | "Parse error") {
                escape_error_html(error_message)
            } else {
                error_message.to_string()
            };
            format!(
                "<br />\n<b>{level_label}</b>:  {shown_message} in <b>{script_path}</b> on line <b>{line_number}</b><br />\n"
            )
        } else {
            format!("\n{level_label}: {error_message} in {script_path} on line {line_number}\n")
        };
        if let Some(trace_text) = trace_text {
            report_text.push_str("Stack trace:\n");
            report_text.push_str(trace_text);
            report_text.push('\n');
        }
        report_text
    }
}

/// php-src's `escape_html()` for error messages: `&`, `<`, `>` and `"`
/// (`ENT_COMPAT`), with invalid UTF-8 already replaced by U+FFFD.
pub fn escape_error_html(message_text: &str) -> String {
    let mut escaped_text = String::with_capacity(message_text.len());
    for message_char in message_text.chars() {
        match message_char {
            '&' => escaped_text.push_str("&amp;"),
            '<' => escaped_text.push_str("&lt;"),
            '>' => escaped_text.push_str("&gt;"),
            '"' => escaped_text.push_str("&quot;"),
            other_char => escaped_text.push(other_char),
        }
    }
    escaped_text
}

/// An uncaught exception's text ("\nFatal error: Uncaught ...\n  thrown
/// in /path on line 3\n") as HTML.
pub fn convert_uncaught_to_html(uncaught_text: &str) -> Option<String> {
    let body_text = uncaught_text.strip_prefix("\nFatal error: ")?;
    let body_text = body_text.strip_suffix('\n')?;
    let thrown_index = body_text.rfind("\n  thrown in ")?;
    let location_text = &body_text[thrown_index + "\n  thrown in ".len()..];
    let line_index = location_text.rfind(" on line ")?;
    let line_number = location_text[line_index + " on line ".len()..]
        .parse()
        .ok()?;
    Some(
        ErrorReport {
            level_label: "Fatal error",
            error_message: &body_text[..thrown_index + "\n  thrown".len()],
            script_path: &location_text[..line_index],
            line_number,
            trace_text: None,
        }
        .format_report_text(true),
    )
}

/// "\nWarning: message in /path on line 3\n"
pub fn format_diagnostic_message(
    diagnostic_level: DiagnosticLevel,
    diagnostic_message: &str,
    script_path: &str,
    line_number: u32,
) -> String {
    format!(
        "\n{}: {diagnostic_message} in {script_path} on line {line_number}\n",
        diagnostic_level.get_level_label()
    )
}

/// The message for an uncaught exception or error; `trace_text` is the
/// stack trace, from `#0` to `#n {main}`.
pub fn format_uncaught_message(
    class_name: &str,
    error_message: &str,
    script_path: &str,
    line_number: u32,
    trace_text: &str,
) -> String {
    format!(
        "\nFatal error: Uncaught {class_name}: {error_message} in {script_path}:{line_number}\nStack trace:\n{trace_text}\n  thrown in {script_path} on line {line_number}\n"
    )
}

/// The message for a fatal error that isn't an exception (a compile
/// error such as "'break' not in the 'loop' or 'switch' context").
/// `trace_text` is the stack trace (`#0 {main}` outside functions), shown
/// when `fatal_error_backtraces` is on.
pub fn format_fatal_message(
    error_message: &str,
    script_path: &str,
    line_number: u32,
    trace_text: &str,
    vm_setting: &VmSetting,
) -> String {
    ErrorReport {
        level_label: "Fatal error",
        error_message,
        script_path,
        line_number,
        trace_text: vm_setting.fatal_error_backtraces.then_some(trace_text),
    }
    .format_report_text(vm_setting.is_html_errors())
}

fn read_ini_bool(setting_value: &str) -> bool {
    matches!(
        setting_value.to_ascii_lowercase().as_str(),
        "1" | "on" | "true" | "yes" | "stdout"
    )
}

/// The `E_*` constants an INI expression can name.
const ERROR_LEVEL_NAME_ITEMS: &[(&str, i64)] = &[
    ("E_ERROR", 1),
    ("E_WARNING", 2),
    ("E_PARSE", 4),
    ("E_NOTICE", 8),
    ("E_CORE_ERROR", 16),
    ("E_CORE_WARNING", 32),
    ("E_COMPILE_ERROR", 64),
    ("E_COMPILE_WARNING", 128),
    ("E_USER_ERROR", 256),
    ("E_USER_WARNING", 512),
    ("E_USER_NOTICE", 1024),
    ("E_RECOVERABLE_ERROR", 4096),
    ("E_DEPRECATED", 8192),
    ("E_USER_DEPRECATED", 16384),
    ("E_ALL", E_ALL),
];

/// An INI value written as an expression, as PHP's INI parser evaluates
/// it: numbers and `E_*` constants joined by `|`, `&` and `^` (left to
/// right, one precedence), with `~`, `!` and parentheses
/// (`E_ALL & ~E_DEPRECATED`). `None` when it isn't one.
fn evaluate_ini_expression(expression_text: &str) -> Option<i64> {
    let mut expression_parser = IniExpressionParser {
        expression_bytes: expression_text.as_bytes(),
        byte_offset: 0,
        nesting_depth: 0,
    };
    let expression_value = expression_parser.parse_binary_expression()?;
    expression_parser.skip_blank_bytes();
    (expression_parser.byte_offset == expression_parser.expression_bytes.len())
        .then_some(expression_value)
}

/// The state of [`evaluate_ini_expression`].
struct IniExpressionParser<'text> {
    expression_bytes: &'text [u8],
    byte_offset: usize,
    nesting_depth: u32,
}

impl IniExpressionParser<'_> {
    const MAX_NESTING_DEPTH: u32 = 64;

    fn skip_blank_bytes(&mut self) {
        while self
            .expression_bytes
            .get(self.byte_offset)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.byte_offset += 1;
        }
    }

    fn parse_binary_expression(&mut self) -> Option<i64> {
        let mut left_value = self.parse_unary_expression()?;
        loop {
            self.skip_blank_bytes();
            let operator_byte = match self.expression_bytes.get(self.byte_offset) {
                Some(operator_byte @ (b'|' | b'&' | b'^')) => *operator_byte,
                _ => return Some(left_value),
            };
            self.byte_offset += 1;
            let right_value = self.parse_unary_expression()?;
            left_value = match operator_byte {
                b'|' => left_value | right_value,
                b'&' => left_value & right_value,
                _ => left_value ^ right_value,
            };
        }
    }

    fn parse_unary_expression(&mut self) -> Option<i64> {
        self.skip_blank_bytes();
        let first_byte = *self.expression_bytes.get(self.byte_offset)?;
        match first_byte {
            b'~' | b'!' | b'(' => {
                if self.nesting_depth >= Self::MAX_NESTING_DEPTH {
                    return None;
                }
                self.nesting_depth += 1;
                self.byte_offset += 1;
                let inner_value = if first_byte == b'(' {
                    let inner_value = self.parse_binary_expression()?;
                    self.skip_blank_bytes();
                    if self.expression_bytes.get(self.byte_offset) != Some(&b')') {
                        return None;
                    }
                    self.byte_offset += 1;
                    inner_value
                } else {
                    let operand_value = self.parse_unary_expression()?;
                    if first_byte == b'~' {
                        !operand_value
                    } else {
                        i64::from(operand_value == 0)
                    }
                };
                self.nesting_depth -= 1;
                Some(inner_value)
            }
            _ => {
                let word_start = self.byte_offset;
                while self
                    .expression_bytes
                    .get(self.byte_offset)
                    .is_some_and(|word_byte| {
                        word_byte.is_ascii_alphanumeric()
                            || *word_byte == b'_'
                            || *word_byte == b'-'
                    })
                {
                    self.byte_offset += 1;
                }
                let word_text =
                    std::str::from_utf8(&self.expression_bytes[word_start..self.byte_offset])
                        .ok()?;
                if let Ok(number_value) = word_text.parse::<i64>() {
                    return Some(number_value);
                }
                ERROR_LEVEL_NAME_ITEMS
                    .iter()
                    .find(|(level_name, _)| *level_name == word_text)
                    .map(|(_, level_value)| *level_value)
            }
        }
    }
}

#[cfg(test)]
mod ini_expression_tests {
    use super::evaluate_ini_expression;

    #[test]
    fn evaluates_error_reporting_expressions() {
        assert_eq!(evaluate_ini_expression("E_ALL&~E_DEPRECATED"), Some(22527));
        assert_eq!(
            evaluate_ini_expression("E_ALL & ~E_DEPRECATED"),
            Some(22527)
        );
        assert_eq!(evaluate_ini_expression("E_ERROR | E_WARNING"), Some(3));
        assert_eq!(evaluate_ini_expression("(E_ALL ^ E_NOTICE)"), Some(30711));
        assert_eq!(evaluate_ini_expression("E_BOGUS"), None);
        assert_eq!(evaluate_ini_expression("E_ALL &"), None);
    }
}
