//! PHP's functions that print or format a value, and `sscanf`, epic 20
//! (#130), story 2, in both modes: where PHP stops, and what nphp refuses.
//! What they give is checked against PHP in
//! `comparison/same_output/printed_values.php`, `formatted_texts.php` and
//! `scanned_texts.php`.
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
        std::env::temp_dir().join(format!("nphp-text-{}-{test_name}", std::process::id()));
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
    let [interpreter_answer, program_answer] = run_each_mode(test_name, file_items);
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
}

/// [`run_both_modes`] with an answer for each mode, compared by the test.
fn run_each_mode(test_name: &str, file_items: &[(&str, &str)]) -> [RunAnswer; 2] {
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
    [interpreter_answer, program_answer]
        .map(|run_answer| hide_test_folder(run_answer, &folder_text))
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

/// A wrong number of values, a wrong type and a wrong format stop the
/// script with PHP's message.
#[test]
fn stop_wrong_text_calls() {
    for (case_index, (call_text, error_text, shown_call)) in [
        ("sprintf()", "ArgumentCountError: sprintf() expects at least 1 argument, 0 given", "sprintf()"),
        ("sprintf('%d %d', 1)", "ArgumentCountError: 3 arguments are required, 2 given", "sprintf('%d %d', 1)"),
        ("sprintf('%3$s', 1, 2)", "ArgumentCountError: 4 arguments are required, 3 given", "sprintf('%3$s', 1, 2)"),
        ("sprintf('%0$s', 1)", "ValueError: Argument number specifier must be greater than zero and less than 2147483647", "sprintf('%0$s', 1)"),
        ("sprintf('%99999999999s', 1)", "ValueError: Width must be between 0 and 2147483647", "sprintf('%99999999999s', 1)"),
        ("sprintf('%.99999999999f', 1)", "ValueError: Precision must be between 0 and 2147483647", "sprintf('%.99999999999f', 1)"),
        ("sprintf('%y', 1)", "ValueError: Unknown format specifier \"y\"", "sprintf('%y', 1)"),
        ("sprintf('%', 1)", "ValueError: Missing format specifier at end of string", "sprintf('%', 1)"),
        ("sprintf(\"%'\", 1)", "ValueError: Missing padding character", "sprintf('%'', 1)"),
        ("sprintf('%*d', 'x', 1)", "ValueError: Width must be an integer", "sprintf('%*d', 'x', 1)"),
        ("sprintf('%*d', -1, 1)", "ValueError: Width must be between 0 and 2147483647", "sprintf('%*d', -1, 1)"),
        ("sprintf('%.*f', 'x', 1)", "ValueError: Precision must be an integer", "sprintf('%.*f', 'x', 1)"),
        ("sprintf('%.*f', -1, 1.0)", "ValueError: Precision -1 is only supported for %g, %G, %h and %H", "sprintf('%.*f', -1, 1.0)"),
        ("sprintf('%.*f', -5, 1.0)", "ValueError: Precision must be between -1 and 2147483647", "sprintf('%.*f', -5, 1.0)"),
        ("sprintf('%s', $closure)", "Error: Object of class Closure could not be converted to string", ""),
        ("sprintf([], 1)", "TypeError: sprintf(): Argument #1 ($format) must be of type string, array given", "sprintf(Array, 1)"),
        ("sprintf(5.5, 1, 2) . sprintf('%s %s', 5)", "ArgumentCountError: 3 arguments are required, 2 given", "sprintf('%s %s', 5)"),
        ("printf('%s %y', 1, 2)", "ValueError: Unknown format specifier \"y\"", "printf('%s %y', 1, 2)"),
        ("vprintf('%s %s', [1])", "ValueError: The arguments array must contain 2 items, 1 given", "vprintf('%s %s', Array)"),
        ("vsprintf('%s', 5)", "TypeError: vsprintf(): Argument #2 ($values) must be of type array, int given", "vsprintf('%s', 5)"),
        ("vsprintf('%s')", "ArgumentCountError: vsprintf() expects exactly 2 arguments, 1 given", "vsprintf('%s')"),
        ("vsprintf('%s', [], 1)", "ArgumentCountError: vsprintf() expects exactly 2 arguments, 3 given", "vsprintf('%s', Array, 1)"),
        ("number_format()", "ArgumentCountError: number_format() expects at least 1 argument, 0 given", "number_format()"),
        ("number_format('abc')", "TypeError: number_format(): Argument #1 ($num) must be of type int|float, string given", "number_format('abc')"),
        ("number_format([])", "TypeError: number_format(): Argument #1 ($num) must be of type int|float, array given", "number_format(Array)"),
        ("number_format('1.5', [])", "TypeError: number_format(): Argument #2 ($decimals) must be of type int, array given", "number_format(1.5, Array)"),
        ("number_format(1.5, 2, [], 5)", "TypeError: number_format(): Argument #3 ($decimal_separator) must be of type ?string, array given", "number_format(1.5, 2, Array, 5)"),
        ("number_format(1, 2, 3, 4, 5)", "ArgumentCountError: number_format() expects at most 4 arguments, 5 given", "number_format(1, 2, 3, 4, 5)"),
        ("var_dump()", "ArgumentCountError: var_dump() expects at least 1 argument, 0 given", "var_dump()"),
        ("print_r()", "ArgumentCountError: print_r() expects at least 1 argument, 0 given", "print_r()"),
        ("print_r(1, 2, 3)", "ArgumentCountError: print_r() expects at most 2 arguments, 3 given", "print_r(1, 2, 3)"),
        ("print_r('x', [])", "TypeError: print_r(): Argument #2 ($return) must be of type bool, array given", "print_r('x', Array)"),
        ("var_export()", "ArgumentCountError: var_export() expects at least 1 argument, 0 given", "var_export()"),
        ("sscanf()", "ArgumentCountError: sscanf() expects at least 2 arguments, 0 given", "sscanf()"),
        ("sscanf('1')", "ArgumentCountError: sscanf() expects at least 2 arguments, 1 given", "sscanf('1')"),
        ("sscanf([], '%d')", "TypeError: sscanf(): Argument #1 ($string) must be of type string, array given", "sscanf(Array, '%d')"),
        ("sscanf('1', '%z')", "ValueError: Bad scan conversion character \"z\"", "sscanf('1', '%z')"),
        ("sscanf('1', '%')", "ValueError: Bad scan conversion character \"", "sscanf('1', '%')"),
        ("sscanf('1', '%[a')", "ValueError: Unmatched [ in format string", "sscanf('1', '%[a')"),
        ("sscanf('1', '%0$d')", "ValueError: \"%n$\" argument index out of range", "sscanf('1', '%0$d')"),
        ("sscanf('1', '%1$d %d')", "ValueError: cannot mix \"%\" and \"%n$\" conversion specifiers", "sscanf('1', '%1$d %d')"),
        ("sscanf('1 2', '%d %d', $first)", "ValueError: Different numbers of variable names and field specifiers", "sscanf('1 2', '%d %d', NULL)"),
        ("sscanf('1 2', '%d', $first, $value)", "ValueError: Variable is not assigned by any conversion specifiers", "sscanf('1 2', '%d', NULL, 5)"),
        ("sscanf('1 2', '%3$d', $first, $value)", "ValueError: \"%n$\" argument index out of range", "sscanf('1 2', '%3$d', NULL, 5)"),
        ("sscanf('1 2', '%1$d %1$d', $first, $value)", "ValueError: Variable is assigned by multiple \"%n$\" conversion specifiers", "sscanf('1 2', '%1$d %1$d', NULL, 5)"),
        ("sscanf([], '%d', $first)", "TypeError: sscanf(): Argument #1 ($string) must be of type string, array given", "sscanf(Array, '%d', NULL)"),
    ]
    .into_iter()
    .enumerate()
    {
        // PHP makes no call for a format it can join itself.
        let trace_text = if shown_call.is_empty() {
            "#0 {main}".to_string()
        } else {
            format!("#0 ROOT/main.php(3): {shown_call}\n#1 {{main}}")
        };
        let echo_text = if call_text == "var_dump()" { "" } else { "echo " };
        check_answer(
            &format!("wrong-text-{case_index}"),
            &[(
                "main.php",
                &format!("<?php\n$value = 5; $closure = fn() => 1;\n{echo_text}{call_text};\n"),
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

/// `sscanf` with variables writes to them where the script calls it: nphp
/// refuses what it can't write to one after the other, before the script
/// runs.
#[test]
fn refuse_other_scan_targets() {
    for (case_index, call_text) in [
        "sscanf('1 2', '%d %d', $first, $first)",
        "sscanf('1 2', '%d %d', $key, $list[$key])",
        "sscanf('1 2', '%d %d', $list[$key], $list[1])",
        "sscanf('1 2', '%d %d', $list['a'], $list['a']['b'])",
        "sscanf('1', '%d', $list[])",
        "sscanf('1', '%d', $list[rand(0, 1)])",
        "sscanf('1', '%d', $$name)",
        "sscanf('1', '%d', 5)",
        "sscanf(...['1', '%d', $first])",
        "sscanf(format: '%d', string: '1', vars: $first)",
    ]
    .into_iter()
    .enumerate()
    {
        let run_answer = run_both_modes(
            &format!("refused-scan-{case_index}"),
            &[(
                "main.php",
                &format!(
                    "<?php\necho 'before';\n$key = 1; $name = 'key'; $list = [];\n{call_text};\n"
                ),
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

/// Found while the script runs: `sscanf` with variables called by a name in
/// a variable, and an object printed.
#[test]
fn stop_unknown_text_calls() {
    for (case_index, call_text) in [
        "$function_name = 'sscanf'; $function_name('1', '%d', $value)",
        "call_user_func('sscanf', '1', '%d', $value)",
        "var_dump(fn() => 1)",
        "print_r([fn() => 1])",
        "var_export(fn() => 1)",
    ]
    .into_iter()
    .enumerate()
    {
        let run_answer = run_both_modes(
            &format!("stopped-text-{case_index}"),
            &[("main.php", &format!("<?php\n$value = '5';\n{call_text};\n"))],
        );
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
        assert!(
            run_answer.error_text.contains("not supported by nphp yet"),
            "{call_text}: {run_answer:?}"
        );
    }
}

/// No format, width or depth of an array crashes nphp: the script stops with
/// PHP's message of the memory, or goes on.
#[test]
fn survive_hostile_texts() {
    for (case_index, call_text) in [
        "sprintf('%2147483646s', 'a')",
        "sprintf('%2147483646d%2147483646d', 1, 2)",
        "number_format(1.5, 9223372036854775807)",
        "number_format(1, 2000000000)",
        "print_r($deep_list, true)",
        "var_export($deep_list, true)",
        "sprintf($long_text . $long_text . '%s', $long_text) . sprintf('%s%s%s%s%s', $long_text, $long_text, $long_text, $long_text, $long_text)",
        "eval('return sprintf(\"%2147483646s\", 1);')",
    ]
    .into_iter()
    .enumerate()
    {
        let run_answers = run_each_mode(
            &format!("hostile-text-{case_index}"),
            &[(
                "main.php",
                &format!(
                    "<?php\n$long_text = 'a';\nfor ($step = 0; $step < 24; $step++) {{ $long_text .= $long_text; }}\n$deep_list = [];\nfor ($step = 0; $step < 100000; $step++) {{ $deep_list = [$deep_list]; }}\necho 'before';\n$made_text = {call_text};\n"
                ),
            )],
        );
        // How much memory was asked for last differs from mode to mode.
        for run_answer in run_answers {
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
        assert!(
            run_answer
                .output_text
                .starts_with("before\nFatal error: Allowed memory size of 134217728 bytes exhausted"),
            "{call_text}: {run_answer:?}"
        );
        }
    }
}
