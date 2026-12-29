//! The functions that look into an array, epic 21 (#131), story 1, in both
//! modes: the messages of the calls PHP refuses, and calls in a function,
//! an included file and `eval`, with the file and the line of each
//! warning. Each answer is what `php -n` 8.5.13 gives; the values are in
//! `comparison/same_output/array_lookups.php`.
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
        "nphp-array-function-{}-{test_name}",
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

/// Each kind of place a call can be in, with the lines of its warnings.
#[test]
fn look_from_every_place() {
    check_answer(
        "every-place",
        &[
            (
                "main.php",
                "<?php\ninclude 'part.php';\nfunction look($list) {\n    return array_sum($list) . ' ' . array_search(2, $list) . ' ' . array_key_exists(1.5, $list);\n}\necho look([3, 2]), \"\\n\";\necho eval('return array_sum(array_keys([5, 6, 7])) . \" \" . array_sum([1, []]);'), \"\\n\";\n$name = 'array_product';\necho $name([2, 'x', 4]), ' ', call_user_func('array_last', [1, 9]), ' ', in_array(haystack: ['a'], needle: 'a'), \"\\n\";\necho array_rand([], 1);\n",
            ),
            (
                "part.php",
                "<?php\n$counts = array_count_values(['a', 1.5, 'a']);\necho $counts['a'], ' ', array_key_last($counts), \"\\n\";\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "\nWarning: array_count_values(): Can only count string and integer values, entry skipped in ROOT/part.php on line 2\n2 a\n\nDeprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 4\n5 1 1\n\nWarning: array_sum(): Addition is not supported on type array in ROOT/main.php(7) : eval()'d code on line 1\n3 1\n\nWarning: array_product(): Multiplication is not supported on type string in ROOT/main.php on line 9\n0 9 1\n\nFatal error: Uncaught ValueError: array_rand(): Argument #1 ($array) must not be empty in ROOT/main.php:10\nStack trace:\n#0 ROOT/main.php(10): array_rand(Array, 1)\n#1 {main}\n  thrown in ROOT/main.php on line 10\n",
            "",
        ),
    );
}

/// What PHP refuses, with its message and the call as a stack trace shows
/// it: none for `array_key_exists`, which PHP runs with no call.
#[test]
fn refuse_wrong_arguments() {
    check_refused_calls(
        "wrong-argument",
        "<?php\n",
        &[
            (
                "in_array()",
                "ArgumentCountError: in_array() expects at least 2 arguments, 0 given",
                "in_array()",
            ),
            (
                "in_array(1)",
                "ArgumentCountError: in_array() expects at least 2 arguments, 1 given",
                "in_array(1)",
            ),
            (
                "in_array(1, 2)",
                "TypeError: in_array(): Argument #2 ($haystack) must be of type array, int given",
                "in_array(1, 2)",
            ),
            (
                "in_array(1, [1], [], 4)",
                "ArgumentCountError: in_array() expects at most 3 arguments, 4 given",
                "in_array(1, Array, Array, 4)",
            ),
            (
                "in_array(1, [1], [])",
                "TypeError: in_array(): Argument #3 ($strict) must be of type bool, array given",
                "in_array(1, Array, Array)",
            ),
            (
                "in_array(1, 5, [])",
                "TypeError: in_array(): Argument #2 ($haystack) must be of type array, int given",
                "in_array(1, 5, Array)",
            ),
            (
                "array_search(1, null)",
                "TypeError: array_search(): Argument #2 ($haystack) must be of type array, null given",
                "array_search(1, NULL)",
            ),
            (
                "array_key_exists(1, 2)",
                "TypeError: array_key_exists(): Argument #2 ($array) must be of type array, int given",
                "",
            ),
            (
                "key_exists(1, 2)",
                "TypeError: key_exists(): Argument #2 ($array) must be of type array, int given",
                "key_exists(1, 2)",
            ),
            (
                "array_key_exists([], [])",
                "TypeError: Cannot access offset of type array on array",
                "",
            ),
            (
                "key_exists([], [])",
                "TypeError: key_exists(): Argument #1 ($key) must be a valid array offset type",
                "key_exists(Array, Array)",
            ),
            (
                "array_key_exists(1)",
                "ArgumentCountError: array_key_exists() expects exactly 2 arguments, 1 given",
                "array_key_exists(1)",
            ),
            (
                "array_keys()",
                "ArgumentCountError: array_keys() expects at least 1 argument, 0 given",
                "array_keys()",
            ),
            (
                "array_keys([1], 1, 1, 1)",
                "ArgumentCountError: array_keys() expects at most 3 arguments, 4 given",
                "array_keys(Array, 1, 1, 1)",
            ),
            (
                "array_keys(1)",
                "TypeError: array_keys(): Argument #1 ($array) must be of type array, int given",
                "array_keys(1)",
            ),
            (
                "array_keys([1,2,1], 1, [])",
                "TypeError: array_keys(): Argument #3 ($strict) must be of type bool, array given",
                "array_keys(Array, 1, Array)",
            ),
            (
                "array_values(null)",
                "TypeError: array_values(): Argument #1 ($array) must be of type array, null given",
                "array_values(NULL)",
            ),
            (
                "array_key_first(\"a\")",
                "TypeError: array_key_first(): Argument #1 ($array) must be of type array, string given",
                "array_key_first('a')",
            ),
            (
                "array_key_last(1.5)",
                "TypeError: array_key_last(): Argument #1 ($array) must be of type array, float given",
                "array_key_last(1.5)",
            ),
            (
                "array_first(true)",
                "TypeError: array_first(): Argument #1 ($array) must be of type array, true given",
                "array_first(true)",
            ),
            (
                "array_is_list(1)",
                "TypeError: array_is_list(): Argument #1 ($array) must be of type array, int given",
                "array_is_list(1)",
            ),
            (
                "array_count_values(1)",
                "TypeError: array_count_values(): Argument #1 ($array) must be of type array, int given",
                "array_count_values(1)",
            ),
            (
                "array_sum(2)",
                "TypeError: array_sum(): Argument #1 ($array) must be of type array, int given",
                "array_sum(2)",
            ),
            (
                "array_column(1, 2)",
                "TypeError: array_column(): Argument #1 ($array) must be of type array, int given",
                "array_column(1, 2)",
            ),
            (
                "array_column([], [])",
                "TypeError: array_column(): Argument #2 ($column_key) must be of type string|int|null, array given",
                "array_column(Array, Array)",
            ),
            (
                "array_column([], 1, [])",
                "TypeError: array_column(): Argument #3 ($index_key) must be of type string|int|null, array given",
                "array_column(Array, 1, Array)",
            ),
            (
                "array_rand([])",
                "ValueError: array_rand(): Argument #1 ($array) must not be empty",
                "array_rand(Array)",
            ),
            (
                "array_rand([1], 0)",
                "ValueError: array_rand(): Argument #2 ($num) must be between 1 and the number of elements in argument #1 ($array)",
                "array_rand(Array, 0)",
            ),
            (
                "array_rand([1], 2)",
                "ValueError: array_rand(): Argument #2 ($num) must be between 1 and the number of elements in argument #1 ($array)",
                "array_rand(Array, 2)",
            ),
            (
                "array_rand([1], [])",
                "TypeError: array_rand(): Argument #2 ($num) must be of type int, array given",
                "array_rand(Array, Array)",
            ),
            (
                "array_rand(1)",
                "TypeError: array_rand(): Argument #1 ($array) must be of type array, int given",
                "array_rand(1)",
            ),
            (
                "range(1)",
                "ArgumentCountError: range() expects at least 2 arguments, 1 given",
                "range(1)",
            ),
            (
                "range(1, 2, 0)",
                "ValueError: range(): Argument #3 ($step) cannot be 0",
                "range(1, 2, 0)",
            ),
            (
                "range(1, 2, 3)",
                "ValueError: range(): Argument #3 ($step) must be less than the range spanned by argument #1 ($start) and argument #2 ($end)",
                "range(1, 2, 3)",
            ),
            (
                "range(1, 2, -1)",
                "ValueError: range(): Argument #3 ($step) must be greater than 0 for increasing ranges",
                "range(1, 2, -1)",
            ),
            (
                "range([], 2)",
                "TypeError: range(): Argument #1 ($start) must be of type string|int|float, array given",
                "range(Array, 2)",
            ),
            (
                "range(1, 2, \"a\")",
                "TypeError: range(): Argument #3 ($step) must be of type int|float, string given",
                "range(1, 2, 'a')",
            ),
            (
                "range(1, INF)",
                "ValueError: range(): Argument #2 ($end) must be a finite number, INF provided",
                "range(1, INF)",
            ),
            (
                "range(NAN, 1)",
                "ValueError: range(): Argument #1 ($start) must be a finite number, NAN provided",
                "range(NAN, 1)",
            ),
            (
                "range(0, 1, INF)",
                "ValueError: range(): Argument #3 ($step) must be a finite number, INF provided",
                "range(0, 1, INF)",
            ),
            (
                "range(1, 2, PHP_INT_MIN)",
                "ValueError: range(): Argument #3 ($step) must be greater than -9223372036854775808",
                "range(1, 2, -9223372036854775808)",
            ),
            (
                "range(1, 10000000000)",
                "ValueError: The supplied range exceeds the maximum array size by 8926258176 elements: start=1, end=10000000000, step=1. Calculated size: 9999999999. Maximum size: 1073741824.",
                "range(1, 10000000000)",
            ),
            (
                "range(1.5, 1e12)",
                "ValueError: The supplied range exceeds the maximum array size by 998926258175.5 elements: start=1.5, end=1000000000000.0, step=1.0. Max size: 1073741824",
                "range(1.5, 1000000000000.0)",
            ),
            (
                "range(\"a\", \"c\", 5)",
                "ValueError: range(): Argument #3 ($step) must be less than the range spanned by argument #1 ($start) and argument #2 ($end)",
                "range('a', 'c', 5)",
            ),
            (
                "range(\"a\", \"c\", -1)",
                "ValueError: range(): Argument #3 ($step) must be greater than 0 for increasing ranges",
                "range('a', 'c', -1)",
            ),
            (
                "array_is_list(...[[1],2])",
                "ArgumentCountError: array_is_list() expects exactly 1 argument, 2 given",
                "array_is_list(Array, 2)",
            ),
            (
                "in_array(needle: 1, haystack: [1], needle: 2)",
                "Error: Named parameter $needle overwrites previous argument",
                "",
            ),
            (
                "in_array(foo: 1)",
                "Error: Unknown named parameter $foo",
                "",
            ),
            (
                "array_column(array: [[1]], index_key: 0)",
                "ArgumentCountError: array_column(): Argument #2 ($column_key) not passed",
                "array_column(Array, NULL, 0)",
            ),
            (
                "call_user_func(\"array_key_exists\", [], 1)",
                "TypeError: array_key_exists(): Argument #2 ($array) must be of type array, int given",
                "array_key_exists(Array, 1)",
            ),
            (
                "call_user_func(\"array_key_exists\", [], [1])",
                "TypeError: array_key_exists(): Argument #1 ($key) must be a valid array offset type",
                "array_key_exists(Array, Array)",
            ),
            (
                "array_keys(array: [1], strict: true)",
                "ArgumentCountError: array_keys(): Argument #2 ($filter_value) must be passed explicitly, because the default value is not known",
                "array_keys(Array, NULL, true)",
            ),
            (
                "array_key_exists(key: [], array: [])",
                "TypeError: array_key_exists(): Argument #1 ($key) must be a valid array offset type",
                "array_key_exists(Array, Array)",
            ),
            (
                "array_key_exists(key: 1, array: 5)",
                "TypeError: array_key_exists(): Argument #2 ($array) must be of type array, int given",
                "array_key_exists(1, 5)",
            ),
            (
                "array_rand([1, 2], 3)",
                "ValueError: array_rand(): Argument #2 ($num) must be between 1 and the number of elements in argument #1 ($array)",
                "array_rand(Array, 3)",
            ),
            (
                "array_rand([1, 2], 0)",
                "ValueError: array_rand(): Argument #2 ($num) must be between 1 and the number of elements in argument #1 ($array)",
                "array_rand(Array, 0)",
            ),
            (
                "in_array([], [], [])",
                "TypeError: in_array(): Argument #3 ($strict) must be of type bool, array given",
                "in_array(Array, Array, Array)",
            ),
            (
                "in_array(1, 1)",
                "TypeError: in_array(): Argument #2 ($haystack) must be of type array, int given",
                "in_array(1, 1)",
            ),
            (
                "in_array(1, 2, true)",
                "TypeError: in_array(): Argument #2 ($haystack) must be of type array, int given",
                "in_array(1, 2, true)",
            ),
        ],
    );
}

/// The functions that build an array and those that change the array of a
/// variable (story 2).
#[test]
#[rustfmt::skip]
fn refuse_wrong_builders() {
    let script_start = "<?php\n$list = [1]; $text = \"abc\"; $last = [PHP_INT_MAX => 1]; $held = [\"k\" => [1]];\n";
    check_refused_calls("wrong-builder", script_start, &[
        ("array_merge(1)", "TypeError: array_merge(): Argument #1 must be of type array, int given", "array_merge(1)"),
        ("array_merge([1], null)", "TypeError: array_merge(): Argument #2 must be of type array, null given", "array_merge(Array, NULL)"),
        ("array_merge_recursive([1], \"a\")", "TypeError: array_merge_recursive(): Argument #2 must be of type array, string given", "array_merge_recursive(Array, 'a')"),
        ("array_merge(array: [1])", "ArgumentCountError: array_merge() does not accept unknown named parameters", "array_merge(array: Array)"),
        ("array_replace()", "ArgumentCountError: array_replace() expects at least 1 argument, 0 given", "array_replace()"),
        ("array_replace([1], 2)", "TypeError: array_replace(): Argument #2 must be of type array, int given", "array_replace(Array, 2)"),
        ("array_replace_recursive([1], [2], 1.5)", "TypeError: array_replace_recursive(): Argument #3 must be of type array, float given", "array_replace_recursive(Array, Array, 1.5)"),
        ("array_merge(5, [\"a\" => $text])", "TypeError: array_merge(): Argument #1 must be of type array, int given", "array_merge(5, Array)"),
        ("array_merge($list, [\"a\" => [$list]], 7)", "TypeError: array_merge(): Argument #3 must be of type array, int given", "array_merge(Array, Array, 7)"),
        ("array_replace(null, [$text => 1], [2])", "TypeError: array_replace(): Argument #1 ($array) must be of type array, null given", "array_replace(NULL, Array, Array)"),
        ("array_replace_recursive([\"x\" => [\"k\" => $held]], [\"x\" => $held])", "Error: Recursion detected", "array_replace_recursive(Array, Array)"),
        ("array_combine([1, 2], [1])", "ValueError: array_combine(): Argument #1 ($keys) and argument #2 ($values) must have the same number of elements", "array_combine(Array, Array)"),
        ("array_combine([1])", "ArgumentCountError: array_combine() expects exactly 2 arguments, 1 given", "array_combine(Array)"),
        ("array_combine([1], 2)", "TypeError: array_combine(): Argument #2 ($values) must be of type array, int given", "array_combine(Array, 2)"),
        ("array_fill(0, -1, 1)", "ValueError: array_fill(): Argument #2 ($count) must be greater than or equal to 0", "array_fill(0, -1, 1)"),
        ("array_fill(0, 3000000000, 1)", "ValueError: array_fill(): Argument #2 ($count) is too large", "array_fill(0, 3000000000, 1)"),
        ("array_fill(PHP_INT_MAX, 2, 1)", "Error: Cannot add element to the array as the next element is already occupied", "array_fill(9223372036854775807, 2, 1)"),
        ("array_fill([], 1, 1)", "TypeError: array_fill(): Argument #1 ($start_index) must be of type int, array given", "array_fill(Array, 1, 1)"),
        ("array_fill(0, 1)", "ArgumentCountError: array_fill() expects exactly 3 arguments, 2 given", "array_fill(0, 1)"),
        ("array_fill_keys(1, 2)", "TypeError: array_fill_keys(): Argument #1 ($keys) must be of type array, int given", "array_fill_keys(1, 2)"),
        ("array_pad([1], \"a\", 1)", "TypeError: array_pad(): Argument #2 ($length) must be of type int, string given", "array_pad(Array, 'a', 1)"),
        ("array_pad([1], 5000000000, 1)", "ValueError: array_pad(): Argument #2 ($length) must not exceed the maximum allowed array size", "array_pad(Array, 5000000000, 1)"),
        ("array_pad([1], 2)", "ArgumentCountError: array_pad() expects exactly 3 arguments, 2 given", "array_pad(Array, 2)"),
        ("array_flip(2)", "TypeError: array_flip(): Argument #1 ($array) must be of type array, int given", "array_flip(2)"),
        ("array_flip([], [])", "ArgumentCountError: array_flip() expects exactly 1 argument, 2 given", "array_flip(Array, Array)"),
        ("array_slice([1])", "ArgumentCountError: array_slice() expects at least 2 arguments, 1 given", "array_slice(Array)"),
        ("array_slice([1], [])", "TypeError: array_slice(): Argument #2 ($offset) must be of type int, array given", "array_slice(Array, Array)"),
        ("array_slice([1], 0, \"x\")", "TypeError: array_slice(): Argument #3 ($length) must be of type ?int, string given", "array_slice(Array, 0, 'x')"),
        ("array_slice(1, 0)", "TypeError: array_slice(): Argument #1 ($array) must be of type array, int given", "array_slice(1, 0)"),
        ("array_chunk([1], 0)", "ValueError: array_chunk(): Argument #2 ($length) must be greater than 0", "array_chunk(Array, 0)"),
        ("array_chunk([1], -1)", "ValueError: array_chunk(): Argument #2 ($length) must be greater than 0", "array_chunk(Array, -1)"),
        ("array_chunk([1])", "ArgumentCountError: array_chunk() expects at least 2 arguments, 1 given", "array_chunk(Array)"),
        ("array_reverse(null)", "TypeError: array_reverse(): Argument #1 ($array) must be of type array, null given", "array_reverse(NULL)"),
        ("array_reverse([1], [])", "TypeError: array_reverse(): Argument #2 ($preserve_keys) must be of type bool, array given", "array_reverse(Array, Array)"),
        ("array_unique(1)", "TypeError: array_unique(): Argument #1 ($array) must be of type array, int given", "array_unique(1)"),
        ("array_unique([1], \"a\")", "TypeError: array_unique(): Argument #2 ($flags) must be of type int, string given", "array_unique(Array, 'a')"),
        ("array_change_key_case(1)", "TypeError: array_change_key_case(): Argument #1 ($array) must be of type array, int given", "array_change_key_case(1)"),
        ("array_change_key_case([1], [])", "TypeError: array_change_key_case(): Argument #2 ($case) must be of type int, array given", "array_change_key_case(Array, Array)"),
        ("array_push()", "ArgumentCountError: array_push() expects at least 1 argument, 0 given", "array_push()"),
        ("array_pop()", "ArgumentCountError: array_pop() expects exactly 1 argument, 0 given", "array_pop()"),
        ("array_push(5, 1)", "Error: array_push(): Argument #1 ($array) could not be passed by reference", ""),
        ("array_pop([1, 2])", "Error: array_pop(): Argument #1 ($array) could not be passed by reference", ""),
        ("array_pop($list, 1)", "ArgumentCountError: array_pop() expects exactly 1 argument, 2 given", "array_pop(Array, 1)"),
        ("array_shift(null)", "Error: array_shift(): Argument #1 ($array) could not be passed by reference", ""),
        ("array_unshift(PHP_EOL, 2)", "Error: array_unshift(): Argument #1 ($array) could not be passed by reference", ""),
        ("array_splice([1], 0)", "Error: array_splice(): Argument #1 ($array) could not be passed by reference", ""),
        ("array_splice($list)", "ArgumentCountError: array_splice() expects at least 2 arguments, 1 given", "array_splice(Array)"),
        ("array_splice($list, [])", "TypeError: array_splice(): Argument #2 ($offset) must be of type int, array given", "array_splice(Array, Array)"),
        ("array_splice($list, 0, \"x\")", "TypeError: array_splice(): Argument #3 ($length) must be of type ?int, string given", "array_splice(Array, 0, 'x')"),
        ("array_splice($list, 0, 1, 1, 1)", "ArgumentCountError: array_splice() expects at most 4 arguments, 5 given", "array_splice(Array, 0, 1, 1, 1)"),
        ("array_push($unset_one, 1)", "TypeError: array_push(): Argument #1 ($array) must be of type array, null given", "array_push(NULL, 1)"),
        ("array_push($text, 1, 2)", "TypeError: array_push(): Argument #1 ($array) must be of type array, string given", "array_push('abc', 1, 2)"),
        ("array_pop($text[0])", "Error: Cannot create references to/from string offsets", ""),
        ("array_push($list[0], 5)", "TypeError: array_push(): Argument #1 ($array) must be of type array, int given", "array_push(1, 5)"),
        ("array_shift(array: $text)", "TypeError: array_shift(): Argument #1 ($array) must be of type array, string given", "array_shift('abc')"),
        ("array_splice(array: $text, offset: 1)", "TypeError: array_splice(): Argument #1 ($array) must be of type array, string given", "array_splice('abc', 1)"),
        ("array_splice(offset: 1, array: $list, wrong: 1)", "Error: Unknown named parameter $wrong", ""),
        ("array_push(array: $list, values: 1)", "ArgumentCountError: array_push() does not accept unknown named parameters", "array_push(Array, values: 1)"),
        ("array_push($last, 1)", "Error: Cannot add element to the array as the next element is already occupied", "array_push(Array, 1)"),
        ("array_unshift($text, ...[1, 2])", "TypeError: array_unshift(): Argument #1 ($array) must be of type array, string given", "array_unshift('abc', 1, 2)"),
        ("array_fill(start_index: 1, value: 2)", "ArgumentCountError: array_fill(): Argument #2 ($count) not passed", "array_fill(1, NULL, 2)"),
    ]);
}

/// Checks the message and the stack trace of each call, on the line after
/// `script_start`: no call is shown where PHP shows none.
fn check_refused_calls(test_name: &str, script_start: &str, refused_calls: &[(&str, &str, &str)]) {
    let line_number = script_start.lines().count() + 1;
    for (case_index, (call_text, error_text, shown_call)) in refused_calls.iter().enumerate() {
        let trace_text = if shown_call.is_empty() {
            "#0 {main}".to_string()
        } else {
            format!("#0 ROOT/main.php({line_number}): {shown_call}\n#1 {{main}}")
        };
        check_answer(
            &format!("{test_name}-{case_index}"),
            &[("main.php", &format!("{script_start}echo {call_text};\n"))],
            (
                FAILURE_EXIT_CODE,
                &format!(
                    "\nFatal error: Uncaught {error_text} in ROOT/main.php:{line_number}\nStack trace:\n{trace_text}\n  thrown in ROOT/main.php on line {line_number}\n"
                ),
                "",
            ),
        );
    }
}

/// A result that is only looked into takes no memory: the limit has no
/// room for it, and it is only when a loop goes over it that the call
/// fails.
#[test]
fn leave_looked_results_out() {
    let script_text = "<?php\nini_set('memory_limit', '6M');\n$items = [];\nfor ($index = 0; $index < 200000; $index++) { $items[] = $index; }\nfunction look_only($items) {\n    $keys = array_keys($items);\n    echo $keys[7], ' ', count($keys), \"\\n\";\n}\nlook_only($items);\nlook_only($items);\n$keys = array_keys($items);\nforeach ($keys as $key) { break; }\necho $key;\n";
    let run_answer = run_both_modes("looked-results", &[("main.php", script_text)]);
    assert!(
        run_answer.output_text.starts_with(
            "7 200000\n7 200000\n\nFatal error: Allowed memory size of 6291456 bytes exhausted"
        ),
        "{run_answer:?}"
    );
    assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE));
}

/// A step of the interpreter that joins a call or a remainder with what
/// comes after it stops where PHP does: with the counts of the turns
/// before, and the line of the call.
#[test]
fn stop_in_joined_steps() {
    for (case_name, script_text, output_text) in [
        (
            "joined-remainder",
            "<?php\n$divisor = 2;\n$count = 0;\nfor ($turn = 0; $turn < 5; $turn++) {\n    if ($turn % $divisor === 0) {\n        $count++;\n        $divisor--;\n        echo $count;\n    }\n}\n",
            "12\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\n",
        ),
        (
            "joined-count",
            "<?php\nfunction look($list) {\n    $count = 0;\n    for ($turn = 1; $turn < 3; $turn++) {\n        if (in_array($turn, $list, true)) { $count++; }\n    }\n    return $count;\n}\necho look([1, 2]);\necho look('text');\n",
            "2\nFatal error: Uncaught TypeError: in_array(): Argument #2 ($haystack) must be of type array, string given in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(5): in_array(1, 'text', true)\n#1 ROOT/main.php(10): look('text')\n#2 {main}\n  thrown in ROOT/main.php on line 5\n",
        ),
        (
            "joined-key",
            "<?php\n$table = ['a' => 1];\nforeach (['a', []] as $key) {\n    if (array_key_exists($key, $table)) { echo 'has'; }\n}\n",
            "has\nFatal error: Uncaught TypeError: Cannot access offset of type array on array in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
        ),
        (
            "joined-range",
            "<?php\nforeach ([1, 0] as $step) { echo count(range(0, 10, $step)); }\n",
            "11\nFatal error: Uncaught ValueError: range(): Argument #3 ($step) cannot be 0 in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): range(0, 10, 0)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
        ),
    ] {
        check_answer(
            case_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}

/// A variable used with `&` that has no value is read by the step that
/// searches: its trace has no call, as PHP's has none. One that has a
/// value is read there too, after the other arguments.
#[test]
fn search_unset_references() {
    for (case_name, script_text, output_text) in [
        (
            "unset-needle",
            "<?php\nfunction look() {\n    $other = &$needle;\n    unset($needle);\n    echo (int) in_array($needle, [null]);\n    in_array($needle, 5);\n}\nlook();\n",
            "\nWarning: Undefined variable $needle in ROOT/main.php on line 5\n1\nWarning: Undefined variable $needle in ROOT/main.php on line 6\n\nFatal error: Uncaught TypeError: in_array(): Argument #2 ($haystack) must be of type array, int given in ROOT/main.php:6\nStack trace:\n#0 ROOT/main.php(8): look()\n#1 {main}\n  thrown in ROOT/main.php on line 6\n",
        ),
        (
            "set-needle",
            "<?php\nfunction look() {\n    $other = &$needle;\n    $needle = 3;\n    echo (int) in_array($needle, [$needle = 6]);\n    in_array($needle, 5);\n}\nlook();\n",
            "1\nFatal error: Uncaught TypeError: in_array(): Argument #2 ($haystack) must be of type array, int given in ROOT/main.php:6\nStack trace:\n#0 ROOT/main.php(6): in_array(6, 5)\n#1 ROOT/main.php(8): look()\n#2 {main}\n  thrown in ROOT/main.php on line 6\n",
        ),
    ] {
        check_answer(
            case_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}
