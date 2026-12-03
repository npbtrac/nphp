//! Running PHP code: a file (`nphp file.php`, `nphp run file.php`), code
//! from `-r`, or a script read from standard input, and linting (`-l`).
//!
//! The code is parsed, compiled to bytecode (`nphp_compiler`) and run by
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
use nphp_syntax::syntax_tree::{SourceFile, StmtKind};
use nphp_syntax::{LineIndex, PhpVersion, parse_source_with_version};
use nphp_vm::error_output::format_fatal_message;
use nphp_vm::unit_check::compile_unit;
use nphp_vm::{VmSetting, run_script};

use crate::ini_loading::IniSource;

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
                format!(
                    "\nFatal error: {} in {message_path} on line {line_number}\n",
                    first_error.error_message
                )
            };
            write_error_text(vm_setting, standard_output, &message_text);
            return Err(PrepareFailure::Stopped(ExitCode::from(FATAL_EXIT_CODE)));
        }
        // PHP prints parse errors where display_errors says (standard
        // output for the CLI).
        let message_text = format!(
            "\nParse error: {} in {message_path} on line {line_number}\n",
            first_error.error_message
        );
        write_error_text(vm_setting, standard_output, &message_text);
        return Err(PrepareFailure::Stopped(ExitCode::from(FATAL_EXIT_CODE)));
    }
    if script_source.skip_shebang && source_code.starts_with(b"#!") {
        skip_shebang_line(&mut parse_result.source_file);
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

/// PHP skips a `#!` first line of the main script: the text before
/// `<?php` loses that line (the line numbers stay those of the file).
fn skip_shebang_line(source_file: &mut SourceFile) {
    let Some(first_stmt) = source_file.stmt_items.first_mut() else {
        return;
    };
    if first_stmt.source_span.start_offset != 0 {
        return;
    }
    let StmtKind::InlineHtml(html_text) = &mut first_stmt.stmt_kind else {
        return;
    };
    let line_end = html_text
        .0
        .iter()
        .position(|html_byte| *html_byte == b'\n')
        .map_or(html_text.0.len(), |newline_index| newline_index + 1);
    html_text.0.drain(..line_end);
    if html_text.0.is_empty() {
        source_file.stmt_items.remove(0);
    }
}

/// Compiles and runs a script; returns PHP's exit code.
pub fn execute_script_source(
    script_source: &ScriptSource,
    php_version: PhpVersion,
    vm_setting: &VmSetting,
) -> ExitCode {
    let compiled_script = match prepare_script(
        script_source,
        php_version,
        vm_setting,
        &script_source.script_path,
        &mut std::io::stdout().lock(),
    ) {
        Ok(compiled_script) => compiled_script,
        Err(PrepareFailure::Stopped(exit_code)) => return exit_code,
    };
    let mut standard_output = std::io::stdout().lock();
    let run_outcome = run_script(
        std::sync::Arc::new(compiled_script),
        &script_source.script_path,
        vm_setting,
        &mut standard_output,
    );
    ExitCode::from(run_outcome.exit_code)
}

/// `nphp run [-n] [-c path] [-d name=value]... [--php 8.5]
/// [--unit-round-trip] <file.php> [args...]`: runs a file, like
/// `php file.php args`.
pub fn execute_run_command(arg_item_slice: &[String]) -> ExitCode {
    let mut php_version = PhpVersion::LATEST_VERSION;
    let mut ini_source = IniSource::default();
    let mut is_unit_round_trip = false;
    let mut input_path = None;
    let mut script_argument_items: Vec<Vec<u8>> = Vec::new();
    let mut arg_iter = arg_item_slice.iter();
    while let Some(arg_text) = arg_iter.next() {
        match arg_text.as_str() {
            "-n" => ini_source.is_ignored = true,
            // Run every file from a saved and loaded unit (see
            // `nphp_vm::unit_check`).
            "--unit-round-trip" => is_unit_round_trip = true,
            "-d" | "-c" => match arg_iter.next() {
                Some(option_value) if arg_text == "-d" => {
                    ini_source.define_items.push(option_value.clone())
                }
                Some(option_value) => ini_source.path_override = Some(option_value.clone()),
                None => {
                    eprintln!("error: {arg_text} needs a value, as in -d display_errors=1");
                    return ExitCode::from(2);
                }
            },
            "--php" => match arg_iter
                .next()
                .and_then(|version_text| PhpVersion::parse_version_text(version_text))
            {
                Some(parsed_version) => php_version = parsed_version,
                None => {
                    crate::report_bad_version();
                    return ExitCode::from(2);
                }
            },
            _ if arg_text.starts_with("-d") && arg_text.len() > 2 => {
                ini_source.define_items.push(arg_text[2..].to_string())
            }
            _ if !arg_text.starts_with('-') => {
                // Like php, everything after the script belongs to the
                // script (its $argv).
                input_path = Some(arg_text.clone());
                script_argument_items = arg_iter
                    .by_ref()
                    .map(|script_argument| script_argument.as_bytes().to_vec())
                    .collect();
                break;
            }
            _ => {
                eprintln!(
                    "error: unexpected argument {arg_text:?}\n\n{}",
                    crate::USAGE_TEXT
                );
                return ExitCode::from(2);
            }
        }
    }
    let Some(input_path) = input_path else {
        eprintln!("{}", crate::USAGE_TEXT);
        return ExitCode::from(2);
    };
    let mut vm_setting = crate::php_cli::create_vm_setting(&ini_source);
    vm_setting.is_unit_round_trip = is_unit_round_trip;
    execute_script_file(
        input_path.as_bytes(),
        &script_argument_items,
        php_version,
        vm_setting,
    )
}

/// Runs a script file with its arguments (`php file.php args`).
pub fn execute_script_file(
    input_path: &[u8],
    script_argument_items: &[Vec<u8>],
    php_version: PhpVersion,
    mut vm_setting: VmSetting,
) -> ExitCode {
    use std::os::unix::ffi::OsStrExt;
    let file_path = std::path::Path::new(std::ffi::OsStr::from_bytes(input_path));
    let source_code = match std::fs::read(file_path) {
        Ok(source_code) => source_code,
        Err(_) => {
            // PHP's own message for a missing script.
            let _ = writeln!(
                std::io::stdout(),
                "Could not open input file: {}",
                String::from_utf8_lossy(input_path)
            );
            return ExitCode::from(1);
        }
    };
    // PHP reports the main script by its full path.
    let script_path = std::fs::canonicalize(file_path)
        .map(|full_path| full_path.display().to_string())
        .unwrap_or_else(|_| String::from_utf8_lossy(input_path).into_owned());
    vm_setting.sapi_request = nphp_vm::script_runner::request_variable::build_cli_request(
        input_path,
        input_path,
        script_argument_items,
    );
    execute_script_source(
        &ScriptSource {
            source_code,
            script_path,
            skip_shebang: true,
        },
        php_version,
        &vm_setting,
    )
}
