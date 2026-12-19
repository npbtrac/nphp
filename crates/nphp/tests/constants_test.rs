//! Constants made while the script runs (`define`, `defined`,
//! `constant`, and a constant read by its name), epic 15 (#107), story
//! 4, in both modes: what a script prints, where nphp stops as PHP stops
//! or warns, and hostile scripts. What PHP prints for the same scripts is
//! checked in `comparison/same_output/constants.php`.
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
        std::env::temp_dir().join(format!("nphp-constant-{}-{test_name}", std::process::id()));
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

/// The ticket's script, every type of value, names that differ only in
/// case, and names from every type of value.
#[test]
fn make_and_read_constants() {
    check_answer(
        "ticket",
        &[(
            "main.php",
            "<?php\n$constant_name = 'TAX_' . 'PERCENT';\ndefine($constant_name, 8);\necho TAX_PERCENT, ' ', constant($constant_name) + 1, \"\\n\";\n",
        )],
        (0, "8 9\n", ""),
    );
    check_answer(
        "value-types",
        &[(
            "main.php",
            "<?php\ndefine('I', 7); define('F', 2.5); define('S', 'x' . 'y'); define('T', true); define('B', false); define('N', null);\necho I, F * 2, S, S, T, B === false, N === null, defined('N'), \"\\n\";",
        )],
        (0, "75xyxy1111\n", ""),
    );
    check_answer(
        "case-and-names",
        &[(
            "main.php",
            "<?php\ndefine('Mixed', 1); define('MIXED', 2); define('mixed', 3);\necho Mixed, MIXED, mixed, defined('MiXeD') === false, \"\\n\";\ndefine(5, 'five'); define(1.5, 'float'); define(true, 'one'); define(false, 'empty'); define('a b', 'spaced');\necho constant(5), constant('1.5'), constant('1'), constant(''), constant('a b'), \"\\n\";",
        )],
        (0, "1231\nfivefloatoneemptyspaced\n", ""),
    );
    // `true`, `false`, `null` and PHP's own constants exist; a leading
    // `\\` is taken off by `constant` and `defined`.
    check_answer(
        "known-names",
        &[(
            "main.php",
            "<?php\ndefine('FOO', 1);\necho constant('\\FOO'), defined('\\FOO'), defined('PHP_EOL'), defined('TRUE'), constant('true') === true, constant('Null') === null, constant('\\FALSE') === false;",
        )],
        (0, "1111111", ""),
    );
}

/// Read before and after `define`, inside functions, by name, and in a
/// loop.
#[test]
fn read_constants_everywhere() {
    check_answer(
        "functions",
        &[(
            "main.php",
            "<?php\nfunction read_late() { return LATE_VALUE . '|' . constant('LATE_VALUE'); }\nfunction make_late() { define('LATE_VALUE', 'late'); }\necho defined('LATE_VALUE') === false;\nmake_late();\necho read_late(), read_late(), \"\\n\";\n$total = 0;\nfor ($i = 0; $i < 1000; $i++) { $total = $total + LOOP_STEP; if ($i == 0) { echo 'x'; } }\ndefine('LOOP_STEP', 1);",
        )],
        (
            FAILURE_EXIT_CODE,
            "1late|latelate|late\n\nFatal error: Uncaught Error: Undefined constant \"LOOP_STEP\" in ROOT/main.php:8\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 8\n",
            "",
        ),
    );
    check_answer(
        "by-name",
        &[(
            "main.php",
            "<?php\necho call_user_func('define', 'BY_CALL', 7), call_user_func('constant', 'BY_CALL'), call_user_func('defined', 'BY_CALL');\n$d = 'DEFINE';\necho $d('BY_VAR', 4), BY_VAR, function_exists('constant'), is_callable('defined');",
        )],
        (0, "1711411", ""),
    );
    check_answer(
        "included",
        &[
            ("main.php", "<?php\ninclude 'lib.php';\necho LIB_LIMIT * 2;"),
            ("lib.php", "<?php\ndefine('LIB_' . 'LIMIT', 21);\n"),
        ],
        (0, "42", ""),
    );
}

/// Where PHP throws an error or warns, nphp stops with its message;
/// where PHP works but nphp doesn't have it yet, nphp says so.
/// A small function that reads a constant is copied where it is called
/// (epic 15, story 8): the constant is still read when the call runs,
/// and stops the script where PHP stops when it doesn't exist yet.
#[test]
fn read_constants_in_copied_calls() {
    check_answer(
        "copied",
        &[(
            "main.php",
            "<?php\nfunction add_limit($v) { return $v + LIMIT_VALUE; }\ndefine('LIMIT_' . 'VALUE', 5);\n$t = 0;\nfor ($i = 0; $i < 1000; $i++) { $t = add_limit($t); }\necho $t, ' ', add_limit(0.5);",
        )],
        (0, "5000 5.5", ""),
    );
    check_answer(
        "copied-before-define",
        &[(
            "main.php",
            "<?php\nfunction read_limit($v) {\n    return $v + LIMIT_VALUE;\n}\necho 1;\necho read_limit(2);",
        )],
        (
            FAILURE_EXIT_CODE,
            "1\nFatal error: Uncaught Error: Undefined constant \"LIMIT_VALUE\" in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(6): read_limit(2)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
}

#[test]
fn stop_where_php_stops() {
    for (test_name, script_text, expected_answer) in [
        (
            "undefined",
            "<?php\necho MISSING_NAME;",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Undefined constant \"MISSING_NAME\" in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "undefined-by-name",
            "<?php\necho constant('missing');",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Undefined constant \"missing\" in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): constant('missing')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "case",
            "<?php\ndefine('Foo', 1);\necho FOO;",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Undefined constant \"FOO\" in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "defined-twice",
            "<?php\ndefine('FOO', 1);\ndefine('FOO', 2);",
            (
                0,
                "\nWarning: Constant FOO already defined, this will be an error in PHP 9 in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "php-constant-defined",
            "<?php\ndefine('PHP_EOL', 1);",
            (
                0,
                "\nWarning: Constant PHP_EOL already defined, this will be an error in PHP 9 in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "keyword-defined",
            "<?php\ndefine('true', 1);",
            (
                0,
                "\nWarning: Constant true already defined, this will be an error in PHP 9 in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "class-constant-defined",
            "<?php\ndefine('A::B', 1);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ValueError: define(): Argument #1 ($constant_name) cannot be a class constant in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): define('A::B', 1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "class-constant",
            "<?php\necho constant('A::B');",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Class \"A\" not found in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): constant('A::B')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        ("namespace", "<?php\ndefine('space\\NAME', 1);", (0, "", "")),
        (
            "php-constant-by-name",
            "<?php\necho constant('E_ALL');",
            (0, "30719", ""),
        ),
        (
            "php-constant",
            "<?php\necho PHP_VERSION;",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: the constant PHP_VERSION in main.php on line 2\n",
            ),
        ),
        (
            "null-name",
            "<?php\ndefine(null, 1);",
            (
                0,
                "\nDeprecated: define(): Passing null to parameter #1 ($constant_name) of type string is deprecated in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "null-defined",
            "<?php\necho defined(null);",
            (
                0,
                "\nDeprecated: defined(): Passing null to parameter #1 ($constant_name) of type string is deprecated in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "define-count",
            "<?php\ndefine('X');",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ArgumentCountError: define() expects at least 2 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): define('X')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "define-third",
            "<?php\ndefine('X', 1, true);",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: error: define() with a third value is not supported by nphp yet in main.php on line 2\n",
            ),
        ),
        (
            "constant-count",
            "<?php\necho constant('X', 2);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ArgumentCountError: constant() expects exactly 1 argument, 2 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): constant('X', 2)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
    ] {
        check_answer(test_name, &[("main.php", script_text)], expected_answer);
    }
}

/// A name of 1 MiB, and ten million constants: a result or an error,
/// never a crash.
#[test]
fn survive_hostile_constants() {
    check_answer(
        "huge-name",
        &[(
            "main.php",
            "<?php\n$n = 'a';\nfor ($i = 0; $i < 20; $i++) { $n = $n . $n; }\ndefine($n, 'long');\necho constant($n), defined($n . 'b') === false;\necho constant($n . 'b');",
        )],
        (
            FAILURE_EXIT_CODE,
            &format!(
                "long1\nFatal error: Uncaught Error: Undefined constant \"{}b\" in ROOT/main.php:6\n\
                 Stack trace:\n#0 ROOT/main.php(6): constant('{}...')\n#1 {{main}}\n\
                 \x20 thrown in ROOT/main.php on line 6\n",
                "a".repeat(1 << 20),
                "a".repeat(15)
            ),
            "",
        ),
    );
    // Names of 1 MiB that start as PHP's do, past the filters of
    // improvement 15.1 (#202): the level constants', PHP's numbers', and
    // true's, in any case.
    check_answer(
        "huge-like-php",
        &[(
            "main.php",
            "<?php\n$n = 'a';\nfor ($i = 0; $i < 20; $i++) { $n = $n . $n; }\necho defined('E_' . $n) + 0, defined('E_ALL' . $n) + 0, defined('PHP_INT_MAX' . $n) + 0, defined('TRUE' . $n) + 0, defined('true') + 0;\ndefine('E_' . $n, 1);\necho constant('E_' . $n), defined('e_' . $n) + 0;",
        )],
        (0, "0000110", ""),
    );
    check_answer(
        "ten-million",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 10000000; $i++) {\n    define('C' . $i, $i);\n}\necho 'done';",
        )],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: error: more than 1048576 constants made by define() in main.php on line 3\n",
        ),
    );
}
