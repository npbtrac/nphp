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

use std::process::ExitCode;

use nphp_syntax::PhpVersion;
use nphp_vm::{VmSetting, run_script};

pub use nphp_sapi::script_preparation::{
    FATAL_EXIT_CODE, PrepareFailure, ScriptSource, UNSUPPORTED_EXIT_CODE, prepare_script,
};

use crate::ini_loading::IniSource;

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
            eprintln!(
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
