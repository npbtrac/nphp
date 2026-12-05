//! Compiling a script for a run: parsing and compiling it to bytecode,
//! with parse and compile errors shown as PHP shows them. The command line
//! and every server front end use it.
//!
//! The compiler doesn't cover the whole language yet. Code that uses
//! something it can't compile stops before running, with
//! [`UNSUPPORTED_EXIT_CODE`] and a message on standard error, so the test
//! runners can tell "not supported yet" apart from "wrong output".

use std::io::Write;
use std::process::ExitCode;

use nphp_compiler::CompileError;
use nphp_syntax::{LineIndex, PhpVersion, parse_source_with_version};
use nphp_vm::VmSetting;
use nphp_vm::error_output::format_fatal_message;
use nphp_vm::unit_check::compile_unit;

/// The exit code for a program that uses something nphp can't run yet.
/// PHP itself exits with 0 or 255, never 3.
pub const UNSUPPORTED_EXIT_CODE: u8 = 3;

/// PHP's exit code after a fatal or parse error.
pub const FATAL_EXIT_CODE: u8 = 255;

/// The code to run and the names PHP gives it.
pub struct ScriptSource {
    pub source_code: Vec<u8>,
    /// The path in messages, `__FILE__` and `include_once`: the script's
    /// full path, or `Command line code` for `-r`.
    pub script_path: String,
    /// Whether a `#!` first line is skipped (the main script, as PHP's
    /// `CG(skip_shebang)`).
    pub skip_shebang: bool,
}

/// Why compiling stopped: the exit code, after the message was shown.
pub enum PrepareFailure {
    Stopped(ExitCode),
}

/// Parses and compiles a script; a parse or compile error is shown on
/// standard output as PHP shows it.
pub fn prepare_script(
    script_source: &ScriptSource,
    php_version: PhpVersion,
    vm_setting: &VmSetting,
    message_path: &str,
    standard_output: &mut dyn Write,
) -> Result<nphp_compiler::bytecode::CompiledScript, PrepareFailure> {
    let source_code = &script_source.source_code;
    let mut parse_result = parse_source_with_version(source_code, php_version);
    if let Some(first_error) = parse_result.error_items.first() {
        let line_number = LineIndex::new(source_code)
            .find_line_column(first_error.source_span.start_offset)
            .0;
        // Found while parsing: a fatal error, without a stack trace.
        if first_error.is_compile_error {
            let message_text = if first_error.has_stack_trace {
                format_fatal_message(
                    &first_error.error_message,
                    message_path,
                    line_number,
                    "#0 {main}",
                    vm_setting,
                )
            } else {
                nphp_vm::error_output::ErrorReport {
                    level_label: "Fatal error",
                    error_message: &first_error.error_message,
                    script_path: message_path,
                    line_number,
                    trace_text: None,
                }
                .format_report_text(vm_setting.is_html_errors())
            };
            write_error_text(vm_setting, standard_output, &message_text);
            return Err(PrepareFailure::Stopped(ExitCode::from(FATAL_EXIT_CODE)));
        }
        // PHP prints parse errors where display_errors says (standard
        // output for the CLI).
        let message_text = nphp_vm::error_output::ErrorReport {
            level_label: "Parse error",
            error_message: &first_error.error_message,
            script_path: message_path,
            line_number,
            trace_text: None,
        }
        .format_report_text(vm_setting.is_html_errors());
        write_error_text(vm_setting, standard_output, &message_text);
        return Err(PrepareFailure::Stopped(ExitCode::from(FATAL_EXIT_CODE)));
    }
    if script_source.skip_shebang && source_code.starts_with(b"#!") {
        parse_result.source_file.skip_shebang_line();
    }
    match compile_unit(
        &parse_result.source_file,
        source_code,
        &script_source.script_path,
        vm_setting.is_unit_round_trip,
    ) {
        Ok(compiled_script) => Ok(compiled_script),
        Err(CompileError::Fatal {
            error_message,
            line_number,
        }) => {
            let message_text = format_fatal_message(
                &error_message,
                message_path,
                line_number,
                "#0 {main}",
                vm_setting,
            );
            write_error_text(vm_setting, standard_output, &message_text);
            Err(PrepareFailure::Stopped(ExitCode::from(FATAL_EXIT_CODE)))
        }
        Err(CompileError::Unsupported {
            feature_name,
            line_number,
        }) => {
            eprintln!(
                "nphp: not supported yet: {feature_name} in {} on line {line_number}",
                script_source.script_path
            );
            Err(PrepareFailure::Stopped(ExitCode::from(
                UNSUPPORTED_EXIT_CODE,
            )))
        }
    }
}

/// Shows an error message where `display_errors` says.
fn write_error_text(vm_setting: &VmSetting, standard_output: &mut dyn Write, message_text: &str) {
    match vm_setting.error_display {
        nphp_vm::error_output::ErrorDisplay::Hidden => {}
        nphp_vm::error_output::ErrorDisplay::StandardOutput => {
            let _ = standard_output
                .write_all(message_text.as_bytes())
                .and_then(|()| standard_output.flush());
        }
        nphp_vm::error_output::ErrorDisplay::StandardError => {
            let _ = std::io::stderr().write_all(message_text.as_bytes());
        }
    }
}
