//! References (`&`), epic 19 (#129), story 3, in both modes. What they give
//! is checked against PHP in `comparison/same_output/reference_variables.php`.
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
        std::env::temp_dir().join(format!("nphp-reference-{}-{test_name}", std::process::id()));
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

/// `&` in a scope whose variables something else reaches by their names is
/// refused before the script runs: it would change the wrong value.
#[test]
fn refuse_beside_named_variables() {
    for (test_name, script_line) in [
        ("name", "$n = 'a'; $$n = 2;"),
        ("globals", "function f() { $GLOBALS['a'] = 2; } f();"),
        ("eval", "eval('$a = 2;');"),
        ("eval-function", "function f() { eval('$x = 2;'); } f();"),
        ("path", "$p = 'none.php'; include $p;"),
        ("compact", "$l = compact('a');"),
        ("extract", "extract(['a' => 2]);"),
        ("variables", "$l = get_defined_vars();"),
    ] {
        let script_text = format!("<?php echo 'ran';\n$a = 1; $b = &$a; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "", "{test_name}");
        assert!(
            run_answer
                .error_text
                .starts_with("nphp: not supported: a reference")
                && run_answer.error_text.ends_with(" in main.php on line 2\n"),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// A function with variables found by name doesn't stop `&` in another
/// scope, and a declared function's `&` works in code from `eval`.
#[test]
fn work_beside_other_scopes() {
    for (test_name, script_text, output_text) in [
        (
            "other-scope",
            "<?php function k() { $n = 'x'; $$n = 4; return $x; } $a = 1; $b = &$a; $b = 2; echo k(), $a;",
            "42",
        ),
        (
            "eval-body",
            "<?php eval('function h() { $a = 1; $b = &$a; $b = 5; return $a; }'); echo h();",
            "5",
        ),
        (
            "recursion",
            "<?php function r($n) { $m = &$n; if ($m > 0) { $m--; return r($n) + $m; } return 0; } echo r(5);",
            "10",
        ),
    ] {
        let run_answer = run_both_modes(test_name, &[("main.php", script_text)]);
        assert_eq!(
            run_answer.output_text, output_text,
            "{test_name}: {run_answer:?}"
        );
        assert_eq!(run_answer.exit_code, Some(0), "{test_name}");
    }
}

/// An error's stack trace shows the values the parameters have now, those
/// used with `&` too.
#[test]
fn show_values_in_traces() {
    let run_answer = run_both_modes(
        "traces",
        &[(
            "main.php",
            "<?php
function f($p, $q) { $r = &$p; $r = [1, 2]; $s = &$q; unset($q); return $p + 1; }
function g($n) { $m = &$n; $m = 1.5; return f($n, 'x'); }
echo g(7);
",
        )],
    );
    assert_eq!(
        run_answer.exit_code,
        Some(FAILURE_EXIT_CODE),
        "{run_answer:?}"
    );
    for shown_text in [
        "Uncaught TypeError: Unsupported operand types: array + int",
        "main.php(3): f(Array, NULL)\n",
        "main.php(4): g(1.5)\n",
    ] {
        assert!(
            run_answer.output_text.contains(shown_text),
            "{run_answer:?}"
        );
    }
}

/// What isn't built yet of parameters by reference is refused before the
/// script runs, not run in another way than PHP does.
#[test]
fn refuse_unbuilt_parameters() {
    for (test_name, script_line) in [
        ("handler", "set_error_handler('f');"),
        ("array-call", "call_user_func_array('f', [$a]);"),
        (
            "found-array-call",
            "$n = 'f'; call_user_func_array($n, [$a]);",
        ),
        ("spread", "f(...[$a]);"),
        ("found-spread", "$n = 'f'; $n(...[$a]);"),
        ("found-element", "$n = 'f'; $n($a[0]);"),
        ("element", "f($a[0]);"),
        ("eval", "eval('f($a);');"),
        ("path", "$p = 'none.php'; include $p;"),
        ("scope-name", "$n = 'a'; $$n = 2; f($a);"),
        ("compact", "$l = compact('a'); f($a);"),
        ("globals", "f($a); echo $GLOBALS['a'];"),
        ("rest", "function g(&...$x) {}"),
    ] {
        let script_text =
            format!("<?php echo 'ran'; function f(&$p) {{ return $p; }}\n$a = 1; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "", "{test_name}: {run_answer:?}");
        assert!(
            run_answer.error_text.starts_with("nphp: not supported: ")
                && run_answer.error_text.contains("reference"),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// A parameter by reference of the wrong type, and a call with too few
/// values, whose stack traces show the variables' values.
#[test]
fn stop_wrong_arguments() {
    for (test_name, script_lines, shown_items) in [
        (
            "wrong-type",
            "function f(array &$n, $q) {}\n$v = 1; f($v);\n",
            [
                "TypeError: f(): Argument #1 ($n) must be of type array, int given, called in ",
                "main.php(3): f(1)\n",
            ],
        ),
        (
            "too-few",
            "function f(array &$n, int &$k, $q, $z = 1) { return func_num_args(); }\n\
             $v = [1]; $w = '2'; f($v, $w);\n",
            [
                "ArgumentCountError: Too few arguments to function f(), 2 passed in ",
                "main.php(3): f(Array, 2)\n",
            ],
        ),
        (
            "unset-variable",
            "function f(int &$n) {}\nf($none);\n",
            [
                "TypeError: f(): Argument #1 ($n) must be of type int, null given, called in ",
                "main.php(3): f(NULL)\n",
            ],
        ),
    ] {
        let script_text = format!("<?php\n{script_lines}");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        for shown_text in shown_items {
            assert!(
                run_answer.output_text.contains(shown_text),
                "{test_name}: {run_answer:?}"
            );
        }
    }
}

/// A value that is no variable, given to a parameter by reference: it is
/// worked out, then the call stops, before the values after it.
#[test]
fn refuse_plain_values() {
    let function_text =
        "function f(&$first, &$second = 1) { return 1; }\nfunction g() { return 2; }\n";
    for (test_name, call_text, shown_text) in [
        (
            "written-value",
            "f(5, print 'never');",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
        (
            "worked-out-value",
            "f($a = 2);",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
        (
            "second-value",
            "f($a, $a . 'b');",
            "f(): Argument #2 ($second) could not be passed by reference in ",
        ),
        (
            "value-by-name",
            "f(second: 5, first: g());",
            "f(): Argument #2 ($second) could not be passed by reference in ",
        ),
        // PHP works these functions out with no call.
        (
            "own-function",
            "f(count([1]));",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
        (
            "pair-function",
            "f(min(1, 2));",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
    ] {
        let script_text = format!("<?php\n{function_text}{call_text}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert!(
            run_answer
                .output_text
                .starts_with(&format!("\nFatal error: Uncaught Error: {shown_text}"))
                && run_answer.output_text.contains("main.php:4\n"),
            "{test_name}: {run_answer:?}"
        );
    }
}
