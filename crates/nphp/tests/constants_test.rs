//! Constants made while the script runs (`define`, `defined`,
//! `constant`, and a constant read by its name), epic 15 (#107), story
//! 4, in both modes: what a script prints, where nphp stops as PHP stops
//! or warns, and hostile scripts. What PHP prints for the same scripts is
//! checked in `comparison/same_output/constants.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FAILURE_EXIT_CODE: i32 = 255;

fn run_nphp_in(working_folder: &Path, argument_items: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        .current_dir(working_folder)
        .args(argument_items)
        .output()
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
                .output()
                .expect("the program runs"),
        )
    } else {
        assert!(!test_folder.join("main").exists(), "{test_name}");
        assert_eq!(interpreter_answer.output_text, "", "{test_name}");
        describe_output(compile_output)
    };
    let _ = std::fs::remove_dir_all(&test_folder);
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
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
            "1late|latelate|late\n",
            "nphp: error: undefined constant \"LOOP_STEP\" in main.php on line 8\n",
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
            255,
            "1",
            "nphp: error: undefined constant \"LIMIT_VALUE\" in main.php on line 3\n",
        ),
    );
}

#[test]
fn stop_where_php_stops() {
    for (test_name, script_text, error_text) in [
        (
            "undefined",
            "<?php\necho MISSING_NAME;",
            "error: undefined constant \"MISSING_NAME\" in main.php on line 2",
        ),
        (
            "undefined-by-name",
            "<?php\necho constant('missing');",
            "error: undefined constant \"missing\" in main.php on line 2",
        ),
        (
            "case",
            "<?php\ndefine('Foo', 1);\necho FOO;",
            "error: undefined constant \"FOO\" in main.php on line 3",
        ),
        (
            "defined-twice",
            "<?php\ndefine('FOO', 1);\ndefine('FOO', 2);",
            "error: constant FOO already defined in main.php on line 3",
        ),
        (
            "php-constant-defined",
            "<?php\ndefine('PHP_EOL', 1);",
            "error: constant PHP_EOL already defined in main.php on line 2",
        ),
        (
            "keyword-defined",
            "<?php\ndefine('true', 1);",
            "error: constant true already defined in main.php on line 2",
        ),
        (
            "class-constant-defined",
            "<?php\ndefine('A::B', 1);",
            "error: define(): Argument #1 ($constant_name) cannot be a class constant in main.php on line 2",
        ),
        (
            "class-constant",
            "<?php\necho constant('A::B');",
            "error: a class constant found by its name (\"A::B\") is not supported by nphp yet in main.php on line 2",
        ),
        (
            "namespace",
            "<?php\ndefine('space\\NAME', 1);",
            "error: a constant in a namespace (\"space\\NAME\") is not supported by nphp yet in main.php on line 2",
        ),
        (
            "php-constant-by-name",
            "<?php\necho constant('E_ALL');",
            "error: the constant E_ALL is not supported by nphp yet in main.php on line 2",
        ),
        (
            "php-constant",
            "<?php\necho PHP_EOL;",
            "not supported: the constant PHP_EOL in main.php on line 2",
        ),
        (
            "null-name",
            "<?php\ndefine(null, 1);",
            "error: define(): Passing null to parameter #1 ($constant_name) of type string is deprecated in main.php on line 2",
        ),
        (
            "null-defined",
            "<?php\necho defined(null);",
            "error: defined(): Passing null to parameter #1 ($constant_name) of type string is deprecated in main.php on line 2",
        ),
        (
            "define-count",
            "<?php\ndefine('X');",
            "error: define() expects at least 2 arguments, 1 given in main.php on line 2",
        ),
        (
            "define-third",
            "<?php\ndefine('X', 1, true);",
            "error: define() with a third value is not supported by nphp yet in main.php on line 2",
        ),
        (
            "constant-count",
            "<?php\necho constant('X', 2);",
            "error: constant() expects exactly 1 argument, 2 given in main.php on line 2",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, "", &format!("nphp: {error_text}\n")),
        );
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
            "long1",
            &format!(
                "nphp: error: undefined constant \"{}...\" in main.php on line 6\n",
                "a".repeat(100)
            ),
        ),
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
