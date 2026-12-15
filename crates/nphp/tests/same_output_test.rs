//! The same-output check (epic 13, story 6): every script in
//! `comparison/same_output` run by `php -n` 8.5.13 and by nphp in each of
//! its modes; nphp must print exactly what PHP prints, byte for byte, on
//! the output and on the error output, PHP's warnings and errors included
//! (epic 16, story 2), and end with PHP's exit status.
//!
//! It needs PHP, so it runs only when asked, in the comparison image (CI
//! does this on every pull request) or on any machine with PHP 8.5:
//!
//! ```text
//! cargo test --test same_output_test -- --ignored --nocapture
//! ```
//!
//! `PHP_BINARY` names another PHP than the `php` in PATH.

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The folder of scripts, from the crate's folder.
fn find_script_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison/same_output")
}

fn run_program(program_path: &Path, argument_items: &[&str], working_folder: &Path) -> Output {
    Command::new(program_path)
        .args(argument_items)
        .current_dir(working_folder)
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{}: {run_error}", program_path.display()))
}

/// That a run (compiling) succeeded with nothing on the error output.
fn check_run(run_output: &Output, label_text: &str) {
    assert!(
        run_output.status.success() && run_output.stderr.is_empty(),
        "{label_text}: exit {:?}, errors:\n{}",
        run_output.status.code(),
        String::from_utf8_lossy(&run_output.stderr)
    );
}

/// What a run printed on its output, then on its error output, with its
/// exit status.
fn describe_run(run_output: &Output) -> (Vec<u8>, Vec<u8>, Option<i32>) {
    (
        run_output.stdout.clone(),
        run_output.stderr.clone(),
        run_output.status.code(),
    )
}

/// The first line where two outputs part, for the failure message.
fn describe_difference(expected_bytes: &[u8], actual_bytes: &[u8]) -> String {
    let expected_text = String::from_utf8_lossy(expected_bytes);
    let actual_text = String::from_utf8_lossy(actual_bytes);
    let mut actual_lines = actual_text.split('\n');
    for (line_index, expected_line) in expected_text.split('\n').enumerate() {
        let actual_line = actual_lines.next();
        if actual_line != Some(expected_line) {
            return format!(
                "line {}: PHP printed {expected_line:?}, nphp {actual_line:?}",
                line_index + 1
            );
        }
    }
    "nphp printed more than PHP".to_string()
}

#[test]
#[ignore = "needs PHP 8.5; run with --ignored"]
fn print_what_php_prints() {
    let php_binary = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
    let nphp_binary = Path::new(env!("CARGO_BIN_EXE_nphp"));
    let script_folder = find_script_folder();
    let build_folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("same_output");
    std::fs::create_dir_all(&build_folder).expect("a folder for compiled scripts");

    let version_output = run_program(
        Path::new(&php_binary),
        &["-n", "-r", "echo PHP_VERSION;"],
        &script_folder,
    );
    let php_version = String::from_utf8_lossy(&version_output.stdout).into_owned();
    assert!(
        php_version.starts_with("8.5."),
        "PHP is {php_version}, not 8.5"
    );

    let mut script_items: Vec<PathBuf> = std::fs::read_dir(&script_folder)
        .expect("comparison/same_output")
        .map(|folder_entry| folder_entry.expect("an entry").path())
        .filter(|script_path| {
            script_path
                .extension()
                .is_some_and(|extension| extension == "php")
        })
        .collect();
    script_items.sort();
    assert!(
        !script_items.is_empty(),
        "no scripts in {}",
        script_folder.display()
    );

    let mut failure_items = Vec::new();
    for script_path in &script_items {
        let script_name = script_path
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        let php_output = run_program(
            Path::new(&php_binary),
            &["-n", &script_name],
            &script_folder,
        );
        let (expected_bytes, expected_errors, expected_status) = describe_run(&php_output);

        // `-n` as for PHP: no ini file or scanned folder of the machine.
        let interpreter_output = run_program(nphp_binary, &["-n", &script_name], &script_folder);
        let binary_path = build_folder.join(script_name.trim_end_matches(".php"));
        let binary_text = binary_path.to_string_lossy().into_owned();
        let compile_output = run_program(
            nphp_binary,
            &["compile", "-n", &script_name, "-o", &binary_text],
            &script_folder,
        );
        check_run(&compile_output, &format!("nphp compile {script_name}"));
        // The program is in another folder: its root is the scripts'
        // folder, where the files it includes by a worked-out path are.
        let compiled_output = run_program(
            &binary_path,
            &["--root", &script_folder.to_string_lossy()],
            &script_folder,
        );

        for (mode_name, mode_output) in [
            ("interpreter", &interpreter_output),
            ("compiler", &compiled_output),
        ] {
            let (actual_bytes, actual_errors, actual_status) = describe_run(mode_output);
            if actual_status != expected_status {
                failure_items.push(format!(
                    "{script_name} ({mode_name} mode): exit {actual_status:?}, PHP's {expected_status:?}"
                ));
            } else if actual_errors != expected_errors {
                failure_items.push(format!(
                    "{script_name} ({mode_name} mode), error output: {}",
                    describe_difference(&expected_errors, &actual_errors)
                ));
            } else if actual_bytes == expected_bytes {
                println!(
                    "same: {script_name} ({mode_name} mode), {} bytes",
                    actual_bytes.len()
                );
            } else {
                failure_items.push(format!(
                    "{script_name} ({mode_name} mode): {}",
                    describe_difference(&expected_bytes, &actual_bytes)
                ));
            }
        }
    }
    assert!(
        failure_items.is_empty(),
        "not what PHP prints:\n{}",
        failure_items.join("\n")
    );
}
