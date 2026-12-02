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
        }
    }
}

impl VmSetting {
    /// Applies one `-d name=value` setting; unknown names are ignored, as
    /// they are by `php` for settings of extensions that aren't loaded.
    pub fn apply_ini_setting(&mut self, setting_name: &str, setting_value: &str) {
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
                } else if trimmed_value.eq_ignore_ascii_case("E_ALL") {
                    self.error_reporting = E_ALL;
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
    let mut message_text =
        format!("\nFatal error: {error_message} in {script_path} on line {line_number}\n");
    if vm_setting.fatal_error_backtraces {
        message_text.push_str("Stack trace:\n");
        message_text.push_str(trace_text);
        message_text.push('\n');
    }
    message_text
}

fn read_ini_bool(setting_value: &str) -> bool {
    matches!(
        setting_value.to_ascii_lowercase().as_str(),
        "1" | "on" | "true" | "yes" | "stdout"
    )
}
