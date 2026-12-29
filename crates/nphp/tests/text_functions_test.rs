//! PHP's functions that print or format a value, and `sscanf`, epic 20
//! (#130), stories 2 and 3, in both modes: where PHP stops, and what nphp refuses.
//! What they give is checked against PHP in
//! `comparison/same_output/printed_values.php`, `formatted_texts.php` and
//! `scanned_texts.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FAILURE_EXIT_CODE: i32 = 255;

const HOSTILE_PARTS_SCRIPT: &str = r#"<?php
$long_text = 'a';
for ($step = 0; $step < 20; $step++) { $long_text .= $long_text; }
$long_text .= 'b';
$numbers_text = $long_text . '99999999999999999999';
foreach ([PHP_INT_MIN, PHP_INT_MIN + 1, -1, 0, 1, PHP_INT_MAX] as $far_number) {
    echo strlen(substr($long_text, $far_number)), ' ', strlen(substr($long_text, $far_number, $far_number)), ' ', strlen(substr($long_text, 1, $far_number)), ' ';
    echo strlen(substr_replace($long_text, 'x', $far_number)), ' ', strlen(substr_replace('abc', 'x', $far_number, $far_number)), ' ';
    echo strspn($long_text, 'a', $far_number, $far_number), ' ', strcspn($long_text, 'b', $far_number), ' ', ord(chr($far_number & 255)), "\n";
}
echo strpos($long_text, 'aab'), ' ', strrpos($long_text, 'ba'), ' ', stripos($long_text, 'AB'), ' ', substr_count($long_text, 'aa'), "\n";
echo strlen(strstr($long_text, 'b')), ' ', strlen(strrchr($long_text, 'a')), ' ', str_word_count($long_text), ' ', count_chars($long_text)[97], "\n";
echo strnatcmp($numbers_text, $numbers_text . '0'), ' ', version_compare($numbers_text, $long_text), ' ', strcmp($long_text, $numbers_text), "\n";
$token_count = 0;
for ($token_text = strtok($long_text, 'b'); $token_text !== false; $token_text = strtok('')) { $token_count += strlen($token_text); }
echo $token_count, "\n";
"#;

/// What PHP 8.5.13 prints for it.
const HOSTILE_PARTS_OUTPUT: &str = "\
1048577 0 0 1 4 0 1048576 0
1048577 0 0 1 4 0 1048576 1
1 0 1048575 1048577 4 0 0 255
1048577 0 0 1 4 0 1048576 0
1048576 1 1 2 3 1 1048575 1
0 0 1048576 1048578 4 0 0 255
1048574  1048575 524288
1 2 1 1048576
-1 1 -1
1048576
";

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

/// A script whose third line is the wrong call stops there with this error;
/// `shown_call` is empty when PHP shows no call.
fn check_wrong_call(test_name: &str, call_text: &str, (error_text, shown_call): (&str, &str)) {
    let trace_text = if shown_call.is_empty() {
        "#0 {main}".to_string()
    } else {
        format!("#0 ROOT/main.php(3): {shown_call}\n#1 {{main}}")
    };
    check_answer(
        test_name,
        &[(
            "main.php",
            &format!("<?php\n$value = 5; $closure = fn() => 1;\n{call_text};\n"),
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
        let echo_text = if call_text == "var_dump()" { "" } else { "echo " };
        check_wrong_call(
            &format!("wrong-text-{case_index}"),
            &format!("{echo_text}{call_text}"),
            (error_text, shown_call),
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

/// As [`stop_wrong_text_calls`], for the functions that measure, compare,
/// search and cut strings (story 3). What they give is checked against PHP
/// in `comparison/same_output/text_searches.php`, `text_tokens.php`,
/// `text_orders.php` and `used_parts.php`.
#[test]
fn stop_wrong_part_calls() {
    for (case_index, (call_text, error_text, shown_call)) in [
        ("strlen()", "ArgumentCountError: strlen() expects exactly 1 argument, 0 given", "strlen()"),
        ("strlen('a', 'b')", "ArgumentCountError: strlen() expects exactly 1 argument, 2 given", "strlen('a', 'b')"),
        ("strlen([])", "TypeError: strlen(): Argument #1 ($string) must be of type string, array given", ""),
        ("strlen($closure)", "TypeError: strlen(): Argument #1 ($string) must be of type string, Closure given", ""),
        ("substr('a')", "ArgumentCountError: substr() expects at least 2 arguments, 1 given", "substr('a')"),
        ("substr('a', 'b')", "TypeError: substr(): Argument #2 ($offset) must be of type int, string given", "substr('a', 'b')"),
        ("substr('a', 1, [])", "TypeError: substr(): Argument #3 ($length) must be of type ?int, array given", "substr('a', 1, Array)"),
        ("substr([], 1)", "TypeError: substr(): Argument #1 ($string) must be of type string, array given", "substr(Array, 1)"),
        ("strpos('a')", "ArgumentCountError: strpos() expects at least 2 arguments, 1 given", "strpos('a')"),
        ("strpos('abc', 'b', 4)", "ValueError: strpos(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "strpos('abc', 'b', 4)"),
        ("strpos('abc', 'b', -4)", "ValueError: strpos(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "strpos('abc', 'b', -4)"),
        ("stripos('abc', 'b', 4)", "ValueError: stripos(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "stripos('abc', 'b', 4)"),
        ("strrpos('abc', 'b', 4)", "ValueError: strrpos(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "strrpos('abc', 'b', 4)"),
        ("strripos('abc', 'b', -5)", "ValueError: strripos(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "strripos('abc', 'b', -5)"),
        ("str_contains('abc', [])", "TypeError: str_contains(): Argument #2 ($needle) must be of type string, array given", "str_contains('abc', Array)"),
        ("str_starts_with('abc')", "ArgumentCountError: str_starts_with() expects exactly 2 arguments, 1 given", "str_starts_with('abc')"),
        ("str_ends_with([], 'a')", "TypeError: str_ends_with(): Argument #1 ($haystack) must be of type string, array given", "str_ends_with(Array, 'a')"),
        ("strstr('abc', [])", "TypeError: strstr(): Argument #2 ($needle) must be of type string, array given", "strstr('abc', Array)"),
        ("strchr('abc')", "ArgumentCountError: strchr() expects at least 2 arguments, 1 given", "strchr('abc')"),
        ("stristr('a', 'b', [])", "TypeError: stristr(): Argument #3 ($before_needle) must be of type bool, array given", "stristr('a', 'b', Array)"),
        ("strrchr('a')", "ArgumentCountError: strrchr() expects at least 2 arguments, 1 given", "strrchr('a')"),
        ("strcmp('a')", "ArgumentCountError: strcmp() expects exactly 2 arguments, 1 given", "strcmp('a')"),
        ("strncmp('a', 'b', -1)", "ValueError: strncmp(): Argument #3 ($length) must be greater than or equal to 0", "strncmp('a', 'b', -1)"),
        ("strcasecmp('a', [])", "TypeError: strcasecmp(): Argument #2 ($string2) must be of type string, array given", "strcasecmp('a', Array)"),
        ("strncasecmp('a', 'b', -1)", "ValueError: strncasecmp(): Argument #3 ($length) must be greater than or equal to 0", "strncasecmp('a', 'b', -1)"),
        ("strcoll('a')", "ArgumentCountError: strcoll() expects exactly 2 arguments, 1 given", "strcoll('a')"),
        ("strnatcmp([], 'a')", "TypeError: strnatcmp(): Argument #1 ($string1) must be of type string, array given", "strnatcmp(Array, 'a')"),
        ("strnatcasecmp('a')", "ArgumentCountError: strnatcasecmp() expects exactly 2 arguments, 1 given", "strnatcasecmp('a')"),
        ("substr_compare('abc', 'b', 4)", "ValueError: substr_compare(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "substr_compare('abc', 'b', 4)"),
        ("substr_compare('abc', 'b', 1, -1)", "ValueError: substr_compare(): Argument #4 ($length) must be greater than or equal to 0", "substr_compare('abc', 'b', 1, -1)"),
        ("substr_count('abc', '')", "ValueError: substr_count(): Argument #2 ($needle) must not be empty", "substr_count('abc', '')"),
        ("substr_count('abc', 'b', 4)", "ValueError: substr_count(): Argument #3 ($offset) must be contained in argument #1 ($haystack)", "substr_count('abc', 'b', 4)"),
        ("substr_count('abc', 'b', 1, 5)", "ValueError: substr_count(): Argument #4 ($length) must be contained in argument #1 ($haystack)", "substr_count('abc', 'b', 1, 5)"),
        ("substr_replace('abc', 'x')", "ArgumentCountError: substr_replace() expects at least 3 arguments, 2 given", "substr_replace('abc', 'x')"),
        ("substr_replace('abc', 'x', [])", "TypeError: substr_replace(): Argument #3 ($offset) cannot be an array when working on a single string", "substr_replace('abc', 'x', Array)"),
        ("substr_replace('abc', 'x', 1, [1])", "TypeError: substr_replace(): Argument #4 ($length) cannot be an array when working on a single string", "substr_replace('abc', 'x', 1, Array)"),
        ("strspn('a')", "ArgumentCountError: strspn() expects at least 2 arguments, 1 given", "strspn('a')"),
        ("strcspn('a', [])", "TypeError: strcspn(): Argument #2 ($characters) must be of type string, array given", "strcspn('a', Array)"),
        ("strpbrk('abc', '')", "ValueError: strpbrk(): Argument #2 ($characters) must be a non-empty string", "strpbrk('abc', '')"),
        ("strtok()", "ArgumentCountError: strtok() expects at least 1 argument, 0 given", "strtok()"),
        ("strtok([], 'a')", "TypeError: strtok(): Argument #1 ($string) must be of type string, array given", "strtok(Array, 'a')"),
        ("str_word_count('a b', 3)", "ValueError: str_word_count(): Argument #2 ($format) must be a valid format value", "str_word_count('a b', 3)"),
        ("str_word_count([])", "TypeError: str_word_count(): Argument #1 ($string) must be of type string, array given", "str_word_count(Array)"),
        ("count_chars('abc', 5)", "ValueError: count_chars(): Argument #2 ($mode) must be between 0 and 4 (inclusive)", "count_chars('abc', 5)"),
        ("ord()", "ArgumentCountError: ord() expects exactly 1 argument, 0 given", "ord()"),
        ("chr('x')", "TypeError: chr(): Argument #1 ($codepoint) must be of type int, string given", "chr('x')"),
        ("chr([])", "TypeError: chr(): Argument #1 ($codepoint) must be of type int, array given", "chr(Array)"),
        ("version_compare('1')", "ArgumentCountError: version_compare() expects at least 2 arguments, 1 given", "version_compare('1')"),
        ("version_compare('1', '2', 'no')", "ValueError: version_compare(): Argument #3 ($operator) must be a valid comparison operator", "version_compare('1', '2', 'no')"),
    ]
    .into_iter()
    .enumerate()
    {
        check_wrong_call(
            &format!("wrong-part-{case_index}"),
            &format!("echo {call_text}"),
            (error_text, shown_call),
        );
    }
}

/// No place, count or length of a string crashes nphp.
#[test]
fn survive_hostile_parts() {
    check_answer(
        "hostile-parts",
        &[("main.php", HOSTILE_PARTS_SCRIPT)],
        (0, HOSTILE_PARTS_OUTPUT, ""),
    );
}

/// As [`stop_wrong_text_calls`], for the functions that change a string
/// (story 4). What they give is checked against PHP in
/// `comparison/same_output/text_changes.php`, `text_lists.php`,
/// `text_codes.php`, `used_texts.php`, `rewritten_texts.php` and
/// `short_pieces.php`.
#[test]
fn stop_wrong_change_calls() {
    for (case_index, (call_text, error_text, shown_call)) in [
        ("trim()", "ArgumentCountError: trim() expects at least 1 argument, 0 given", "trim()"),
        ("trim('a', 'b', 'c')", "ArgumentCountError: trim() expects at most 2 arguments, 3 given", "trim('a', 'b', 'c')"),
        ("trim([])", "TypeError: trim(): Argument #1 ($string) must be of type string, array given", "trim(Array)"),
        ("trim(5, [])", "TypeError: trim(): Argument #2 ($characters) must be of type string, array given", "trim(5, Array)"),
        ("ltrim('a', $closure)", "TypeError: ltrim(): Argument #2 ($characters) must be of type string, Closure given", "ltrim('a', Object(Closure))"),
        ("rtrim([])", "TypeError: rtrim(): Argument #1 ($string) must be of type string, array given", "rtrim(Array)"),
        ("chop()", "ArgumentCountError: chop() expects at least 1 argument, 0 given", "chop()"),
        ("strtoupper([])", "TypeError: strtoupper(): Argument #1 ($string) must be of type string, array given", "strtoupper(Array)"),
        ("strtolower()", "ArgumentCountError: strtolower() expects exactly 1 argument, 0 given", "strtolower()"),
        ("ucfirst('a', 'b')", "ArgumentCountError: ucfirst() expects exactly 1 argument, 2 given", "ucfirst('a', 'b')"),
        ("lcfirst([])", "TypeError: lcfirst(): Argument #1 ($string) must be of type string, array given", "lcfirst(Array)"),
        ("ucwords('a', [])", "TypeError: ucwords(): Argument #2 ($separators) must be of type string, array given", "ucwords('a', Array)"),
        ("strrev([])", "TypeError: strrev(): Argument #1 ($string) must be of type string, array given", "strrev(Array)"),
        ("str_rot13()", "ArgumentCountError: str_rot13() expects exactly 1 argument, 0 given", "str_rot13()"),
        ("str_shuffle([])", "TypeError: str_shuffle(): Argument #1 ($string) must be of type string, array given", "str_shuffle(Array)"),
        ("soundex()", "ArgumentCountError: soundex() expects exactly 1 argument, 0 given", "soundex()"),
        ("str_increment('')", "ValueError: str_increment(): Argument #1 ($string) must not be empty", "str_increment('')"),
        ("str_increment('a-b')", "ValueError: str_increment(): Argument #1 ($string) must be composed only of alphanumeric ASCII characters", "str_increment('a-b')"),
        ("str_decrement('')", "ValueError: str_decrement(): Argument #1 ($string) must not be empty", "str_decrement('')"),
        ("str_decrement('a b')", "ValueError: str_decrement(): Argument #1 ($string) must be composed only of alphanumeric ASCII characters", "str_decrement('a b')"),
        ("str_decrement('0')", "ValueError: str_decrement(): Argument #1 ($string) \"0\" is out of decrement range", "str_decrement('0')"),
        ("str_decrement('a')", "ValueError: str_decrement(): Argument #1 ($string) \"a\" is out of decrement range", "str_decrement('a')"),
        ("str_repeat('a')", "ArgumentCountError: str_repeat() expects exactly 2 arguments, 1 given", "str_repeat('a')"),
        ("str_repeat('a', -1)", "ValueError: str_repeat(): Argument #2 ($times) must be greater than or equal to 0", "str_repeat('a', -1)"),
        ("str_repeat('a', 'x')", "TypeError: str_repeat(): Argument #2 ($times) must be of type int, string given", "str_repeat('a', 'x')"),
        ("str_pad('a')", "ArgumentCountError: str_pad() expects at least 2 arguments, 1 given", "str_pad('a')"),
        ("str_pad('a', 5, '')", "ValueError: str_pad(): Argument #3 ($pad_string) must not be empty", "str_pad('a', 5, '')"),
        ("str_pad('a', 5, 'x', 3)", "ValueError: str_pad(): Argument #4 ($pad_type) must be STR_PAD_LEFT, STR_PAD_RIGHT, or STR_PAD_BOTH", "str_pad('a', 5, 'x', 3)"),
        ("str_pad('a', 5, [])", "TypeError: str_pad(): Argument #3 ($pad_string) must be of type string, array given", "str_pad('a', 5, Array)"),
        ("str_pad(1, 2, 3, 4, 5)", "ArgumentCountError: str_pad() expects at most 4 arguments, 5 given", "str_pad(1, 2, 3, 4, 5)"),
        ("wordwrap('a b', 5, '')", "ValueError: wordwrap(): Argument #3 ($break) must not be empty", "wordwrap('a b', 5, '')"),
        ("wordwrap('a b', 0, '-', true)", "ValueError: wordwrap(): Argument #4 ($cut_long_words) cannot be true when argument #2 ($width) is 0", "wordwrap('a b', 0, '-', true)"),
        ("wordwrap([], 5)", "TypeError: wordwrap(): Argument #1 ($string) must be of type string, array given", "wordwrap(Array, 5)"),
        ("nl2br([])", "TypeError: nl2br(): Argument #1 ($string) must be of type string, array given", "nl2br(Array)"),
        ("nl2br('a', [])", "TypeError: nl2br(): Argument #2 ($use_xhtml) must be of type bool, array given", "nl2br('a', Array)"),
        ("chunk_split('a', 0)", "ValueError: chunk_split(): Argument #2 ($length) must be greater than 0", "chunk_split('a', 0)"),
        ("chunk_split()", "ArgumentCountError: chunk_split() expects at least 1 argument, 0 given", "chunk_split()"),
        ("str_split('a', 0)", "ValueError: str_split(): Argument #2 ($length) must be greater than 0", "str_split('a', 0)"),
        ("str_split([])", "TypeError: str_split(): Argument #1 ($string) must be of type string, array given", "str_split(Array)"),
        ("explode(',')", "ArgumentCountError: explode() expects at least 2 arguments, 1 given", "explode(',')"),
        ("explode('', 'a')", "ValueError: explode(): Argument #1 ($separator) must not be empty", "explode('', 'a')"),
        ("explode([], 'a')", "TypeError: explode(): Argument #1 ($separator) must be of type string, array given", "explode(Array, 'a')"),
        ("explode(',', 'a', 'x')", "TypeError: explode(): Argument #3 ($limit) must be of type int, string given", "explode(',', 'a', 'x')"),
        ("implode()", "ArgumentCountError: implode() expects at least 1 argument, 0 given", "implode()"),
        ("implode(',')", "TypeError: implode(): If argument #1 ($separator) is of type string, argument #2 ($array) must be of type array, null given", "implode(',')"),
        ("implode(5)", "TypeError: implode(): If argument #1 ($separator) is of type string, argument #2 ($array) must be of type array, null given", "implode(5)"),
        ("join('x')", "TypeError: join(): If argument #1 ($separator) is of type string, argument #2 ($array) must be of type array, null given", "join('x')"),
        ("implode([1], [2])", "TypeError: implode(): Argument #1 ($separator) must be of type string, array given", "implode(Array, Array)"),
        ("implode(',', 5)", "TypeError: implode(): Argument #2 ($array) must be of type ?array, int given", "implode(',', 5)"),
        ("implode($closure, [1])", "TypeError: implode(): Argument #1 ($separator) must be of type string, Closure given", "implode(Object(Closure), Array)"),
        ("implode(',', [$closure])", "Error: Object of class Closure could not be converted to string", "implode(',', Array)"),
        ("str_replace('a', 'b')", "ArgumentCountError: str_replace() expects at least 3 arguments, 2 given", "str_replace('a', 'b')"),
        ("str_replace('a', ['b'], 'c')", "TypeError: str_replace(): Argument #2 ($replace) must be of type string when argument #1 ($search) is a string", "str_replace('a', Array, 'c')"),
        ("str_replace($closure, 'b', 'c')", "TypeError: str_replace(): Argument #1 ($search) must be of type array|string, Closure given", "str_replace(Object(Closure), 'b', 'c')"),
        ("str_replace(['a'], 'b', $closure)", "TypeError: str_replace(): Argument #3 ($subject) must be of type array|string, Closure given", "str_replace(Array, 'b', Object(Closure))"),
        ("str_ireplace('a', ['b'], 'c')", "TypeError: str_ireplace(): Argument #2 ($replace) must be of type string when argument #1 ($search) is a string", "str_ireplace('a', Array, 'c')"),
        ("strtr('a')", "ArgumentCountError: strtr() expects exactly 2 arguments, 1 given", "strtr('a')"),
        ("strtr('a', 'b')", "TypeError: strtr(): Argument #2 ($from) must be of type array, string given", "strtr('a', 'b')"),
        ("strtr('a', ['b'], 'c')", "TypeError: strtr(): Argument #2 ($from) must be of type string, array given", "strtr('a', Array, 'c')"),
        ("strtr('a', 'b', ['c'])", "TypeError: strtr(): Argument #3 ($to) must be of type string, array given", "strtr('a', 'b', Array)"),
        ("strtr('a', 'b', 'c', 'd')", "ArgumentCountError: strtr() expects exactly 3 arguments, 4 given", "strtr('a', 'b', 'c', 'd')"),
        ("strtr('a', ['a' => $closure])", "Error: Object of class Closure could not be converted to string", "strtr('a', Array)"),
        ("similar_text('a')", "ArgumentCountError: similar_text() expects at least 2 arguments, 1 given", "similar_text('a')"),
        ("similar_text([], 'a')", "TypeError: similar_text(): Argument #1 ($string1) must be of type string, array given", "similar_text(Array, 'a')"),
        ("similar_text('a', [], $first)", "TypeError: similar_text(): Argument #2 ($string2) must be of type string, array given", "similar_text('a', Array, NULL)"),
        ("levenshtein('a')", "ArgumentCountError: levenshtein() expects at least 2 arguments, 1 given", "levenshtein('a')"),
        ("levenshtein('a', 'b', [])", "TypeError: levenshtein(): Argument #3 ($insertion_cost) must be of type int, array given", "levenshtein('a', 'b', Array)"),
        ("metaphone('a', -1)", "ValueError: metaphone(): Argument #2 ($max_phonemes) must be greater than or equal to 0", "metaphone('a', -1)"),
        ("metaphone([])", "TypeError: metaphone(): Argument #1 ($string) must be of type string, array given", "metaphone(Array)"),
        ("hebrev([])", "TypeError: hebrev(): Argument #1 ($string) must be of type string, array given", "hebrev(Array)"),
        ("strip_tags('a', $closure)", "TypeError: strip_tags(): Argument #2 ($allowed_tags) must be of type array|string|null, Closure given", "strip_tags('a', Object(Closure))"),
        ("strip_tags([])", "TypeError: strip_tags(): Argument #1 ($string) must be of type string, array given", "strip_tags(Array)"),
        ("str_getcsv('a', 'ab')", "ValueError: str_getcsv(): Argument #2 ($separator) must be a single character", "str_getcsv('a', 'ab')"),
        ("str_getcsv('a', ',', '')", "ValueError: str_getcsv(): Argument #3 ($enclosure) must be a single character", "str_getcsv('a', ',', '')"),
        ("str_getcsv('a', ',', '\"', 'xy')", "ValueError: str_getcsv(): Argument #4 ($escape) must be empty or a single character", "str_getcsv('a', ',', '\"', 'xy')"),
        ("str_getcsv([])", "TypeError: str_getcsv(): Argument #1 ($string) must be of type string, array given", "str_getcsv(Array)"),
    ]
    .into_iter()
    .enumerate()
    {
        check_wrong_call(
            &format!("wrong-change-{case_index}"),
            &format!("echo {call_text}"),
            (error_text, shown_call),
        );
    }
}

/// A variable for a second result has to be one nphp can write to, in a
/// call the script makes by the function's own name.
#[test]
fn refuse_other_result_targets() {
    for (case_index, (call_text, is_found_running)) in [
        ("str_replace('a', 'b', 'c', 5)", false),
        ("str_replace('a', 'b', 'c', $list[])", false),
        ("str_ireplace('a', 'b', 'c', $$name)", false),
        (
            "similar_text(string2: 'a', string1: 'b', percent: $key)",
            false,
        ),
        (
            "str_replace(replace: 'a', search: 'b', subject: 'c', count: $key)",
            false,
        ),
        ("$name('a', 'b', 'c', $key)", true),
        ("call_user_func('similar_text', 'a', 'b', $key)", true),
        ("str_replace(...['a', 'b', 'c', $key])", true),
        ("str_replace('a', 'b', 'c', $key, 5)", true),
    ]
    .into_iter()
    .enumerate()
    {
        let run_answer = run_both_modes(
            &format!("refused-result-{case_index}"),
            &[(
                "main.php",
                &format!("<?php\n$key = 1; $name = 'str_replace'; $list = [];\n{call_text};\n"),
            )],
        );
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
        let refusal_text = if is_found_running {
            "is not supported by nphp yet"
        } else {
            "nphp: not supported: "
        };
        assert!(
            run_answer.error_text.contains(refusal_text),
            "{call_text}: {run_answer:?}"
        );
    }
}

/// No length or count crashes nphp: the script stops with PHP's message of
/// the memory.
#[test]
fn survive_hostile_changes() {
    for (case_index, call_text) in [
        "str_repeat($long_text, 9223372036854775807)",
        "str_repeat('ab', 9223372036854775807)",
        "str_pad('a', 9223372036854775807)",
        "str_pad($long_text, 9223372036854775807, 'xy', STR_PAD_BOTH)",
        "str_replace('a', $long_text, $long_text)",
        "strtr($long_text, ['a' => $long_text])",
        "implode($long_text, range(1, 1000))",
        "chunk_split($long_text, 1, $long_text)",
        "wordwrap($long_text, 1, '-' . $long_text, true)",
        "str_split($long_text)",
        "ucwords($long_text) . str_repeat($long_text, 9)",
        "eval('return str_repeat(\"ab\", 9223372036854775807);')",
    ]
    .into_iter()
    .enumerate()
    {
        let run_answers = run_each_mode(
            &format!("hostile-change-{case_index}"),
            &[(
                "main.php",
                &format!(
                    "<?php\n$long_text = 'a';\nfor ($step = 0; $step < 24; $step++) {{ $long_text .= $long_text; }}\necho 'before';\n$made_text = {call_text};\n"
                ),
            )],
        );
        // How much memory was asked for last differs from mode to mode.
        for run_answer in run_answers {
            assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{call_text}");
            assert!(
                run_answer.output_text.starts_with(
                    "before\nFatal error: Allowed memory size of 134217728 bytes exhausted"
                ),
                "{call_text}: {run_answer:?}"
            );
        }
    }
}
