//! Types of parameters and of returned values, and
//! `declare(strict_types=1)`, epic 19 (#129), story 2, in both modes:
//! where nphp stops or warns as PHP does, with PHP's messages, lines and
//! stack traces, what PHP refuses before the script runs, the web server,
//! and hostile scripts. The expected texts are PHP 8.5.13's own. What
//! scripts that run to their end print is checked by
//! `comparison/same_output/typed_parameters.php`, `typed_returns.php` and
//! `strict_types.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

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
        "nphp-typed-function-{}-{test_name}",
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

/// A value no conversion takes to a parameter's type: PHP's `TypeError`, on
/// the function's line, with the call's own, and the value as it was given.
#[test]
fn stop_wrong_arguments() {
    for (test_name, file_items, exit_code, output_text) in [
        (
            "copied-call",
            &[(
                "main.php",
                r#"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
echo f('5'), "\n";
echo f(
    'five'
);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"5

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 6 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(6): f('five')
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "null-given",
            &[(
                "main.php",
                r"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
f(null);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, null given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): f(NULL)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "array-given",
            &[(
                "main.php",
                r"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
f(1, [2]);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #2 ($b) must be of type ?string, array given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): f(1, Array)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "too-large-float",
            &[(
                "main.php",
                r"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
f(1e30);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, float given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): f(1.0E+30)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "text-with-end",
            &[(
                "main.php",
                r"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
f('7 apples');",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): f('7 apples')
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "by-worked-name",
            &[(
                "main.php",
                r#"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
$n = 'f';
echo $n('6', 7), "\n";
$n(b: 'x', a: true > 1 ? 'q' : 'r');"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"6

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 7 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(7): f('r', 'x')
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "by-user-function",
            &[(
                "main.php",
                r"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
call_user_func('f', 'x', 1.5);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(5): f('x', 1.5)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "converted-first",
            &[(
                "main.php",
                r"<?php
function f(int $a, string $b, array $c) {}
f('12', 5, 6);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #3 ($c) must be of type array, int given, called in ROOT/main.php on line 3 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f(12, '5', 6)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "second-in-frame",
            &[(
                "main.php",
                r#"<?php
function g(int $a) { return h($a, "$a"); }
function h(float $b, bool|array $c) { return $b . $c . k($b); }
function k(null|false|array $d) {}
g("3");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: k(): Argument #1 ($d) must be of type array|false|null, float given, called in ROOT/main.php on line 3 and defined in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(3): k(3.0)
#1 ROOT/main.php(2): h(3.0, true)
#2 ROOT/main.php(5): g(3)
#3 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "union-names",
            &[(
                "main.php",
                r"<?php
function f(string|int|null|bool|array|float $a, iterable|int $b, callable|string $c, ?callable $d) {}
f(1, 2, 3, 4);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #4 ($d) must be of type ?callable, int given, called in ROOT/main.php on line 3 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f(1, 2, '3', 4)
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "iterable-union",
            &[(
                "main.php",
                r#"<?php
function f(iterable|int|null $a) {}
f("x");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type Traversable|array|int|null, string given, called in ROOT/main.php on line 3 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f('x')
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "worked-default",
            &[(
                "main.php",
                r#"<?php
define("LATE", "text");
function f(int $a = LATE) { return $a; }
f(4);
f();"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f()
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "constant-default",
            &[(
                "main.php",
                r#"<?php
function f(int $a = MISSING_VALUE . "x") { return $a; }
const MISSING_VALUE = "v";
f();"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(4): f()
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "too-few-typed",
            &[(
                "main.php",
                r#"<?php
function f(int $a, string $b) {}
f("x");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 3 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f('x')
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "late-body",
            &[(
                "main.php",
                r#"<?php
if (rand(1, 1)) {
    function f(int $a) { return $a; }
} else {
    function f(string $a) { return $a; }
}
echo f("4"), "\n";
f("x");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"4

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 8 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(8): f('x')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "in-recursion",
            &[(
                "main.php",
                r#"<?php
function f(int $a, bool $b) { return $a ? f($a - 1, $b) : f("end", $b); }
f("2", 1);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 2 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(2): f('end', true)
#1 ROOT/main.php(2): f(0, true)
#2 ROOT/main.php(2): f(1, true)
#3 ROOT/main.php(3): f(2, true)
#4 {main}
  thrown in ROOT/main.php on line 2
",
        ),
    ] {
        check_answer(test_name, file_items, (exit_code, output_text, ""));
    }
}

/// What is lost, on the line of the function: `Deprecated`, also through an
/// error handler with types of its own.
#[test]
fn note_lossy_values() {
    for (test_name, file_items, exit_code, output_text) in [
        (
            "lossy-values",
            &[(
                "main.php",
                r#"<?php
function f(int $a) {
    return $a;
}
echo f(1.5), "\n";
echo f("2.5"), "\n";
$n = "f";
echo $n(3.5), "\n";
function g($a): int {
    return $a;
}
echo g(4.5);"#,
            )][..],
            0,
            r#"
Deprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 2
1

Deprecated: Implicit conversion from float-string "2.5" to int loses precision in ROOT/main.php on line 2
2

Deprecated: Implicit conversion from float 3.5 to int loses precision in ROOT/main.php on line 2
3

Deprecated: Implicit conversion from float 4.5 to int loses precision in ROOT/main.php on line 10
4"#,
        ),
        (
            "handled-values",
            &[(
                "main.php",
                r#"<?php
function note(string $level, string $text, $file, string $line): bool { echo "[$level $text $line]"; return true; }
set_error_handler("note");
function f(int $a) { return $a; }
echo f(1.5), f("2.5");"#,
            )][..],
            0,
            r#"[8192 Implicit conversion from float 1.5 to int loses precision 4]1[8192 Implicit conversion from float-string "2.5" to int loses precision 4]2"#,
        ),
        (
            "handler-gives-void",
            &[(
                "main.php",
                r#"<?php
function note($level, $text): void { echo $text, "\n"; }
set_error_handler("note");
echo $missing;"#,
            )][..],
            0,
            r"Undefined variable $missing
",
        ),
        (
            "end-of-wrong-type",
            &[(
                "main.php",
                r#"<?php
function end_it(int $a) { echo $a; }
register_shutdown_function("end_it", "5");
register_shutdown_function("end_it", "x");
echo "body ";"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"body 5
Fatal error: Uncaught TypeError: end_it(): Argument #1 ($a) must be of type int, string given in ROOT/main.php:2
Stack trace:
#0 [internal function]: end_it('x')
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "implicit-null",
            &[(
                "main.php",
                r"<?php
function f(int $a = null, string|int $b = null) { return $a; }
echo f(null) === null;",
            )][..],
            0,
            r"
Deprecated: f(): Implicitly marking parameter $a as nullable is deprecated, the explicit nullable type must be used instead in ROOT/main.php on line 2

Deprecated: f(): Implicitly marking parameter $b as nullable is deprecated, the explicit nullable type must be used instead in ROOT/main.php on line 2
1",
        ),
        (
            "optional-first",
            &[(
                "main.php",
                r"<?php
function f(?int $a = null, int $b = 2, $c) { return $c; }
echo f(1, 2, 3);",
            )][..],
            0,
            r"
Deprecated: f(): Optional parameter $a declared before required parameter $c is implicitly treated as a required parameter in ROOT/main.php on line 2

Deprecated: f(): Optional parameter $b declared before required parameter $c is implicitly treated as a required parameter in ROOT/main.php on line 2
3",
        ),
    ] {
        check_answer(test_name, file_items, (exit_code, output_text, ""));
    }
}

/// A returned value of a wrong type, on the `return`'s line; a function that
/// ends with none, and one with `never` that returns.
#[test]
fn stop_wrong_returns() {
    for (test_name, file_items, exit_code, output_text) in [
        (
            "wrong-return",
            &[(
                "main.php",
                r#"<?php
function f($a): int {
    if ($a) {
        return $a;
    }
    return 0;
}
echo f(0), f("3"), "\n";
f("x");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"03

Fatal error: Uncaught TypeError: f(): Return value must be of type int, string returned in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(9): f('x')
#1 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "no-return",
            &[(
                "main.php",
                r"<?php
function f($a): int {
    if ($a) { return 1; }
}
echo f(1);
f(0);",
            )][..],
            FAILURE_EXIT_CODE,
            r"1
Fatal error: Uncaught TypeError: f(): Return value must be of type int, none returned in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(6): f(0)
#1 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "no-return-maybe",
            &[(
                "main.php",
                r"<?php
function f(): ?int { }
f();",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Return value must be of type ?int, none returned in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f()
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "returns-from-never",
            &[(
                "main.php",
                r#"<?php
function f($a): never {
    echo $a;
}
f("in ");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"in 
Fatal error: Uncaught TypeError: f(): never-returning function must not implicitly return in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(5): f('in ')
#1 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "never-by-name",
            &[(
                "main.php",
                r#"<?php
function f(): never { }
$n = "f";
$n();"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): never-returning function must not implicitly return in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(4): f()
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "array-for-text",
            &[(
                "main.php",
                r"<?php
function f(): string|int { return [1]; }
echo f();",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Return value must be of type string|int, array returned in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f()
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "wrong-callable",
            &[(
                "main.php",
                r#"<?php
function f(): callable { return "no_such_function"; }
f();"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Return value must be of type callable, string returned in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): f()
#1 {main}
  thrown in ROOT/main.php on line 2
",
        ),
    ] {
        check_answer(test_name, file_items, (exit_code, output_text, ""));
    }
}

/// `declare(strict_types=1)`: nothing is converted but a whole number to a
/// float, for nphp's own functions too; the file of the call decides, and
/// for a returned value the file of the function.
#[test]
fn stop_under_strict_types() {
    for (test_name, file_items, exit_code, output_text) in [
        (
            "strict-argument",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
function f(int $a, ?string $b = null) {
    return $a;
}
echo f(5), "\n";
f('5');"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"5

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 7 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(7): f('5')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-float",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
function f(float $a): float { return $a; }
echo f(5) / 2, "\n";
f("5");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"2.5

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type float, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f('5')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-lossy",
            &[(
                "main.php",
                r"<?php
declare(strict_types=1);
function f(int $a, ?string $b = null) {
    return $a;
}
f(5.0);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, float given, called in ROOT/main.php on line 6 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(6): f(5.0)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-bool",
            &[(
                "main.php",
                r"<?php
declare(strict_types=1);
function f(bool $a) {}
f(1);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type bool, int given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): f(1)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-union",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
function f(int|string $a) { return $a; }
echo f("a"), f(2);
f(1.0);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"a2
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type string|int, float given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1.0)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-return",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
function f($a): string { return $a; }
echo f("a");
echo f(1);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"a
Fatal error: Uncaught TypeError: f(): Return value must be of type string, int returned in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(5): f(1)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-by-name",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
function f(int $a, ?string $b = null) {
    return $a;
}
$n = "f";
echo $n(1);
$n("1");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"1
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 8 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(8): f('1')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-user-function",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
function f(int $a, ?string $b = null) {
    return $a;
}
echo call_user_func("f", "5");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 6 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(6): f('5')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-own-function",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
echo rand(3, 3), "\n";
echo rand("3", 3);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"3

Fatal error: Uncaught TypeError: rand(): Argument #1 ($min) must be of type int, string given in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(4): rand('3', 3)
#1 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "strict-own-lossy",
            &[(
                "main.php",
                r"<?php
declare(strict_types=1);
echo function_exists(5);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: function_exists(): Argument #1 ($function) must be of type string, int given in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(3): function_exists(5)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-define",
            &[(
                "main.php",
                r"<?php
declare(strict_types=1);
define(5, 1);",
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: define(): Argument #1 ($constant_name) must be of type string, int given in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(3): define(5, 1)
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-count",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
echo count([1, 2], "1");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Uncaught TypeError: count(): Argument #2 ($mode) must be of type int, string given in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(3): count(Array, '1')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-setting",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
echo ini_set("memory_limit", 1 << 28), "\n";
set_time_limit("5");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"128M

Fatal error: Uncaught TypeError: set_time_limit(): Argument #1 ($seconds) must be of type int, string given in ROOT/main.php:4
Stack trace:
#0 ROOT/main.php(4): set_time_limit('5')
#1 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "strict-own-name",
            &[(
                "main.php",
                r#"<?php
declare(strict_types=1);
$n = "rand";
echo $n(1, 1);
$n(1, "1");"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"1
Fatal error: Uncaught TypeError: rand(): Argument #2 ($max) must be of type int, string given in ROOT/main.php:5
Stack trace:
#0 ROOT/main.php(5): rand(1, '1')
#1 {main}
  thrown in ROOT/main.php on line 5
",
        ),
        (
            "strict-file",
            &[
                (
                    "main.php",
                    r#"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
include 'other.inc';
echo f('5'), "\n";
call_strictly('6');"#,
                ),
                (
                    "other.inc",
                    r"<?php
declare(strict_types=1);
function call_strictly($a) { return f($a); }
",
                ),
            ][..],
            FAILURE_EXIT_CODE,
            r"5

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/other.inc on line 3 and defined in ROOT/main.php:2
Stack trace:
#0 ROOT/other.inc(3): f('6')
#1 ROOT/main.php(7): call_strictly('6')
#2 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "loose-file",
            &[
                (
                    "main.php",
                    r#"<?php
declare(strict_types=1);
function f(int $a, ?string $b = null) {
    return $a;
}
include 'other.inc';
echo call_loosely('5'), "\n";
echo give_loosely('6'), "\n";
f('7');"#,
                ),
                (
                    "other.inc",
                    r"<?php
function call_loosely($a) { return f($a); }
function give_loosely($a): int { return $a; }
",
                ),
            ][..],
            FAILURE_EXIT_CODE,
            r"5
6

Fatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 9 and defined in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(9): f('7')
#1 {main}
  thrown in ROOT/main.php on line 3
",
        ),
        (
            "strict-eval",
            &[(
                "main.php",
                r#"<?php
function f(int $a, ?string $b = null) {
    return $a;
}
eval('declare(strict_types=1); echo f(3);');
eval('echo f("4");');
eval('declare(strict_types=1); function g(int $a) {} g("5");');"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"34
Fatal error: Uncaught TypeError: g(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php(7) : eval()'d code on line 1 and defined in ROOT/main.php(7) : eval()'d code:1
Stack trace:
#0 ROOT/main.php(7) : eval()'d code(1): g('5')
#1 ROOT/main.php(7): eval()
#2 {main}
  thrown in ROOT/main.php(7) : eval()'d code on line 1
",
        ),
    ] {
        check_answer(test_name, file_items, (exit_code, output_text, ""));
    }
}

/// What PHP refuses before the script runs, each on its line.
#[test]
fn refuse_wrong_types() {
    for (test_name, file_items, exit_code, output_text) in [
        (
            "twice-int",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(int|string|INT $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Duplicate type int is redundant in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "twice-bool",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(bool|false $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Duplicate type false is redundant in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "both-truths",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(true|false $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Type contains both true and false, bool must be used instead in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "maybe-mixed",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(?mixed $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Type mixed cannot be marked as nullable since mixed already includes null in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "mixed-union",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(mixed|int $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Type mixed can only be used as a standalone type in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "void-parameter",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(void $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: void cannot be used as a parameter type in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "never-parameter",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(never $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: never cannot be used as a parameter type in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "void-union",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): void|int {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Void can only be used as a standalone type in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "maybe-void",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): ?void {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Void can only be used as a standalone type in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "maybe-null",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(?null $a) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: null cannot be marked as nullable in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "wrong-default",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(
    int $a = "5"
) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Cannot use string as default value for parameter $a of type int in ROOT/main.php on line 4
Stack trace:
#0 {main}
",
        ),
        (
            "null-in-union",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(int|string $a = 1.5) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Cannot use float as default value for parameter $a of type string|int in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "float-for-int",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(int $a = 1.0) {}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: Cannot use float as default value for parameter $a of type int in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "value-from-void",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): void {
    return 1;
}"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: A void function must not return a value in ROOT/main.php on line 4
Stack trace:
#0 {main}
",
        ),
        (
            "null-from-void",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): void { return null; }"#,
            )][..],
            FAILURE_EXIT_CODE,
            r#"
Fatal error: A void function must not return a value (did you mean "return;" instead of "return null;"?) in ROOT/main.php on line 3
Stack trace:
#0 {main}
"#,
        ),
        (
            "return-in-never",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): never { return; }"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: A never-returning function must not return in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "empty-return",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): int { return; }"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: A function with return type must return a value in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "empty-maybe-return",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
function f(): ?int { return; }"#,
            )][..],
            FAILURE_EXIT_CODE,
            r#"
Fatal error: A function with return type must return a value (did you mean "return null;" instead of "return;"?) in ROOT/main.php on line 3
Stack trace:
#0 {main}
"#,
        ),
        (
            "late-declare",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
declare(strict_types=1);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: strict_types declaration must be the very first statement in the script in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
        (
            "wrong-declare-value",
            &[(
                "main.php",
                r#"<?php
echo "never seen";
declare(strict_types=2);"#,
            )][..],
            FAILURE_EXIT_CODE,
            r"
Fatal error: strict_types declaration must be the very first statement in the script in ROOT/main.php on line 3
Stack trace:
#0 {main}
",
        ),
    ] {
        check_answer(test_name, file_items, (exit_code, output_text, ""));
    }
}
/// nphp's own syntax error, and what later stories bring.
#[test]
fn refuse_other_types() {
    for (test_name, type_text, error_text) in [
        (
            "maybe-union",
            "?int|string",
            "syntax error: unexpected \"|\", expecting a variable",
        ),
        (
            "class-type",
            "?\\Shop\\Store",
            "not supported: the type \"\\Shop\\Store\" (a class) of a parameter",
        ),
        (
            "typed-rest",
            "int ...",
            "not supported: a type of a parameter with \"...\"",
        ),
    ] {
        check_answer(
            test_name,
            &[(
                "main.php",
                &format!("<?php\nfunction f({type_text} $a) {{}}"),
            )],
            (
                FAILURE_EXIT_CODE,
                "",
                &format!("nphp: {error_text} in main.php on line 2\n"),
            ),
        );
    }
}

/// A compiled program that serves requests: each starts again with the
/// file's own strictness, and one that stops leaves the next one alone.
#[test]
fn check_types_for_each_request() {
    let test_folder = create_test_folder("server");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php\ndeclare(strict_types=1);\ninclude 'loose.inc';\n\
         function f(int $a): float { return $a; }\n\
         echo f(rand(4, 4)) / 8, ' ', call_loosely('6'), ' ';\nf('7');",
    )
    .expect("test file");
    std::fs::write(
        test_folder.join("loose.inc"),
        "<?php\nfunction call_loosely($a) { return f($a) + 0.5; }\n",
    )
    .expect("test file");
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "server"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let server_port = TcpListener::bind("127.0.0.1:0")
        .and_then(|port_listener| port_listener.local_addr())
        .expect("a free port")
        .port();
    let mut server_process = Command::new(test_folder.join("server"))
        .current_dir(&test_folder)
        .args(["--http", &format!("127.0.0.1:{server_port}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server starts");
    let answer_items = [(); 3].map(|()| send_http_get(server_port));
    // The master stops its workers when it is asked to end.
    let stop_status = Command::new("sh")
        .args(["-c", &format!("kill {}", server_process.id())])
        .status();
    if !stop_status.is_ok_and(|exit_status| exit_status.success()) {
        let _ = server_process.kill();
    }
    let _ = server_process.wait();
    let _ = std::fs::remove_dir_all(&test_folder);
    for answer_text in answer_items {
        let answer_text = answer_text.expect("an answer");
        assert!(
            answer_text.contains("0.5 6.5 ")
                && answer_text
                    .contains("TypeError: f(): Argument #1 ($a) must be of type int, string given"),
            "{answer_text}"
        );
    }
}

/// The server's answer to `GET /main.php`, once it takes connections;
/// `None` when it takes none for ten seconds.
fn send_http_get(server_port: u16) -> Option<String> {
    let start_time = Instant::now();
    let mut server_stream = loop {
        match TcpStream::connect(("127.0.0.1", server_port)) {
            Ok(server_stream) => break server_stream,
            Err(_) if start_time.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    };
    server_stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    server_stream
        .write_all(b"GET /main.php HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .ok()?;
    let mut answer_bytes = Vec::new();
    let _ = server_stream.read_to_end(&mut answer_bytes);
    Some(String::from_utf8_lossy(&answer_bytes).into_owned())
}

/// Thousands of typed parameters, functions, calls and members of one
/// type, long strings of digits, and typed functions that call themselves
/// with no end: a result or PHP's error, never a crash.
#[test]
fn survive_hostile_types() {
    const ITEM_COUNT: usize = 5000;
    let join_parts = |create_part: &dyn Fn(usize) -> String, between_text: &str| {
        (0..ITEM_COUNT)
            .map(create_part)
            .collect::<Vec<_>>()
            .join(between_text)
    };
    let parameter_text = join_parts(
        &|index| format!("int|string|null $p{index} = {index}"),
        ", ",
    );
    let value_text = join_parts(&|index| format!("{index}.0"), ", ");
    check_answer(
        "many-parameters",
        &[(
            "main.php",
            &format!(
                "<?php\nfunction f({parameter_text}): int {{ return $p4999 . $p1; }}\n\
                 $n = 'f';\necho f(), ' ', f({value_text}), ' ', $n(p1: true), ' ', call_user_func('f', {value_text});"
            ),
        )],
        (0, "49991 49991 49991 49991", ""),
    );
    let function_text = join_parts(
        &|index| format!("function f{index}(int $a, ?float $b = 1): string {{ return $a; }}"),
        "\n",
    );
    let call_text = join_parts(&|index| format!("f{index}('{index}', '2')"), ", ");
    check_answer(
        "many-functions",
        &[(
            "main.php",
            &format!("<?php\n{function_text}\necho {call_text};"),
        )],
        (0, &join_parts(&|index| index.to_string(), ""), ""),
    );
    check_answer(
        "many-members",
        &[(
            "main.php",
            &format!("<?php\nfunction f({}int $a) {{}}", "int|".repeat(200_000)),
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Duplicate type int is redundant in ROOT/main.php on line 2\n\
             Stack trace:\n#0 {main}\n",
            "",
        ),
    );
    let digit_text = "0".repeat(1 << 20) + "12";
    check_answer(
        "long-digits",
        &[(
            "main.php",
            &format!(
                "<?php\nfunction f(int $a) {{ return $a; }}\n$d = '{digit_text}';\n\
                 echo f($d), ' ', f(\"$d.0\"), \"\\n\";\nf($d . 'x');"
            ),
        )],
        (
            FAILURE_EXIT_CODE,
            "12 12\n\nFatal error: Uncaught TypeError: f(): Argument #1 ($a) must be of type \
             int, string given, called in ROOT/main.php on line 5 and defined in ROOT/main.php:2\n\
             Stack trace:\n#0 ROOT/main.php(5): f('000000000000000...')\n#1 {main}\n  \
             thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    for call_text in ["f('5')", "$n('5')", "call_user_func('f', '5')"] {
        let run_answer = run_both_modes(
            "endless-typed",
            &[(
                "main.php",
                &format!(
                    "<?php\nfunction f(int $a): int {{ $n = 'f'; return {call_text}; }}\nf(1);"
                ),
            )],
        );
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
        assert!(
            run_answer
                .output_text
                .starts_with("\nFatal error: Allowed memory size of 134217728 bytes exhausted"),
            "{call_text}: {}",
            run_answer.output_text
        );
    }
}

/// `call_user_func_array` with its values in another order than PHP's, by
/// their names: PHP makes the call itself, so its rules for a value's type
/// are never those of a strict file.
#[test]
fn take_turned_names() {
    check_answer(
        "turned-names",
        &[(
            "main.php",
            "<?php\ndeclare(strict_types=1);\nfunction add_one(int $a) { return $a + 1; }\n\
             echo call_user_func_array(args: ['1'], callback: 'add_one');\n\
             $n = 'call_user_func_array'; echo $n(args: ['2'], callback: 'add_one');",
        )],
        (0, "23", ""),
    );
}
