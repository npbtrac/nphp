//! `nphp run <file.php>`: runs a PHP file, like `php file.php`.
//!
//! The file is parsed, compiled to bytecode (`nphp_compiler`) and run by
//! the VM (`nphp_vm`). Output, warnings, errors and the exit code follow
//! PHP's CLI.
//!
//! The compiler doesn't cover the whole language yet. Code that uses
//! something it can't compile stops before running, with
//! [`UNSUPPORTED_EXIT_CODE`] and a message on standard error, so the test
//! runners can tell "not supported yet" apart from "wrong output".

use std::io::Write;
use std::process::ExitCode;

use nphp_compiler::CompileError;
use nphp_syntax::{LineIndex, PhpVersion, parse_source_with_version};
use nphp_vm::error_output::format_fatal_message;
use nphp_vm::unit_check::compile_unit;
use nphp_vm::{VmSetting, run_script};

/// The exit code for a program that uses something nphp can't run yet.
/// PHP itself exits with 0 or 255, never 3.
pub const UNSUPPORTED_EXIT_CODE: u8 = 3;

/// PHP's exit code after a fatal or parse error.
const FATAL_EXIT_CODE: u8 = 255;

pub fn execute_run_command(arg_item_slice: &[String]) -> ExitCode {
    let run_option = match parse_run_option(arg_item_slice) {
        Ok(run_option) => run_option,
        Err(exit_code) => return exit_code,
    };
    let source_code = match std::fs::read(&run_option.input_path) {
        Ok(source_code) => source_code,
        Err(_) => {
            // PHP's own message for a missing script.
            eprintln!("Could not open input file: {}", run_option.input_path);
            return ExitCode::from(1);
        }
    };
    // PHP reports the main script by its full path.
    let script_path = std::fs::canonicalize(&run_option.input_path)
        .map(|full_path| full_path.display().to_string())
        .unwrap_or_else(|_| run_option.input_path.clone());
    let mut standard_output = std::io::stdout().lock();

    let parse_result = parse_source_with_version(&source_code, run_option.php_version);
    if let Some(first_error) = parse_result.error_items.first() {
        let line_number = LineIndex::new(&source_code)
            .find_line_column(first_error.source_span.start_offset)
            .0;
        // Found while parsing: a fatal error, without a stack trace.
        if first_error.is_compile_error {
            let message_text = if first_error.has_stack_trace {
                format_fatal_message(
                    &first_error.error_message,
                    &script_path,
                    line_number,
                    "#0 {main}",
                    &run_option.vm_setting,
                )
            } else {
                format!(
                    "\nFatal error: {} in {script_path} on line {line_number}\n",
                    first_error.error_message
                )
            };
            let _ =
                write!(standard_output, "{message_text}").and_then(|()| standard_output.flush());
            return ExitCode::from(FATAL_EXIT_CODE);
        }
        // PHP prints parse errors where display_errors says (standard
        // output for the CLI).
        let _ = write!(
            standard_output,
            "\nParse error: {} in {script_path} on line {line_number}\n",
            first_error.error_message
        )
        .and_then(|()| standard_output.flush());
        return ExitCode::from(FATAL_EXIT_CODE);
    }

    let compiled_script = match compile_unit(
        &parse_result.source_file,
        &source_code,
        &script_path,
        run_option.vm_setting.is_unit_round_trip,
    ) {
        Ok(compiled_script) => compiled_script,
        Err(CompileError::Fatal {
            error_message,
            line_number,
        }) => {
            let message_text = format_fatal_message(
                &error_message,
                &script_path,
                line_number,
                "#0 {main}",
                &run_option.vm_setting,
            );
            let _ = standard_output
                .write_all(message_text.as_bytes())
                .and_then(|()| standard_output.flush());
            return ExitCode::from(FATAL_EXIT_CODE);
        }
        Err(CompileError::Unsupported {
            feature_name,
            line_number,
        }) => {
            eprintln!(
                "nphp: not supported yet: {feature_name} in {script_path} on line {line_number}"
            );
            return ExitCode::from(UNSUPPORTED_EXIT_CODE);
        }
    };
    let run_outcome = run_script(
        std::sync::Arc::new(compiled_script),
        &script_path,
        &run_option.vm_setting,
        &mut standard_output,
    );
    ExitCode::from(run_outcome.exit_code)
}

/// Options for `nphp run`.
struct RunOption {
    input_path: String,
    php_version: PhpVersion,
    vm_setting: VmSetting,
}

/// Reads `[-n] [-d name=value]... [--php 8.5] [--unit-round-trip]
/// <file.php> [script arguments]`. `-d` sets INI settings the VM follows (`precision`,
/// `error_reporting`, `display_errors`, ...).
fn parse_run_option(arg_item_slice: &[String]) -> Result<RunOption, ExitCode> {
    let mut php_version = PhpVersion::LATEST_VERSION;
    let mut vm_setting = VmSetting {
        extension_items: crate::extension_list::collect_extension_items(),
        ..VmSetting::default()
    };
    let mut input_path = None;
    let mut arg_iter = arg_item_slice.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "-n" => {}
            // Run every file from a saved and loaded unit (see
            // `nphp_vm::unit_check`).
            "--unit-round-trip" => vm_setting.is_unit_round_trip = true,
            "-d" => match arg_iter.next() {
                Some(setting_text) => apply_setting_text(&mut vm_setting, setting_text),
                None => {
                    eprintln!("error: -d needs a setting, as in -d display_errors=1");
                    return Err(ExitCode::from(2));
                }
            },
            "--php" => match arg_iter
                .next()
                .and_then(|version_text| PhpVersion::parse_version_text(version_text))
            {
                Some(parsed_version) => php_version = parsed_version,
                None => {
                    crate::report_bad_version();
                    return Err(ExitCode::from(2));
                }
            },
            _ if arg_text.starts_with("-d") && arg_text.len() > 2 => {
                apply_setting_text(&mut vm_setting, &arg_text[2..])
            }
            _ if !arg_text.starts_with('-') => {
                // Like php, everything after the script belongs to the
                // script (its $argv), which nphp doesn't pass on yet.
                input_path = Some(arg_text.clone());
                break;
            }
            _ => {
                eprintln!(
                    "error: unexpected argument {arg_text:?}\n\n{}",
                    crate::USAGE_TEXT
                );
                return Err(ExitCode::from(2));
            }
        }
    }
    match input_path {
        Some(input_path) => Ok(RunOption {
            input_path,
            php_version,
            vm_setting,
        }),
        None => {
            eprintln!("{}", crate::USAGE_TEXT);
            Err(ExitCode::from(2))
        }
    }
}

fn apply_setting_text(vm_setting: &mut VmSetting, setting_text: &str) {
    let (setting_name, setting_value) = setting_text.split_once('=').unwrap_or((setting_text, "1"));
    vm_setting.apply_ini_setting(setting_name, read_ini_value_text(setting_value));
}

/// A `-d` value as PHP's INI scanner reads it: a double-quoted string
/// without its quotes, or the text before a `;` comment.
fn read_ini_value_text(value_text: &str) -> &str {
    let trimmed_value = value_text.trim();
    if let Some(quoted_rest) = trimmed_value.strip_prefix('"')
        && let Some(closing_index) = quoted_rest.find('"')
    {
        return &quoted_rest[..closing_index];
    }
    match trimmed_value.find(';') {
        Some(comment_index) => trimmed_value[..comment_index].trim_end(),
        None => trimmed_value,
    }
}

#[cfg(test)]
mod ini_value_tests {
    use super::read_ini_value_text;

    #[test]
    fn reads_ini_values_like_php() {
        assert_eq!(read_ini_value_text("UTC;"), "UTC");
        assert_eq!(
            read_ini_value_text(" Europe/Paris ; comment"),
            "Europe/Paris"
        );
        assert_eq!(read_ini_value_text("\"a;b\""), "a;b");
        assert_eq!(
            read_ini_value_text("E_ALL & ~E_DEPRECATED"),
            "E_ALL & ~E_DEPRECATED"
        );
    }
}
