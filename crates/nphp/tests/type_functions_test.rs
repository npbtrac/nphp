//! PHP's functions that say what a value is or make it another type,
//! epic 20 (#130), story 1, in both modes: where PHP stops, and what nphp
//! refuses. What they give is checked against PHP in
//! `comparison/same_output/type_functions.php`, `changed_types.php` and
//! `type_choices.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FAILURE_EXIT_CODE: i32 = 255;

fn run_nphp_in(working_folder: &Path, argument_items: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        // No ini file of the machine: the tests set what they read.
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .current_dir(working_folder)
        .args(argument_items)
        .output_within_limit()
        .expect("nphp runs")
}

fn create_test_folder(test_name: &str) -> PathBuf {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-type-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

/// What a run gave: exit code, output, error output.
#[derive(Debug, PartialEq)]
struct RunAnswer {
    exit_code: Option<i32>,
    output_text: String,
    error_text: String,
}

fn describe_output(script_output: Output) -> RunAnswer {
    RunAnswer {
        exit_code: script_output.status.code(),
        output_text: String::from_utf8_lossy(&script_output.stdout).into_owned(),
        error_text: String::from_utf8_lossy(&script_output.stderr).into_owned(),
    }
}

/// Writes the files, runs `main.php` in interpreter mode and, when it
/// compiles, as a compiled program, and checks that both give the same
/// answer; gives it. A script that is refused must be refused by `nphp
/// compile` with the same message, and give no program.
fn run_both_modes(test_name: &str, file_items: &[(&str, &str)]) -> RunAnswer {
    let test_folder = create_test_folder(test_name);
    for (file_name, file_text) in file_items {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &["main.php"]));
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    let program_answer = if compile_output.status.success() {
        describe_output(
            Command::new(test_folder.join("main"))
                .current_dir(&test_folder)
                .output_within_limit()
                .expect("the program runs"),
        )
    } else {
        assert!(!test_folder.join("main").exists(), "{test_name}");
        describe_output(compile_output)
    };
    let _ = std::fs::remove_dir_all(&test_folder);
    let folder_text = test_folder.to_string_lossy().into_owned();
    let (interpreter_answer, program_answer) = (
        hide_test_folder(interpreter_answer, &folder_text),
        hide_test_folder(program_answer, &folder_text),
    );
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
}

/// The test's folder, in a run's output, as `ROOT`: PHP's messages name
/// files by their full paths.
fn hide_test_folder(run_answer: RunAnswer, folder_text: &str) -> RunAnswer {
    RunAnswer {
        output_text: run_answer.output_text.replace(folder_text, "ROOT"),
        error_text: run_answer.error_text.replace(folder_text, "ROOT"),
        ..run_answer
    }
}

fn check_answer(
    test_name: &str,
    file_items: &[(&str, &str)],
    (exit_code, output_text, error_text): (i32, &str, &str),
) {
    let run_answer = run_both_modes(test_name, file_items);
    assert_eq!(
        run_answer,
        RunAnswer {
            exit_code: Some(exit_code),
            output_text: output_text.to_string(),
            error_text: error_text.to_string(),
        },
        "{test_name}"
    );
}

/// A wrong number of values, a wrong type and a value that can't be made
/// another type stop the script with PHP's message.
#[test]
fn stop_wrong_type_calls() {
    for (case_index, (call_text, error_text, shown_call)) in [
        (
            "is_int()",
            "ArgumentCountError: is_int() expects exactly 1 argument, 0 given",
            "is_int()",
        ),
        (
            "is_int(1, 2)",
            "ArgumentCountError: is_int() expects exactly 1 argument, 2 given",
            "is_int(1, 2)",
        ),
        (
            "intval(1, 2, 3)",
            "ArgumentCountError: intval() expects at most 2 arguments, 3 given",
            "intval(1, 2, 3)",
        ),
        (
            "gettype()",
            "ArgumentCountError: gettype() expects exactly 1 argument, 0 given",
            "gettype()",
        ),
        (
            "intval('1', [])",
            "TypeError: intval(): Argument #2 ($base) must be of type int, array given",
            "intval('1', Array)",
        ),
        (
            "intval('1', 'x')",
            "TypeError: intval(): Argument #2 ($base) must be of type int, string given",
            "intval('1', 'x')",
        ),
        (
            "strval(fn() => 1)",
            "Error: Object of class Closure could not be converted to string",
            "",
        ),
        (
            "settype($value)",
            "ArgumentCountError: settype() expects exactly 2 arguments, 1 given",
            "settype(5)",
        ),
        (
            "settype($value, 'foo')",
            "ValueError: settype(): Argument #2 ($type) must be a valid type",
            "settype(5, 'foo')",
        ),
        (
            "settype($value, 'resource')",
            "ValueError: Cannot convert to resource type",
            "settype(5, 'resource')",
        ),
        (
            "settype($value, [])",
            "TypeError: settype(): Argument #2 ($type) must be of type string, array given",
            "settype(5, Array)",
        ),
        (
            "settype($value, 5)",
            "ValueError: settype(): Argument #2 ($type) must be a valid type",
            "settype(5, '5')",
        ),
        (
            "settype($closure, 'string')",
            "Error: Object of class Closure could not be converted to string",
            "settype(Object(Closure), 'string')",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // PHP makes no call for `strval`.
        let trace_text = if shown_call.is_empty() {
            "#0 {main}".to_string()
        } else {
            format!("#0 ROOT/main.php(3): {shown_call}\n#1 {{main}}")
        };
        check_answer(
            &format!("wrong-call-{case_index}"),
            &[(
                "main.php",
                &format!("<?php\n$value = 5; $closure = fn() => 1;\necho {call_text};\n"),
            )],
            (
                FAILURE_EXIT_CODE,
                &format!(
                    "\nFatal error: Uncaught {error_text} in ROOT/main.php:3\nStack trace:\n{trace_text}\n  thrown in ROOT/main.php on line 3\n"
                ),
                "",
            ),
        );
    }
}

/// `settype` works on a variable the script names: nphp refuses it where
/// it can't give it one yet, before the script runs.
#[test]
fn refuse_other_type_changes() {
    for (case_index, call_text) in [
        "settype(5, 'int')",
        "settype($$name, 'int')",
        "settype(type: 'int', var: $value)",
        "settype(...[$value, 'int'])",
        "call_user_func('settype', $value, 'int')",
        "settype(...)",
    ]
    .into_iter()
    .enumerate()
    {
        let run_answer = run_both_modes(
            &format!("refused-change-{case_index}"),
            &[(
                "main.php",
                &format!("<?php\necho 'before';\n$value = '5'; $name = 'value';\n{call_text};\n"),
            )],
        );
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
        assert_eq!(run_answer.output_text, "", "{call_text}");
        assert!(
            run_answer.error_text.starts_with("nphp: not supported: "),
            "{call_text}: {}",
            run_answer.error_text
        );
    }
}

/// Found while the script runs: called by a name in a variable, it would
/// change a copy, and `"object"` needs a class.
#[test]
fn stop_unknown_type_changes() {
    for (case_index, call_text) in [
        "$function_name = 'settype'; $function_name($value, 'int')",
        "call_user_func_array('settype', [$value, 'int'])",
        "settype($value, 'object')",
    ]
    .into_iter()
    .enumerate()
    {
        let run_answer = run_both_modes(
            &format!("stopped-change-{case_index}"),
            &[("main.php", &format!("<?php\n$value = '5';\n{call_text};\n"))],
        );
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
        assert!(
            run_answer.error_text.contains("not supported by nphp yet"),
            "{call_text}: {run_answer:?}"
        );
    }
}
