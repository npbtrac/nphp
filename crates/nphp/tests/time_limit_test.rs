//! The time limit (epic 16, #126, story 6), in both modes:
//! `max_execution_time` from `-d` and `ini_set`, `set_time_limit`, PHP's
//! fatal error for a script that passes it (in a loop, an empty loop,
//! code from `eval`, a function that calls itself with no loop), the
//! functions for the end that run after it, and the values PHP takes.
//! Each answer is PHP 8.5.13's own, with the test's folder as `ROOT`.
//! The limit counts the time the script works, so each script that
//! passes it works for one second.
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
    let test_folder = std::env::temp_dir().join(format!(
        "nphp-time-limit-{}-{test_name}",
        std::process::id()
    ));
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

fn describe_output(script_output: Output, folder_text: &str) -> RunAnswer {
    RunAnswer {
        exit_code: script_output.status.code(),
        output_text: String::from_utf8_lossy(&script_output.stdout).replace(folder_text, "ROOT"),
        error_text: String::from_utf8_lossy(&script_output.stderr).replace(folder_text, "ROOT"),
    }
}

/// Runs `main.php` in interpreter mode and as a compiled program, both
/// with the settings `setting_items` (`-n` first: no ini file): their
/// answers, in that order.
fn run_both_modes(
    test_name: &str,
    script_text: &str,
    setting_items: &[&str],
) -> (RunAnswer, RunAnswer) {
    let test_folder = create_test_folder(test_name);
    std::fs::write(test_folder.join("main.php"), script_text).expect("test file");
    let folder_text = test_folder.to_string_lossy().into_owned();
    let mut run_items = vec!["-n"];
    run_items.extend_from_slice(setting_items);
    run_items.push("main.php");
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &run_items), &folder_text);
    let mut compile_items = vec!["compile", "-n"];
    compile_items.extend_from_slice(setting_items);
    compile_items.extend_from_slice(&["main.php", "-o", "main"]);
    let compile_output = run_nphp_in(&test_folder, &compile_items);
    assert!(
        compile_output.status.success(),
        "{test_name}: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let program_answer = describe_output(
        Command::new(test_folder.join("main"))
            .current_dir(std::env::temp_dir())
            .output_within_limit()
            .expect("the program runs"),
        &folder_text,
    );
    let _ = std::fs::remove_dir_all(&test_folder);
    (interpreter_answer, program_answer)
}

/// Both modes give `expected_answer`.
fn check_both_modes(
    test_name: &str,
    (script_text, setting_items): (&str, &[&str]),
    (exit_code, output_text, error_text): (i32, &str, &str),
) {
    let (interpreter_answer, program_answer) =
        run_both_modes(test_name, script_text, setting_items);
    let expected_answer = RunAnswer {
        exit_code: Some(exit_code),
        output_text: output_text.to_string(),
        error_text: error_text.to_string(),
    };
    assert_eq!(
        interpreter_answer, expected_answer,
        "{test_name}: interpreter mode"
    );
    assert_eq!(program_answer, expected_answer, "{test_name}: compiled");
}

/// A loop that passes the limit stops where PHP stops it: the line of
/// the loop's first step, as the loop jumps back.
#[test]
fn stop_loops_at_the_time_limit() {
    let stopped_text = |line_number: u32| {
        format!(
            "\nFatal error: Maximum execution time of 1 second exceeded in ROOT/main.php on line {line_number}\nStack trace:\n#0 {{main}}\n"
        )
    };
    check_both_modes(
        "while-loop",
        (
            "<?php\nset_time_limit(1);\n$i = 0;\nwhile ($i >= 0) {\n    $i++;\n}\n",
            &[],
        ),
        (FAILURE_EXIT_CODE, &stopped_text(5), ""),
    );
    check_both_modes(
        "for-loop",
        (
            "<?php\nset_time_limit(1);\nfor ($i = 0; $i >= 0; $i++) {\n    $j = $i;\n    $k = $j;\n}\n",
            &[],
        ),
        (FAILURE_EXIT_CODE, &stopped_text(4), ""),
    );
    check_both_modes(
        "empty-loop",
        ("<?php\nset_time_limit(1);\nwhile (true) {\n}\n", &[]),
        (FAILURE_EXIT_CODE, &stopped_text(3), ""),
    );
    // From `-d`, and `ini_get` reads it.
    check_both_modes(
        "setting",
        (
            "<?php\necho ini_get('max_execution_time'), \"\\n\";\n$i = 0;\nwhile ($i >= 0) {\n    $i++;\n}\n",
            &["-d", "max_execution_time=1"],
        ),
        (FAILURE_EXIT_CODE, &format!("1\n{}", stopped_text(5)), ""),
    );
    // `ini_set` starts it too.
    check_both_modes(
        "ini-set",
        (
            "<?php\necho ini_set('max_execution_time', '1'), \"\\n\";\n$i = 0;\nwhile ($i >= 0) {\n    $i++;\n}\n",
            &[],
        ),
        (FAILURE_EXIT_CODE, &format!("0\n{}", stopped_text(5)), ""),
    );
}

/// The loops interpreter mode turns inside one step stop too.
#[test]
fn stop_joined_loops_at_the_time_limit() {
    for (test_name, loop_text) in [
        (
            "empty-loop-number",
            "for ($i = 0; $i < 9000000000000000000; $i++) { }",
        ),
        ("empty-loop-variable", "for ($i = 0; $i < $n; $i++) { }"),
        (
            "else-loop",
            "for ($i = 0; $i < $n; $i++) { if ($i == $t) { $t++; } else { $u++; } }",
        ),
        (
            "two-tests-loop",
            "for ($i = 0; $i < $n; $i++) { if ($i > $t && $i < $n) { $u++; } }",
        ),
        (
            "long-text-loop",
            "for ($i = 0; $i < $n; $i++) { if ($w != $v) { $u++; } }",
        ),
        (
            "number-steps-loop",
            "while ($i < $n) { $t = $t + $i; $u = $t + 1; $u = $u + $i; $t = $u + 3; $u++; $t = rand(1, 9); $u = $t + $u; $u = 5; $t = 6; $i++; }",
        ),
        (
            "number-steps-turned-back",
            "for ($i = 0; $i < 9; $i++) { $t = $t + $i; $u = $t + 1; $u = $u + $i; $t = $u + 3; $u++; $t = rand(1, 9); $u = $t + $u; $u = 5; $i = 0; }",
        ),
        (
            "while-steps-loop",
            "while ($i < $n) { if ($w == 'abd') { $t++; } $i++; $u = $u + 1; }",
        ),
    ] {
        let script_text = format!(
            "<?php\nset_time_limit(1);\n$n = 9000000000000000000; $i = 0; $t = 3; $u = 0; $w = 'a longer string than fits'; $v = 'a longer string than fits!';\n{loop_text}\n"
        );
        check_both_modes(
            test_name,
            (&script_text, &[]),
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Maximum execution time of 1 second exceeded in ROOT/main.php on line 4\nStack trace:\n#0 {main}\n",
                "",
            ),
        );
    }
}

/// After the error the functions for the end run; one that passes the
/// limit it set again ends them all, as in PHP.
#[test]
fn run_functions_for_the_end() {
    check_both_modes(
        "shutdown",
        (
            "<?php\nfunction first_end() {\n    echo \"first end\\n\";\n    set_time_limit(1);\n    while (true) {\n    }\n}\nfunction second_end() {\n    echo \"second end\\n\";\n}\nregister_shutdown_function('first_end');\nregister_shutdown_function('second_end');\nset_time_limit(1);\n$i = 0;\nwhile ($i >= 0) {\n    $i++;\n}\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Maximum execution time of 1 second exceeded in ROOT/main.php on line 16\nStack trace:\n#0 {main}\nfirst end\n\nFatal error: Maximum execution time of 1 second exceeded in ROOT/main.php on line 5\nStack trace:\n#0 [internal function]: first_end()\n#1 {main}\n",
            "",
        ),
    );
}

/// Code from `eval` stops as the script's own; a function that calls
/// itself, with no loop, stops at a call (where is nphp's own: the
/// signal comes at any moment).
#[test]
fn stop_eval_and_calls() {
    check_both_modes(
        "eval",
        (
            "<?php\nset_time_limit(2);\neval('$i = 0;\nwhile ($i >= 0) {\n    $i++;\n}');\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Maximum execution time of 2 seconds exceeded in ROOT/main.php(3) : eval()'d code on line 3\nStack trace:\n#0 ROOT/main.php(3): eval()\n#1 {main}\n",
            "",
        ),
    );
    let (interpreter_answer, program_answer) = run_both_modes(
        "recursion",
        "<?php\nfunction count_down($n) {\n    if ($n == 0) {\n        return 0;\n    }\n    return count_down($n - 1) + count_down($n - 1);\n}\nset_time_limit(1);\necho count_down(60);\n",
        &[],
    );
    for (mode_name, run_answer) in [
        ("interpreter mode", interpreter_answer),
        ("compiled", program_answer),
    ] {
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{mode_name}");
        assert!(
            run_answer.output_text.starts_with(
                "\nFatal error: Maximum execution time of 1 second exceeded in ROOT/main.php on line "
            ),
            "{mode_name}: {}",
            run_answer.output_text
        );
        assert!(
            run_answer.output_text.ends_with("{main}\n"),
            "{mode_name}: {}",
            run_answer.output_text
        );
    }
}

/// `set_time_limit` takes an `int` by PHP's rules, gives `true`, and
/// its value is `max_execution_time`'s; values that are too large, too
/// small or not numbers are taken as PHP takes them, never a crash.
#[test]
fn take_time_limit_values() {
    check_both_modes(
        "values",
        (
            "<?php
echo set_time_limit(\"3\"), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(true), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(2.0), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(null), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(2.5), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(-5), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(0), ' ', ini_get('max_execution_time'), \"\\n\";
echo ini_set('max_execution_time', ' 7x'), ' ', ini_get('max_execution_time'), \"\\n\";
echo set_time_limit(9223372036854775807), ' ', ini_get('max_execution_time'), \"\\n\";
echo ini_set('max_execution_time', '99999999999999999999'), \"\\n\";
echo set_time_limit(-9223372036854775807), \"\\n\";
ini_restore('max_execution_time');
echo ini_get('max_execution_time'), \"\\n\";
$i = 0;
while ($i < 1000000) {
    $i++;
}
echo \"done\\n\";
",
            &[],
        ),
        (
            0,
            "1 3\n1 1\n1 2\n\nDeprecated: set_time_limit(): Passing null to parameter #1 ($seconds) of type int is deprecated in ROOT/main.php on line 5\n1 0\n\nDeprecated: Implicit conversion from float 2.5 to int loses precision in ROOT/main.php on line 6\n1 2\n1 -5\n1 0\n0  7x\n1 9223372036854775807\n9223372036854775807\n1\n0\ndone\n",
            "",
        ),
    );
    check_both_modes(
        "wrong-type",
        ("<?php\nset_time_limit('x');\n", &[]),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught TypeError: set_time_limit(): Argument #1 ($seconds) must be of type int, string given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): set_time_limit('x')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_both_modes(
        "no-argument",
        ("<?php\nset_time_limit();\n", &[]),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: set_time_limit() expects exactly 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): set_time_limit()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
}
