//! Default values of parameters and arguments given by name, epic 19
//! (#129), story 1, in both modes: where nphp stops as PHP stops, with
//! PHP's messages, lines and stack traces, and hostile scripts. The
//! expected texts are PHP 8.5.13's own. What scripts that run to their
//! end print is checked in `comparison/same_output/default_values.php`,
//! and the names of the parameters of nphp's own functions in
//! `function_parameter_test.rs`.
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
        "nphp-default-value-{}-{test_name}",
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

/// A call that gives no value to a parameter with no default value: PHP names
/// the call, how many values it needs, and that parameter's own line; one
/// left out before a value given by name is named itself.
#[test]
fn stop_calls_with_too_few_values() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "few0",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f();"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: Too few arguments to function f(), 0 passed in ROOT/main.php on line 11 and at least 1 expected in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(11): f()
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "few1",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
late(1,
 2);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: Too few arguments to function late(), 2 passed in ROOT/main.php on line 11 and at least 3 expected in ROOT/main.php:7
Stack trace:
#0 ROOT/main.php(11): late(1, 2)
#1 {main}
  thrown in ROOT/main.php on line 7
",
        ),
        (
            "few-exact",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function g($a, $b) {} g(1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: Too few arguments to function g(), 1 passed in ROOT/main.php on line 11 and exactly 2 expected in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): g(1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "few-named",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
late(second: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: late(): Argument #1 ($first) not passed in ROOT/main.php:5
Stack trace:
#0 ROOT/main.php(11): late(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 5
",
        ),
        (
            "few-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(b: 5);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: f(): Argument #1 ($a) not passed in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(11): f(NULL, 5)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "hole-lines",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(
  c: 8,
  b: 5
);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: f(): Argument #1 ($a) not passed in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(13): f(NULL, 5, 8)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "late-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
late(1, third: 8);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: late(): Argument #2 ($second) not passed in ROOT/main.php:6
Stack trace:
#0 ROOT/main.php(11): late(1, NULL, 8)
#1 {main}
  thrown in ROOT/main.php on line 6
",
        ),
        (
            "inline-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function s($a, $b) { return $a + $b; }
echo s(b: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: s(): Argument #1 ($a) not passed in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(12): s(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "n-few",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
$n = "late"; $n(1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: Too few arguments to function late(), 1 passed in ROOT/main.php on line 11 and at least 3 expected in ROOT/main.php:6
Stack trace:
#0 ROOT/main.php(11): late(1)
#1 {main}
  thrown in ROOT/main.php on line 6
",
        ),
        (
            "n-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
$n = "f"; $n(
 c: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: f(): Argument #1 ($a) not passed in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(12): f(NULL, NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "body",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function boom($x, $y = 1, $z = 2) { nofunc(); } boom(y: 5, x: [1]);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Call to undefined function nofunc() in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): boom(Array, 5)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "body-few",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function boom($x, $y = 1, $z = 2) { nofunc(); } boom("q");"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Call to undefined function nofunc() in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): boom('q')
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "n-body",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function boom($x, $y = 1) { nofunc(); } $n = "boom"; $n(y: 5, x: [1]);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Call to undefined function nofunc() in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): boom(Array, 5)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "optional-first",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function o($a = 1, $b) { echo $a, $b; }
o(1, 2);
o(b: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Deprecated: o(): Optional parameter $a declared before required parameter $b is implicitly treated as a required parameter in ROOT/main.php on line 11
12
Fatal error: Uncaught ArgumentCountError: o(): Argument #1 ($a) not passed in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(13): o(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (exit_code, output_text, ""),
        );
    }
}

/// A name the function has no parameter of, one given twice, and a value
/// with no name after one with it: at the line where the value is, before
/// the next value is worked out.
#[test]
fn stop_wrong_names() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "unknown",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(1,
 zz: 3);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $zz in ROOT/main.php:12
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 12
",
        ),
        (
            "repeat",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(1,
 a: 3);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $a overwrites previous argument in ROOT/main.php:12
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 12
",
        ),
        (
            "repeat2",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(b: 1, b: 2);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $b overwrites previous argument in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "positional-after",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(b: 1,
 2);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Cannot use positional argument after named argument in ROOT/main.php on line 11
Stack trace:
#0 {main}
",
        ),
        (
            "case",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
f(A: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $A in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "n-unknown",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
$n = "f"; $n(1,
 zz: 1
);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $zz in ROOT/main.php:12
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 12
",
        ),
        (
            "n-repeat",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
$n = "f"; $n(1,
 a: 1
);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $a overwrites previous argument in ROOT/main.php:12
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 12
",
        ),
        (
            "n-undefined",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
$n = "nope"; $n(a: print("x"));"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Call to undefined function nope() in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "undefined",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
nope(a: print("x"));"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Call to undefined function nope() in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (exit_code, output_text, ""),
        );
    }
}

/// `call_user_func` with names is a call of its own, which PHP shows beside
/// the one of the function it names.
#[test]
fn stop_calls_of_user_function() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "cuf-unknown",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("f", c: 5, zz: print("x"));"#,
            FAILURE_EXIT_CODE,
            r"x
Fatal error: Uncaught Error: Unknown named parameter $zz in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): call_user_func('f', c: 5, zz: 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "cuf-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("f", b: 5);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: f(): Argument #1 ($a) not passed in ROOT/main.php:2
Stack trace:
#0 [internal function]: f(NULL, 5)
#1 ROOT/main.php(11): call_user_func('f', b: 5)
#2 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "cuf-few",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("late", first: 5);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: Too few arguments to function late(), 1 passed and at least 3 expected in ROOT/main.php:6
Stack trace:
#0 [internal function]: late(5)
#1 ROOT/main.php(11): call_user_func('late', first: 5)
#2 {main}
  thrown in ROOT/main.php on line 6
",
        ),
        (
            "cuf-repeat",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("f", 1, a: 5);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $a overwrites previous argument in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): call_user_func('f', 1, a: 5)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "cuf-cb-repeat",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("f", 1, callback: 5);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $callback overwrites previous argument in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "cuf-none",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func(b: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: call_user_func() expects at least 1 argument, 0 given in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): call_user_func(b: 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "cuf-nofunc",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("nope", b: 1);"#,
            FAILURE_EXIT_CODE,
            r#"
Fatal error: Uncaught TypeError: call_user_func(): Argument #1 ($callback) must be a valid callback, function "nope" not found or invalid function name in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): call_user_func('nope', b: 1)
#1 {main}
  thrown in ROOT/main.php on line 11
"#,
        ),
        (
            "cuf-body",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function boom($x, $y = 1) { nofunc(); } call_user_func("boom", x: [1]);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Call to undefined function nofunc() in ROOT/main.php:11
Stack trace:
#0 [internal function]: boom(Array)
#1 ROOT/main.php(11): call_user_func('boom', x: Array)
#2 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "cuf-own",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
call_user_func("count", mode: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: count(): Argument #1 ($value) not passed in ROOT/main.php:11
Stack trace:
#0 [internal function]: count(NULL, 1)
#1 ROOT/main.php(11): call_user_func('count', mode: 1)
#2 {main}
  thrown in ROOT/main.php on line 11
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (exit_code, output_text, ""),
        );
    }
}

/// The same errors of nphp's own functions, by PHP's names of their
/// parameters.
#[test]
fn stop_wrong_names_of_own_functions() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "own-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
count(mode: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: count(): Argument #1 ($value) not passed in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): count(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "own-unknown",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
count([1], zz: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $zz in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "own-repeat",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
count([1], value: [1]);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $value overwrites previous argument in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "n-own-hole",
            r"<?php
$n = 'count';
$n(
  mode: 1);",
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: count(): Argument #1 ($value) not passed in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(4): count(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "rand1",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
rand(max: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: rand(): Argument #1 ($min) must be passed explicitly, because the default value is not known in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): rand(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "define1",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
define(constant_name: "Y");"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: define() expects at least 2 arguments, 1 given in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): define('Y')
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "shut",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
register_shutdown_function("f", 1, a: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: register_shutdown_function() does not accept unknown named parameters in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): register_shutdown_function('f', 1, a: 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "shut-unk",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
register_shutdown_function(zz: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: register_shutdown_function() does not accept unknown named parameters in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): register_shutdown_function(zz: 1)
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "exit-u",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
exit(zz: 3);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $zz in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "exit-rep",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
exit(1, status: 3);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Named parameter $status overwrites previous argument in ROOT/main.php:11
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 11
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (exit_code, output_text, ""),
        );
    }
}

/// PHP works out every default value left out before a call's last value
/// before it checks a type; those after it, each before its own check.
#[test]
fn work_out_skipped_first() {
    for (test_name, script_text, output_text) in [
        (
            "skip-type-last",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = 2 + 2, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', 4, 5, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-type-last-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = 2 + 2, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', 4, 5, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-type-last-user",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = 2 + 2, $c = 5, $d = 6) { return $c; }
echo call_user_func('f', d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given in ROOT/main.php:3
Stack trace:
#0 [internal function]: f('x', 4, 5, 3)
#1 ROOT/main.php(4): call_user_func('f', d: 3, a: 'x')
#2 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-type-last-eval",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
eval('function f(int $a = 1, $b = 2 + 2, $c = 5, $d = 6) { return $c; } echo f(d: 3, a: \'x\');');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php(3) : eval()'d code on line 1 and defined in ROOT/main.php(3) : eval()'d code:1
Stack trace:
#0 ROOT/main.php(3) : eval()'d code(1): f('x', 4, 5, 3)
#1 ROOT/main.php(3): eval()
#2 {main}
  thrown in ROOT/main.php(3) : eval()'d code on line 1
"#,
        ),
        (
            "skip-undef-before-type",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b = NOPE, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-undef-before-type-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b = NOPE, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-undef-before-type-user",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b = NOPE, $c = 5, $d = 6) { return $c; }
echo call_user_func('f', d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 [internal function]: f('x', NULL, NULL, 3)
#1 ROOT/main.php(4): call_user_func('f', d: 3, a: 'x')
#2 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-undef-before-type-eval",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
eval('function f(int $a, $b = NOPE, $c = 5, $d = 6) { return $c; } echo f(d: 3, a: \'x\');');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php(3) : eval()'d code:1
Stack trace:
#0 ROOT/main.php(3) : eval()'d code(1): f('x', NULL, NULL, 3)
#1 ROOT/main.php(3): eval()
#2 {main}
  thrown in ROOT/main.php(3) : eval()'d code on line 1
"#,
        ),
        (
            "skip-first-of-two-undef",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = WORD_TEXT, $c = NOPE, $d = OTHER) { return $c; }
echo f(1, d: 3);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-first-of-two-undef-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = WORD_TEXT, $c = NOPE, $d = OTHER) { return $c; }
$n = 'f';
echo $n(1, d: 3);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-zero-before-type",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = 1 % 0, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-zero-before-type-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, $b = 1 % 0, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-warnings-before-type",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function on_message($l, $m, $f, $n) { echo "[$m]"; return true; }
set_error_handler("on_message");
function f(int $a = 1, $b = APPLE_TEXT * 2, $c = APPLE_TEXT + 1, $d = 6) { return $c; }
echo f(d: 3, a: 'y');"#,
            r#"[A non-numeric value encountered][A non-numeric value encountered]
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 6 and defined in ROOT/main.php:5
Stack trace:
#0 ROOT/main.php(6): f('y', 10, 6, 3)
#1 {main}
  thrown in ROOT/main.php on line 5
"#,
        ),
        (
            "skip-warnings-before-type-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function on_message($l, $m, $f, $n) { echo "[$m]"; return true; }
set_error_handler("on_message");
function f(int $a = 1, $b = APPLE_TEXT * 2, $c = APPLE_TEXT + 1, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'y');"#,
            r#"[A non-numeric value encountered][A non-numeric value encountered]
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 7 and defined in ROOT/main.php:5
Stack trace:
#0 ROOT/main.php(7): f('y', 10, 6, 3)
#1 {main}
  thrown in ROOT/main.php on line 5
"#,
        ),
        (
            "skip-wrong-default",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, int $b = WORD_TEXT, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: '1');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type int, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1, 'word', 5, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-wrong-default-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, int $b = WORD_TEXT, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: '1');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1, 'word', 5, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-undef-after-wrong-default",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, int $b = WORD_TEXT, $c = NOPE, $d = 6) { return $c; }
echo f(d: 3, a: 1);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-undef-after-wrong-default-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a = 1, int $b = WORD_TEXT, $c = NOPE, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 1);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-strict-default",
            r#"<?php
declare(strict_types=1);
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
const FIVE_TEXT = "5"; function f(int $a = 1, int $b = FIVE_TEXT, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: 1);"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(5): f(1, '5', 5, 3)
#1 {main}
  thrown in ROOT/main.php on line 4
"#,
        ),
        (
            "skip-strict-default-found",
            r#"<?php
declare(strict_types=1);
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
const FIVE_TEXT = "5"; function f(int $a = 1, int $b = FIVE_TEXT, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 1);"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type int, string given, called in ROOT/main.php on line 6 and defined in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(6): f(1, '5', 5, 3)
#1 {main}
  thrown in ROOT/main.php on line 4
"#,
        ),
        (
            "skip-later-default-waits",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b = 2 * 2, int $c = 5, $d = NOPE) { return $c; }
echo f(1, c: 'x');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #3 ($c) must be of type int, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1, 4, 'x')
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-later-default-waits-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b = 2 * 2, int $c = 5, $d = NOPE) { return $c; }
$n = 'f';
echo $n(1, c: 'x');"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #3 ($c) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1, 4, 'x')
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-later-default-in-turn",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, int $b = WORD_TEXT, int $c = NOPE) { return $c; }
echo f(1);"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type int, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-later-default-in-turn-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, int $b = WORD_TEXT, int $c = NOPE) { return $c; }
$n = 'f';
echo $n(1);"#,
            r#"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-missing-before-undef",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b, $c = NOPE, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught ArgumentCountError: f(): Argument #2 ($b) not passed in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-missing-before-undef-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b, $c = NOPE, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught ArgumentCountError: f(): Argument #2 ($b) not passed in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "skip-missing-before-undef-user",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f(int $a, $b, $c = NOPE, $d = 6) { return $c; }
echo call_user_func('f', d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught ArgumentCountError: f(): Argument #2 ($b) not passed in ROOT/main.php:3
Stack trace:
#0 [internal function]: f('x', NULL, NULL, 3)
#1 ROOT/main.php(4): call_user_func('f', d: 3, a: 'x')
#2 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}

/// A default value that fails when a call needs it, and those PHP refuses
/// when it reads the function.
#[test]
fn stop_wrong_default_values() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "def-undef",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function d($a,
 $b = 1,
 $c = NOPE
) {}
d(1);"#,
            FAILURE_EXIT_CODE,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:13
Stack trace:
#0 ROOT/main.php(15): d(1)
#1 {main}
  thrown in ROOT/main.php on line 13
"#,
        ),
        (
            "def-undef-first",
            r#"<?php
function d($a = NOPE, $b = 5, $c = 1) {
    return $c;
}
d(c: 2);"#,
            FAILURE_EXIT_CODE,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): d(NULL, NULL, 2)
#1 {main}
  thrown in ROOT/main.php on line 2
"#,
        ),
        (
            "def-undef-first-found",
            r#"<?php
function d($a = NOPE, $b = 5, $c = 1) {
    return $c;
}
$n = "d"; $n(c: 2);"#,
            FAILURE_EXIT_CODE,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): d(NULL, NULL, 2)
#1 {main}
  thrown in ROOT/main.php on line 2
"#,
        ),
        (
            "def-undef-hole",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function d($a,
 $b = [1,
  NOPE],
 $c = 1
) {}
$n = "d";
$n(1, c: 5);"#,
            FAILURE_EXIT_CODE,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:13
Stack trace:
#0 ROOT/main.php(17): d(1, NULL, 5)
#1 {main}
  thrown in ROOT/main.php on line 13
"#,
        ),
        (
            "def-zero",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function d($n = 1/0) { return $n; }
echo 1;
d();"#,
            FAILURE_EXIT_CODE,
            r"1
Fatal error: Uncaught DivisionByZeroError: Division by zero in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(13): d()
#1 {main}
  thrown in ROOT/main.php on line 11
",
        ),
        (
            "def-var",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function d($n = $x) {}"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Constant expression contains invalid operations in ROOT/main.php on line 11
Stack trace:
#0 {main}
",
        ),
        (
            "dup",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function t($a, $a = 1) {}"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Redefinition of parameter $a in ROOT/main.php on line 11
Stack trace:
#0 {main}
",
        ),
        (
            "this",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function t($this) {}"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Cannot use $this as parameter in ROOT/main.php on line 11
Stack trace:
#0 {main}
",
        ),
        (
            "args1",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function g($a, $b = 7, $c = 8) { echo func_get_arg(1), func_num_args(); echo func_get_arg(2); }
g(1, c: 3);
g(1);"#,
            FAILURE_EXIT_CODE,
            r"733
Fatal error: Uncaught ValueError: func_get_arg(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function in ROOT/main.php:11
Stack trace:
#0 ROOT/main.php(11): func_get_arg(1)
#1 ROOT/main.php(13): g(1)
#2 {main}
  thrown in ROOT/main.php on line 11
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (exit_code, output_text, ""),
        );
    }
}

/// Functions code from `eval` declares, error handlers, and `eval` that
/// calls the script's functions.
#[test]
fn stop_calls_of_arriving_functions() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "eval-few",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
eval('function e1($a, $b = 1) {}');
$n = "e1";
$n(b: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: e1(): Argument #1 ($a) not passed in ROOT/main.php(11) : eval()'d code:1
Stack trace:
#0 ROOT/main.php(13): e1(NULL, 1)
#1 {main}
  thrown in ROOT/main.php(11) : eval()'d code on line 1
",
        ),
        (
            "eval-unk",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
eval('function e1($a, $b = 1) {}');
$n = "e1";
$n(c: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $c in ROOT/main.php:13
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 13
",
        ),
        (
            "eval-unk2",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
eval("\nf(1, zz: 1);");"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught Error: Unknown named parameter $zz in ROOT/main.php(11) : eval()'d code:2
Stack trace:
#0 ROOT/main.php(11): eval()
#1 {main}
  thrown in ROOT/main.php(11) : eval()'d code on line 2
",
        ),
        (
            "eval-pos",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
eval("\nf(a: 1, 2);");"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Cannot use positional argument after named argument in ROOT/main.php(11) : eval()'d code on line 2
Stack trace:
#0 {main}
",
        ),
        (
            "eval-few2",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
eval('function e1($a, $b = 1) {}');
e1(b: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: e1(): Argument #1 ($a) not passed in ROOT/main.php(11) : eval()'d code:1
Stack trace:
#0 ROOT/main.php(12): e1(NULL, 1)
#1 {main}
  thrown in ROOT/main.php(11) : eval()'d code on line 1
",
        ),
        (
            "eval-cuf",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
eval('function e1($a, $b = 1) {}');
call_user_func("e1", b: 1);"#,
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught ArgumentCountError: e1(): Argument #1 ($a) not passed in ROOT/main.php(11) : eval()'d code:1
Stack trace:
#0 [internal function]: e1(NULL, 1)
#1 ROOT/main.php(12): call_user_func('e1', b: 1)
#2 {main}
  thrown in ROOT/main.php(11) : eval()'d code on line 1
",
        ),
        (
            "handler",
            r#"<?php
function f($a, $b = 2, $c = 3) {
    return "$a-$b-$c";
}
function late($first,
    $second,
    $third,
    $last = 9) {
    return 1;
}
function h($no, $msg, $file, $line, $extra = 5) { echo $msg, func_num_args(), $extra, "\n"; }
set_error_handler("h");
echo $undef;"#,
            0,
            r"Undefined variable $undef45
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (exit_code, output_text, ""),
        );
    }
}

/// Thousands of parameters and names, functions that call themselves with
/// no end, a default array that grows until the memory limit, names of
/// 1 MiB, and a default value nested too deep: a result or an error, never
/// a crash.
#[test]
fn survive_hostile_calls() {
    const PARAMETER_COUNT: usize = 5000;
    let list_parts = |create_part: &dyn Fn(usize) -> String| {
        (0..PARAMETER_COUNT)
            .map(create_part)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let parameter_text = list_parts(&|index| format!("$p{index} = {index}"));
    let turned_names = list_parts(&|index| {
        let turned_index = PARAMETER_COUNT - 1 - index;
        format!("p{turned_index}: {turned_index}")
    });
    check_answer(
        "many-names",
        &[(
            "main.php",
            &format!(
                "<?php\nfunction f({parameter_text}) {{ return func_num_args() . $p4999 . $p0; }}\n\
                 $n = 'f';\n\
                 echo f(), '|', f(5), '|', f(p4999: 'z'), '|', f({turned_names}), '|',\n\
                 $n(p4999: 'y'), '|', $n({turned_names}), '|', call_user_func('f', p4998: 1);"
            ),
        )],
        (
            0,
            "049990|149995|5000z0|500049990|5000y0|500049990|499949990",
            "",
        ),
    );
    // More functions with one parameter's name than a call by name tries.
    let named_functions: String = (0..3000)
        .map(|index| {
            format!("function f{index}($a, $b = {index} * 2) {{ return $a . '-' . $b; }}\n")
        })
        .collect();
    let named_calls = "$n(a: 'x'), ' ', $n(b: 1, a: 2), ' ', ".repeat(1000);
    check_answer(
        "many-named-functions",
        &[(
            "main.php",
            &format!(
                "<?php\n{named_functions}$n = 'f' . rand(2999, 2999);\necho {named_calls}'end';"
            ),
        )],
        (0, &format!("{}end", "x-5998 2-1 ".repeat(1000)), ""),
    );
    let exhausted_report = |first_frame: &str| {
        format!(
            "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 80 bytes) in ROOT/main.php on line 2\nStack trace:\n#0 {first_frame}\n#1 {{main}}\n"
        )
    };
    for (test_name, call_text, first_frame) in [
        ("endless", "f(b: [3])", "ROOT/main.php(2): f(1, Array)"),
        (
            "endless-found",
            "$n(b: [3])",
            "ROOT/main.php(2): f(1, Array)",
        ),
        (
            "endless-user",
            "call_user_func('f', b: [3])",
            "[internal function]: f(1, Array)",
        ),
    ] {
        check_answer(
            test_name,
            &[(
                "main.php",
                &format!(
                    "<?php\nfunction f($a = 1, $b = [2]) {{ $n = 'f'; return {call_text}; }}\nf();"
                ),
            )],
            (FAILURE_EXIT_CODE, &exhausted_report(first_frame), ""),
        );
    }
    check_answer(
        "growing-default",
        &[(
            "main.php",
            "<?php\nfunction f($a = [1, 2, 3], $n = 0) { while (true) { $a[] = $a; } }\nf(n: 1);",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 65568 bytes) in ROOT/main.php on line 2\nStack trace:\n#0 ROOT/main.php(3): f(Array, 1)\n#1 {main}\n",
            "",
        ),
    );
    let long_name = "n".repeat(1 << 20);
    check_answer(
        "long-name",
        &[(
            "main.php",
            &format!("<?php\nfunction f($a) {{}}\n$n = 'f';\n$n(1, {long_name}: 2);"),
        )],
        (
            FAILURE_EXIT_CODE,
            &format!(
                "\nFatal error: Uncaught Error: Unknown named parameter ${long_name} in ROOT/main.php:4\n\
                 Stack trace:\n#0 {{main}}\n  thrown in ROOT/main.php on line 4\n"
            ),
            "",
        ),
    );
    check_answer(
        "deep-default",
        &[(
            "main.php",
            &format!(
                "<?php\nfunction f($a = {}1{}) {{}}",
                "[".repeat(5000),
                "]".repeat(5000)
            ),
        )],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: not supported: nesting deeper than 1000 levels in main.php on line 2\n",
        ),
    );
}

/// What later stories bring is refused before the script runs.
#[test]
fn refuse_what_is_not_there() {
    for (test_name, script_text, refused_text) in [
        (
            "spread",
            "<?php\nf(...[1]);\nfunction f() {}",
            "\"...\" in a call",
        ),
        (
            "rest",
            "<?php\nfunction f(...$x) {}",
            "a parameter with \"...\"",
        ),
        (
            "reference",
            "<?php\nfunction f(&$x) {}",
            "a parameter by reference (\"&\")",
        ),
        (
            "type",
            "<?php\nfunction f(Store $x = null) {}",
            "the type \"Store\" (a class) of a parameter",
        ),
        (
            "wrong-own-name",
            "<?php\nfunction f() { return func_num_args(count: 1); }",
            "a wrong argument name of func_num_args()",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (
                FAILURE_EXIT_CODE,
                "",
                &format!("nphp: not supported: {refused_text} in main.php on line 2\n"),
            ),
        );
    }
}

/// A default value or a changed array that fails in a call whose body is
/// copied: PHP's messages, lines and stack traces, as of any call.
#[test]
fn stop_copied_calls() {
    for (test_name, script_text, output_text) in [
        (
            "copied-missing-constant",
            r#"<?php
function f1($a, $b = 1 + MISSING_ONE) { return $a + $b; }
echo f1(1, 2), "\n";
echo f1('some text', 4);"#,
            r"3

Fatal error: Uncaught TypeError: Unsupported operand types: string + int in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(4): f1('some text', 4)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "copied-own-line",
            r#"<?php
function f1($a,
   $b = 1 + MISSING_ONE,
   $c = 4) { return $a + $b; }
echo f1(1, 2), "\n";
echo
  f1(
  7);"#,
            r#"3

Fatal error: Uncaught Error: Undefined constant "MISSING_ONE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(7): f1(7)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "copied-divided-by-zero",
            r#"<?php
const Z = 0;
function f1($a, $b = 5 % Z) { return $a + $b; }
function f2($a) { return f1($a) + f1($a, 2); }
echo f1(1, 2), "\n";
echo f2([1]);"#,
            r"3

Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f1(Array)
#1 ROOT/main.php(6): f2(Array)
#2 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "copied-full-list",
            r#"<?php
const W = 'txt';
function f1($a, $l = W) { $l[] = $a; return $l; }
function f2($a, $l = W) { $l['x']['y'] = $a; return $l; }
function f3($l, $v) { $l[] = $v; return count($l); }
echo f3(false, 1), f3(null, 1), "\n";
echo f3([PHP_INT_MAX => 1], 5);"#,
            r"
Deprecated: Automatic conversion of false to array is deprecated in ROOT/main.php on line 5
11

Fatal error: Uncaught Error: Cannot add element to the array as the next element is already occupied in ROOT/main.php:5
Stack trace:
#0 ROOT/main.php(7): f3(Array, 5)
#1 {main}
  thrown in ROOT/main.php on line 5
",
        ),
        (
            "copied-changed-text",
            r"<?php
const W = 'txt';
function f1($a, $l = W) { $l[] = $a; return $l; }
echo f1(3);",
            r"
Fatal error: Uncaught Error: [] operator not supported for strings in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f1(3)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "copied-wrong-text",
            r#"<?php
function f1($a, $b = 'q' * 3, $c = 2) { $a[$b] = $c; return $a; }
$k = f1([], 3);
echo count($k), "\n";
$k = f1([]);"#,
            r"1

Fatal error: Uncaught TypeError: Unsupported operand types: string * int in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): f1(Array)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}

/// Calls by name whose names only a few functions have, which are called as
/// any other function when they are the ones found, and `count` with a name:
/// PHP's messages, lines and stack traces.
#[test]
fn stop_likely_calls() {
    for (test_name, script_text, output_text) in [
        (
            "likely-failing-body",
            r#"<?php
function f1($a, $b = 1) { return $a + $b; }
$n = "f1"; echo $n(b: 2, a: 3), "\n";
echo $n(b: [1], a: 3);"#,
            r"5

Fatal error: Uncaught TypeError: Unsupported operand types: int + array in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(4): f1(3, Array)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "likely-counted-number",
            r#"<?php
echo count(value: [1, 2]), "\n";
echo count(value:
 5);"#,
            r"2

Fatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, int given in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(3): count(5)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "likely-other-name",
            r#"<?php
function f1($a, $b = 1) { return $a + $b; } function f2($b) { return $b; }
$n = "f2"; echo $n(b: 2), "\n";
echo $n(b: 1,
 a: 3);"#,
            r"2

Fatal error: Uncaught Error: Unknown named parameter $a in ROOT/main.php:5
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 5
",
        ),
        (
            "likely-left-out",
            r#"<?php
function f1($a, $b = 1, $c = 2) { return $a + $b; } function f2($b, $d) { return $b; }
$n = "f1"; echo $n(1, b: 2), "\n";
echo $n(b: 1);"#,
            r"3

Fatal error: Uncaught ArgumentCountError: f1(): Argument #1 ($a) not passed in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(4): f1(NULL, 1)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "likely-failing-default",
            r#"<?php
function f1($a, $b = 5 % 0) { return $a + $b; }
$n = "f1"; echo $n(1, b: 2), "\n";
echo $n(a: 1);"#,
            r"3

Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(4): f1(1)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "likely-missing",
            r#"<?php
$n = "missing_one"; function f1($a) { return $a; }
echo $n(a: 1);"#,
            r"
Fatal error: Uncaught Error: Call to undefined function missing_one() in ROOT/main.php:3
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 3
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}

/// The default values a call leaves out before its last value are worked
/// out in order: when one fails, a stack trace shows no value for it and
/// those after it.
#[test]
fn show_left_defaults() {
    for (test_name, script_text, output_text) in [
        (
            "left-undef-before-type",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a, $b = NOPE, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-undef-before-type-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a, $b = NOPE, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-undef-before-type-user",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a, $b = NOPE, $c = 5, $d = 6) { return $c; }
echo call_user_func('f', d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 [internal function]: f('x', NULL, NULL, 3)
#1 ROOT/main.php(4): call_user_func('f', d: 3, a: 'x')
#2 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-undef-before-type-eval",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
eval('function f($a, $b = NOPE, $c = 5, $d = 6) { return $c; } echo f(d: 3, a: \'x\');');"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php(3) : eval()'d code:1
Stack trace:
#0 ROOT/main.php(3) : eval()'d code(1): f('x', NULL, NULL, 3)
#1 ROOT/main.php(3): eval()
#2 {main}
  thrown in ROOT/main.php(3) : eval()'d code on line 1
"#,
        ),
        (
            "left-first-of-two-undef",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a = 1, $b = WORD_TEXT, $c = NOPE, $d = OTHER) { return $c; }
echo f(1, d: 3);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-first-of-two-undef-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a = 1, $b = WORD_TEXT, $c = NOPE, $d = OTHER) { return $c; }
$n = 'f';
echo $n(1, d: 3);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-zero-before-type",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a = 1, $b = 1 % 0, $c = 5, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-zero-before-type-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a = 1, $b = 1 % 0, $c = 5, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-undef-after-wrong-default",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a = 1, $b = WORD_TEXT, $c = NOPE, $d = 6) { return $c; }
echo f(d: 3, a: 1);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-undef-after-wrong-default-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a = 1, $b = WORD_TEXT, $c = NOPE, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 1);"#,
            r#"
Fatal error: Uncaught Error: Undefined constant "NOPE" in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1, 'word', NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-missing-before-undef",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a, $b, $c = NOPE, $d = 6) { return $c; }
echo f(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught ArgumentCountError: f(): Argument #2 ($b) not passed in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-missing-before-undef-found",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a, $b, $c = NOPE, $d = 6) { return $c; }
$n = 'f';
echo $n(d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught ArgumentCountError: f(): Argument #2 ($b) not passed in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('x', NULL, NULL, 3)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
        (
            "left-missing-before-undef-user",
            r#"<?php
const WORD_TEXT = "word"; const APPLE_TEXT = "5 apples";
function f($a, $b, $c = NOPE, $d = 6) { return $c; }
echo call_user_func('f', d: 3, a: 'x');"#,
            r#"
Fatal error: Uncaught ArgumentCountError: f(): Argument #2 ($b) not passed in ROOT/main.php:3
Stack trace:
#0 [internal function]: f('x', NULL, NULL, 3)
#1 ROOT/main.php(4): call_user_func('f', d: 3, a: 'x')
#2 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}

/// Values that a loop keeps in the processor's registers, and steps it does
/// two at a time, still show in the stack trace of a call it copied.
#[test]
fn show_values_of_loops() {
    for (test_name, script_text, output_text) in [
        (
            "loop-list",
            r#"<?php
const BASE_NUMBER = 7;
function grow_sum($some_number, $base_number = BASE_NUMBER * 2, $number_pair = [1, 2]) {
    $number_pair[] = $some_number;
    return $some_number % (3 - $base_number + $number_pair[0] + 2 * count($number_pair)) + $base_number;
}
$total_sum = 0;
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $total_sum += grow_sum($turn_index * 3) + grow_sum($turn_index + 1, $turn_index + 5);
    echo $total_sum, "\n";
}"#,
            r#"20
45
68
91
114

Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:5
Stack trace:
#0 ROOT/main.php(9): grow_sum(6, 10)
#1 {main}
  thrown in ROOT/main.php on line 5
"#,
        ),
        (
            "loop-registers",
            r#"<?php
function divide_step($left_number, $right_number, $added_number = 1) {
    return $left_number % ($right_number - 4) + $added_number;
}
$total_sum = 0;
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $total_sum += divide_step($turn_index * 5 + 2, $turn_index + 1, added_number: $turn_index - 7);
}
echo $total_sum;"#,
            r#"
Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(7): divide_step(17, 4, -4)
#1 {main}
  thrown in ROOT/main.php on line 3
"#,
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}
