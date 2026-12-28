//! Closures, arrow functions and functions as values, epic 19 (#129),
//! story 5, in both modes. What they give is checked against PHP in
//! `comparison/same_output/closure_*.php` and `arrow_functions.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
        std::env::temp_dir().join(format!("nphp-closure-{}-{test_name}", std::process::id()));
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

/// PHP's messages, as PHP 8.5.13 gives them, for what a closure can't do.
#[test]
fn stop_with_the_messages_of_php() {
    for (test_name, script_text, exit_code, output_text) in [
        (
            "parameter-taken-twice",
            "<?php\n$x = 1;\n$f = function ($x) use ($x) { };\n",
            255,
            "\nFatal error: Cannot use lexical variable $x as a parameter name in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
        ),
        (
            "variable-taken-twice",
            "<?php\n$f = function () use ($a, &$a) { };\n",
            255,
            "\nFatal error: Cannot use variable $a twice in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "static-taken",
            "<?php\n$f = function () use ($a) { static $b; static $a = 5; };\n",
            255,
            "\nFatal error: Duplicate declaration of static variable $a in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "arrow-piped",
            "<?php\n$a = (\n4 + 5)\n|> fn($x) => $x\n|> fn($y) => $y;\n",
            255,
            "\nFatal error: Arrow functions on the right hand side of |> must be parenthesized in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
        ),
        (
            "this-taken",
            "<?php\n$f = function () use ($this) { };\n",
            255,
            "\nFatal error: Cannot use $this as lexical variable in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "globals-taken",
            "<?php\n$f = function () use ($GLOBALS) { };\n",
            255,
            "\nFatal error: Cannot use auto-global as lexical variable in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "parameter-twice",
            "<?php\n$f = fn($a, $a) => 1;\n",
            255,
            "\nFatal error: Redefinition of parameter $a in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "too-few",
            "<?php\n$f = function ($a, $b) { };\n$g = function () use ($f) { $f(1); };\n$g();\n",
            255,
            "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function {closure:ROOT/main.php:2}(), 1 passed in ROOT/main.php on line 3 and exactly 2 expected in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): {closure:ROOT/main.php:2}(1)\n#1 ROOT/main.php(4): {closure:ROOT/main.php:3}()\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "wrong-type",
            "<?php\n$f = function (int $a) { return $a; };\necho $f(1);\n$f('q');\n",
            255,
            "1\nFatal error: Uncaught TypeError: {closure:ROOT/main.php:2}(): Argument #1 ($a) must be of type int, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(4): {closure:ROOT/main.php:2}('q')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "wrong-result",
            "<?php\n$f = fn(): int => 'x';\necho $f();\n",
            255,
            "\nFatal error: Uncaught TypeError: {closure:ROOT/main.php:2}(): Return value must be of type int, string returned in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): {closure:ROOT/main.php:2}()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "to-string",
            "<?php\n$f = fn() => 1;\necho \"$f\";\n",
            255,
            "\nFatal error: Uncaught Error: Object of class Closure could not be converted to string in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "joined",
            "<?php\n$f = fn() => 1;\n$f .= 'x';\n",
            255,
            "\nFatal error: Uncaught Error: Object of class Closure could not be converted to string in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "calculated",
            "<?php\n$f = fn() => 1;\necho $f + 1;\n",
            255,
            "\nFatal error: Uncaught TypeError: Unsupported operand types: Closure + int in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "stepped",
            "<?php\n$f = fn() => 1;\n$f++;\n",
            255,
            "\nFatal error: Uncaught TypeError: Cannot increment Closure in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "to-number",
            "<?php\n$f = fn() => 1;\necho (int) $f;\n",
            0,
            "\nWarning: Object of class Closure could not be converted to int in ROOT/main.php on line 3\n1",
        ),
        (
            "read-as-array",
            "<?php\n$f = fn() => 1;\necho isset($f['a']) ? 1 : 0;\necho $f['a'];\n",
            255,
            "\nFatal error: Uncaught Error: Cannot use object of type Closure as array in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "written-as-array",
            "<?php\n$f = fn() => 1;\n$f['a'] = 1;\n",
            255,
            "\nFatal error: Uncaught Error: Cannot use object of type Closure as array in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "key",
            "<?php\n$f = fn() => 1;\n$a = [$f => 1];\n",
            255,
            "\nFatal error: Uncaught TypeError: Cannot access offset of type Closure on array in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "counted",
            "<?php\n$f = fn() => 1;\necho count($f);\n",
            255,
            "\nFatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, Closure given in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "given-as-text",
            "<?php\nfunction take_text(string $x) { }\ntake_text(fn() => 1);\n",
            255,
            "\nFatal error: Uncaught TypeError: take_text(): Argument #1 ($x) must be of type string, Closure given, called in ROOT/main.php on line 3 and defined in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): take_text(Object(Closure))\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "not-a-closure",
            "<?php\nfunction take_closure(Closure $x) { return 'taken'; }\necho take_closure(fn() => 1), take_closure(take_closure(...));\ntake_closure('take_closure');\n",
            255,
            "takentaken\nFatal error: Uncaught TypeError: take_closure(): Argument #1 ($x) must be of type Closure, string given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(4): take_closure('take_closure')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "not-callable",
            "<?php\nfunction take_callable(?callable $x) { return 'taken'; }\necho take_callable(null), take_callable('take_callable');\ntake_callable([1, 2]);\n",
            255,
            "takentaken\nFatal error: Uncaught TypeError: take_callable(): Argument #1 ($x) must be of type ?callable, array given, called in ROOT/main.php on line 4 and defined in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(4): take_callable(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "no-such-function",
            "<?php\necho 'a';\n$f = no_such_function(...);\n",
            255,
            "a\nFatal error: Uncaught Error: Call to undefined function no_such_function() in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "pipe-by-reference",
            "<?php\nfunction change(&$a) { $a++; return $a; }\n$v = 1;\necho $v |> change(...);\n",
            255,
            "\nFatal error: Uncaught Error: change(): Argument #1 ($a) could not be passed by reference in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
        ),
        (
            "pipe-to-number",
            "<?php\n$f = 5;\necho 1 |> $f;\n",
            255,
            "\nFatal error: Uncaught Error: Value of type int is not callable in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
        ),
        (
            "pipe-too-few",
            "<?php\nfunction take_two($a, $b) { return 1; }\necho 1 |> take_two(...);\n",
            255,
            "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function take_two(), 1 passed in ROOT/main.php on line 3 and exactly 2 expected in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): take_two(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "arrow-is-not-itself",
            "<?php\n$count = fn($n) => $n < 2 ? $n : $count($n - 1);\necho $count(5);\n",
            255,
            "\nWarning: Undefined variable $count in ROOT/main.php on line 2\n\nFatal error: Uncaught Error: Value of type null is not callable in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): {closure:ROOT/main.php:2}(5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
        (
            "not-static",
            "<?php\nconst MADE = fn() => 1;\n",
            255,
            "\nFatal error: Constant expression contains invalid operations in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "takes-in-constant",
            "<?php\nconst MADE = static function () use ($a) { };\n",
            255,
            "\nFatal error: Cannot use(...) variables in constant expression in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
        ),
        (
            "stop-in-closure",
            "<?php\n$f = function () { return intdiv(1, 0); };\n$g = fn() => $f();\n$g();\n",
            255,
            "\nFatal error: Uncaught DivisionByZeroError: Division by zero in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): intdiv(1, 0)\n#1 ROOT/main.php(3): {closure:ROOT/main.php:2}()\n#2 ROOT/main.php(4): {closure:ROOT/main.php:3}()\n#3 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
    ] {
        let run_answer = run_both_modes(test_name, &[("main.php", script_text)]);
        assert_eq!(
            run_answer,
            RunAnswer {
                exit_code: Some(exit_code),
                output_text: output_text.to_string(),
                error_text: String::new(),
            },
            "{test_name}"
        );
    }
}

/// What needs classes, or `exit` as a function, says so: it runs into no
/// error of PHP's that a script would not get there.
#[test]
fn refuse_what_is_missing() {
    for (test_name, script_text, missing_text) in [
        (
            "closure-method",
            "<?php\n$f = fn() => 1;\necho call_user_func([$f, '__invoke']);\n",
            "a closure's method as a function ([$closure, 'method']) is not supported by nphp yet",
        ),
        (
            "closure-method-checked",
            "<?php\n$f = fn() => 1;\necho is_callable([$f, '__invoke']);\n",
            "a closure's method as a function ([$closure, 'method']) is not supported by nphp yet",
        ),
        (
            "exit-as-value",
            "<?php\n$f = exit(...);\n",
            "not supported: exit(...) as a value",
        ),
    ] {
        let run_answer = run_both_modes(test_name, &[("main.php", script_text)]);
        assert!(
            run_answer.error_text.contains(missing_text)
                || run_answer.output_text.contains(missing_text),
            "{test_name}: {run_answer:?}"
        );
        assert_ne!(run_answer.exit_code, Some(0), "{test_name}");
    }
}
