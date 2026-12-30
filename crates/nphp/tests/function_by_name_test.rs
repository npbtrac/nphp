//! A function found by its name (`$name(...)`, `call_user_func`,
//! `function_exists`, `is_callable`) and the values of a call
//! (`func_num_args`, `func_get_arg`), epic 15 (#107), story 3, in both
//! modes: what a script prints, where nphp stops as PHP stops, and
//! hostile scripts. What PHP prints for the same scripts is checked in
//! `comparison/same_output/function_by_name.php`.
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
        "nphp-function-name-{}-{test_name}",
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

/// The ticket's script, names in any case and with a leading `\`,
/// `rand` and nphp's other functions by name.
#[test]
fn call_functions_by_name() {
    check_answer(
        "ticket",
        &[(
            "main.php",
            "<?php\nfunction add_tax($net_price, $tax_percent) {\n    return $net_price + $net_price * $tax_percent / 100;\n}\n$function_name = 'add_tax';\necho $function_name(100, 8), ' ', call_user_func('add_tax', 200, 5), \"\\n\";\nif (function_exists($function_name)) {\n    echo 'found', \"\\n\";\n}\n",
        )],
        (0, "108 210\nfound\n", ""),
    );
    check_answer(
        "case-and-slash",
        &[(
            "main.php",
            "<?php\nfunction Join_Words($a, $b) { return $a . '-' . $b; }\n$f = 'JOIN_words';\n$g = '\\join_words';\necho $f('a', 'b'), $g('c', 'd'), call_user_func('\\JOIN_WORDS', 'e', 'f');",
        )],
        (0, "a-bc-de-f", ""),
    );
    check_answer(
        "own-functions",
        &[(
            "main.php",
            "<?php\n$r = 'RAND';\necho $r(4, 4), call_user_func('rand', '7', 7), call_user_func('call_user_func', 'rand', 2, 2);\n$e = 'function_exists';\necho $e('rand'), $e('\\rand'), $e('\\\\\\\\rand') === false, $e('nope') === false, $e(5) === false;\necho is_callable('Function_Exists'), is_callable(5) === false, is_callable(null) === false, call_user_func('is_callable', 'call_user_func'), function_exists('func_get_arg');",
        )],
        (0, "4721111111111", ""),
    );
    // A function that calls itself by its name.
    check_answer(
        "recursion",
        &[(
            "main.php",
            "<?php\nfunction sum_down($k) { if ($k == 0) { return 0; } $f = 'sum_down'; return $k + $f($k - 1); }\necho sum_down(1000);",
        )],
        (0, "500500", ""),
    );
}

/// An included file's function is found once its `include` has run.
/// A loop that calls by name: the same name many times, names that
/// change, the same function in another case, and a name that is found
/// only once its file is included (epic 15, story 8: a call by name
/// remembers the last name it found).
#[test]
fn call_changing_names_in_a_loop() {
    check_answer(
        "changing",
        &[
            (
                "main.php",
                "<?php\nfunction add_one($v) { return $v + 1; }\nfunction add_two($v) { return $v + 2; }\n$t = 0;\nfor ($i = 0; $i < 300; $i++) {\n    $name = 'add_one';\n    if ($i % 3 == 0) { $name = 'add_two'; }\n    $t = $name($t);\n}\n$upper = 'ADD_TWO';\necho $t, ' ', $upper($t), ' ', call_user_func('add_one', 1);\n$late = 'late_function';\nif (!function_exists($late)) { echo ' none'; }\ninclude 'late.php';\necho ' ', $late();",
            ),
            (
                "late.php",
                "<?php function late_function() { return 'late'; }",
            ),
        ],
        (0, "400 402 2 none late", ""),
    );
}

#[test]
fn find_included_functions() {
    check_answer(
        "included",
        &[
            (
                "main.php",
                "<?php\necho function_exists('lib_fn') === false, \"\\n\";\ninclude 'lib.php';\n$f = 'LIB_FN';\necho function_exists('lib_fn'), ' ', $f('x'), ' ', call_user_func('lib_fn', 'y'), \"\\n\";",
            ),
            (
                "lib.php",
                "<?php\nfunction lib_fn($a) { return 'lib:' . $a; }\n",
            ),
        ],
        (0, "1\n1 lib:x lib:y\n", ""),
    );
    check_answer(
        "before-include",
        &[
            (
                "main.php",
                "<?php\necho 'a';\n$f = 'lib_fn';\n$f(1);\ninclude 'lib.php';",
            ),
            ("lib.php", "<?php\nfunction lib_fn($a) { return $a; }\n"),
        ],
        (
            FAILURE_EXIT_CODE,
            "a\nFatal error: Uncaught Error: Call to undefined function lib_fn() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
}

/// `func_num_args` and `func_get_arg` with fewer values than parameters
/// can't be, as many, and more; from a plain call and by name.
#[test]
fn read_values_of_a_call() {
    check_answer(
        "values-plain",
        &[(
            "main.php",
            "<?php\nfunction list_values($first) {\n    $first = 'changed';\n    $out = func_num_args() . ':';\n    $i = 0;\n    while ($i < func_num_args()) { $out = $out . func_get_arg($i) . ','; $i++; }\n    return $out;\n}\n$f = 'list_values';\necho list_values(1), ' ', list_values('a' . 'b', 2.5, true, null), ' ', call_user_func('list_values', 'c', 'd'), ' ', $f('e', 'f', 'g'), \"\\n\";\nfunction no_values() { return func_num_args(); }\necho no_values(), no_values(1, 2), func_get_arg_twice(5, 6);\nfunction func_get_arg_twice($a) { return func_get_arg('1') + func_get_arg(0); }",
        )],
        (
            0,
            "1:changed, 4:changed,2.5,1,, 2:changed,d, 3:changed,f,g,\n0211",
            "",
        ),
    );
}

/// Where PHP throws an error, nphp stops with its message; where PHP
/// works but nphp doesn't have it yet, nphp says so.
#[test]
fn stop_where_php_stops() {
    for (test_name, script_text, expected_answer) in [
        (
            "not-callable",
            "<?php\n$f = 5;\n$f(1);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Value of type int is not callable in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "undefined",
            "<?php\n$f = '\\Missing_Fn';\n$f();",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Call to undefined function \\Missing_Fn() in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "missing-callback",
            "<?php\ncall_user_func('nope_fn', 1);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught TypeError: call_user_func(): Argument #1 ($callback) must be a valid callback, function \"nope_fn\" not found or invalid function name in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "no-callback",
            "<?php\ncall_user_func(4);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught TypeError: call_user_func(): Argument #1 ($callback) must be a valid callback, no array or string given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "php-function",
            "<?php\n$f = 'serialize';\necho $f('abc');",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: error: the function serialize() is not supported by nphp yet in main.php on line 3\n",
            ),
        ),
        (
            "exists-php",
            "<?php\necho function_exists('strlen');",
            // PHP has it: a script that asks must not declare its own.
            (0, "1", ""),
        ),
        (
            "method",
            "<?php\n$f = 'A::b';\n$f();",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Class \"A\" not found in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "dynamic",
            "<?php\nfunction g() { $f = 'func_num_args'; return $f(); }\necho g();",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Cannot call func_num_args() dynamically in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): func_num_args()\n#1 ROOT/main.php(3): g()\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "indirect",
            "<?php\nfunction g() { return call_user_func('func_get_arg', 0); }\necho g(1);",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: error: func_get_arg() called by call_user_func() is not supported by nphp yet in main.php on line 2\n",
            ),
        ),
        (
            "no-context",
            "<?php\necho func_num_args();",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: func_num_args() must be called from a function context in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): func_num_args()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "past-end",
            "<?php\nfunction g($a) { return func_get_arg(3); }\necho g(1);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ValueError: func_get_arg(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): func_get_arg(3)\n#1 ROOT/main.php(3): g(1)\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "below-zero",
            "<?php\nfunction g($a) { return func_get_arg(-1); }\necho g(1);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ValueError: func_get_arg(): Argument #1 ($position) must be greater than or equal to 0 in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): func_get_arg(-1)\n#1 ROOT/main.php(3): g(1)\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "too-few",
            "<?php\nfunction g($a, $b) { return 1; }\n$f = 'g';\necho $f(1);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function g(), 1 passed in ROOT/main.php on line 4 and exactly 2 expected in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(4): g(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "rand-count",
            "<?php\necho call_user_func('rand', 1, 2, 3);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ArgumentCountError: rand() expects exactly 2 arguments, 3 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): rand(1, 2, 3)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "exists-count",
            "<?php\necho call_user_func('function_exists');",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ArgumentCountError: function_exists() expects exactly 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): function_exists()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "exists-null",
            "<?php\necho function_exists(null);",
            (
                0,
                "\nDeprecated: function_exists(): Passing null to parameter #1 ($function) of type string is deprecated in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "rand-text",
            "<?php\n$f = 'rand';\necho $f('x', 3);",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught TypeError: rand(): Argument #1 ($min) must be of type int, string given in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(3): rand('x', 3)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "unset-name",
            "<?php\n$g();",
            (
                FAILURE_EXIT_CODE,
                "\nWarning: Undefined variable $g in ROOT/main.php on line 2\n\nFatal error: Uncaught Error: Value of type null is not callable in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
    ] {
        check_answer(test_name, &[("main.php", script_text)], expected_answer);
    }
}

/// A name of 1 MiB, a function that calls itself by name with no end,
/// a huge position, and a hundred thousand values past the parameters:
/// a result or an error, never a crash.
#[test]
fn survive_hostile_calls() {
    check_answer(
        "huge-name",
        &[(
            "main.php",
            "<?php\n$n = 'a';\nfor ($i = 0; $i < 20; $i++) { $n = $n . $n; }\necho function_exists($n) === false;\n$n();",
        )],
        (
            FAILURE_EXIT_CODE,
            &format!(
                "1\nFatal error: Uncaught Error: Call to undefined function {}() in ROOT/main.php:5\n\
                 Stack trace:\n#0 {{main}}\n  thrown in ROOT/main.php on line 5\n",
                "a".repeat(1 << 20)
            ),
            "",
        ),
    );
    check_answer(
        "endless",
        &[(
            "main.php",
            "<?php\nfunction recurse_by_name() { $f = 'recurse_by_name'; return call_user_func($f); }\necho recurse_by_name();",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 80 bytes) in ROOT/main.php on line 2\nStack trace:\n#0 ROOT/main.php(2): recurse_by_name()\n#1 {main}\n",
            "",
        ),
    );
    check_answer(
        "huge-position",
        &[(
            "main.php",
            "<?php\nfunction g($a) { return func_get_arg(1000000000000000000); }\necho g(1, 2);",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ValueError: func_get_arg(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): func_get_arg(1000000000000000000)\n#1 ROOT/main.php(3): g(1, 2)\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    let many_values = (0..100_000)
        .map(|value_index| value_index.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let many_script = format!(
        "<?php\nfunction count_all() {{ return func_num_args() . ':' . func_get_arg(func_num_args() - 1); }}\n$f = 'count_all';\necho count_all({many_values}), ' ', $f({many_values});"
    );
    check_answer(
        "many-values",
        &[("main.php", &many_script)],
        (0, "100000:99999 100000:99999", ""),
    );
}

/// More names than are kept (8), in two cases and with a leading `\\`,
/// long names that differ only at their end, a function code from
/// `eval` declares once names are kept, `func_num_args` and
/// `func_get_arg` of a position written in the script (a parameter
/// `unset`, a value past the parameters, then one past the values),
/// and two steps of arithmetic and a known comparison, which run as one
/// step each: what PHP 8.5 prints.
#[test]
fn keep_names_found_by_calls() {
    check_answer(
        "kept-names",
        &[(
            "main.php",
            r#"<?php
function f_0($v) { return $v; }
function f_1($v) { return $v + 1; }
function f_2($v) { return $v + 2; }
function f_3($v) { return $v + 3; }
function f_4($v) { return $v + 4; }
function f_5($v) { return $v + 5; }
function f_6($v) { return $v + 6; }
function f_7($v) { return $v + 7; }
function f_8($v) { return $v + 8; }
function f_9($v) { return $v + 9; }
function f_10($v) { return $v + 10; }
function long_function_name_number_1($v) { return $v * 10; }
function long_function_name_number_2($v) { return $v * 20; }
$total = 0;
for ($i = 0; $i < 60; $i++) {
    $n = $i % 11;
    $name = 'f_' . $n;
    $upper = 'F_' . $n;
    $total += $name($i) + call_user_func($upper, 1) + call_user_func('\\' . $name, 2);
    $long = 'long_function_name_number_' . ($i % 2 + 1);
    $total += $long(1) + call_user_func('LONG_FUNCTION_NAME_NUMBER_' . ($i % 2 + 1), 1);
    if ($i === 30) {
        eval('function f_late($v) { return -$v; }');
    }
    if ($i > 30) {
        $late = 'F_LATE';
        $total += $late(1);
    }
}
echo $total, "\n";
function count_values($first) {
    unset($first);
    return func_num_args() . ':' . (func_get_arg(0) === null ? 'null' : 'set') . ':' . func_get_arg(2);
}
for ($i = 0; $i < 3; $i++) {
    echo count_values(5, 6, 7 + $i), "\n";
}
$big = 9223372036854775807;
$fits = 5;
for ($i = 0; $i < 2; $i++) {
    $over = $big + 1 - 1;
    $under = $fits * 3 - 2;
    echo $over, ' ', $under, "\n";
    $path = '/a';
    if ($path === '/a') { echo "same\n"; }
    $path = '/b';
    if ($path !== '/a') { echo "differ\n"; }
}
function short_count($first) {
    return func_get_arg(1);
}
echo short_count(1), "\n";
"#,
        )],
        (
            FAILURE_EXIT_CODE,
            r#"4576
3:null:7
3:null:8
3:null:9
9.2233720368548E+18 13
same
differ
9.2233720368548E+18 13
same
differ

Fatal error: Uncaught ValueError: func_get_arg(): Argument #1 ($position) must be less than the number of the arguments passed to the currently executed function in ROOT/main.php:51
Stack trace:
#0 ROOT/main.php(51): func_get_arg(1)
#1 ROOT/main.php(53): short_count(1)
#2 {main}
  thrown in ROOT/main.php on line 51
"#,
            "",
        ),
    );
}

/// Only a program whose script finds functions by name carries the
/// runtime's piece for names.
#[test]
fn carry_the_piece_only_when_needed() {
    let test_folder = create_test_folder("program-headers");
    std::fs::write(
        test_folder.join("plain.php"),
        "<?php function f($a) { return $a; } echo f(1);",
    )
    .expect("test file");
    std::fs::write(
        test_folder.join("named.php"),
        "<?php function f($a) { return $a; } echo call_user_func('f', 1);",
    )
    .expect("test file");
    std::fs::write(
        test_folder.join("found.php"),
        "<?php function f($a) { return $a; } $n = 'f'; echo $n(1);",
    )
    .expect("test file");
    let mut header_counts = Vec::new();
    for script_name in ["plain", "named", "found"] {
        let compile_output = run_nphp_in(
            &test_folder,
            &["compile", &format!("{script_name}.php"), "-o", script_name],
        );
        assert!(compile_output.status.success(), "{compile_output:?}");
        let program_bytes = std::fs::read(test_folder.join(script_name)).expect("the program");
        // e_phnum, at offset 56 of the ELF header.
        header_counts.push(u16::from_le_bytes([program_bytes[56], program_bytes[57]]));
    }
    let _ = std::fs::remove_dir_all(&test_folder);
    // The constant data of a piece and its code have a header each. The
    // second program has the pieces for the functions on numbers, on arrays
    // and on strings too, which a name may be of, and a name in a variable could
    // be one of an extension's: here `Core`'s and `ctype`'s, whose pieces
    // come too (dev-docs/10-extensions.md).
    assert_eq!(header_counts, [5, 13, 17]);
}

/// Compiled programs keep the functions the last 8 calls by name found:
/// 10 names in turn, other cases and a leading `\\`, names of 32 and 33
/// bytes, `function_exists` of a name that is not found until `eval`
/// declares it. The output is PHP 8.5's.
#[test]
fn keep_names_in_compiled_programs() {
    check_answer(
        "compiled-kept-names",
        &[(
            "main.php",
            r#"<?php
function f_0() { return 0; } function f_1() { return 1; } function f_2() { return 2; }
function f_3() { return 3; } function f_4() { return 4; } function f_5() { return 5; }
function f_6() { return 6; } function f_7() { return 7; } function f_8() { return 8; }
function f_9() { return 9; }
function name_of_exactly_thirty_two_bytes() { return 32; }
function name_of_exactly_thirty_three_bytes() { return 33; }
$total = 0;
for ($turn = 0; $turn < 40; $turn++) {
    $number = $turn % 10;
    $name = 'f_' . $number;
    $total += $name() + call_user_func('F_' . $number);
    if (function_exists('\\f_' . $number) && is_callable($name)) {
        $total += 100;
    }
    if (!function_exists('late_' . $number)) {
        $total += 1000;
    }
    $total += call_user_func('name_of_exactly_thirty_two_bytes') + call_user_func('Name_Of_Exactly_Thirty_Three_Bytes');
    if ($turn == 20) {
        eval('function late_3() { return 3; }');
    }
}
echo $total, ' ', function_exists('late_3') ? 'late' : 'none', "\n";
echo call_user_func('late_' . 3), "\n";
"#,
        )],
        (
            0,
            r#"44960 late
3
"#,
            "",
        ),
    );
}
