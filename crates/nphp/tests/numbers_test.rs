//! Numbers and the operators on them, epic 17 (#127), story 2, in both
//! modes: numbers written as PHP writes them (`0x1A`, `0b101`, `017`,
//! `0o17`, `1_000`), `**`, `+` and `~` before a value, `&`, `|`, `^`,
//! `<<`, `>>` with PHP's order of operators, a whole number that gets too
//! big, INF, NAN and -0.0, PHP's constants of numbers, and where PHP stops.
//! Each answer is what `php -n` 8.5.13 gives; every pair of number-like
//! values is checked against PHP in
//! `comparison/same_output/number_operators.php`.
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
        std::env::temp_dir().join(format!("nphp-number-{}-{test_name}", std::process::id()));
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

/// The ticket's numbers and operators, their order, numbers too big for
/// 64 bits, INF and NAN, the constants, shifts past 63, operators on
/// strings byte by byte, and PHP's conversions with their messages.
#[test]
fn run_like_php() {
    check_answer(
        "ticket-numbers",
        &[(
            "main.php",
            "<?php\necho 0x1A, ' ', 0b101, ' ', 017, ' ', 0o17, ' ', 1_000_000, ' ', 1e3, ' ', .5e-3, \"\\n\";\n",
        )],
        (0, "26 5 15 15 1000000 1000 0.0005\n", ""),
    );
    // One digit past what 64 bits hold, in a file and in eval's code: a
    // float, and no sum past 64 bits on the way.
    check_answer(
        "longest-numbers",
        &[(
            "main.php",
            "<?php\necho 0xFFFFFFFFFFFFFFFF, ' ', 0x7FFFFFFFFFFFFFFF, ' ', 9999999999999999999, ' ', 9223372036854775807, \"\\n\";\necho eval('return 0xFFFFFFFFFFFFFFFF;'), ' ', eval('return 0x7FFFFFFFFFFFFFFF;'), ' ', eval('return 0x0000000000000000001;'), \"\\n\";\necho eval('return 9999999999999999999;'), ' ', eval('return 9223372036854775807;'), ' ', eval('return 123456789012345678;'), \"\\n\";\n",
        )],
        (
            0,
            "1.844674407371E+19 9223372036854775807 1.0E+19 9223372036854775807\n1.844674407371E+19 9223372036854775807 1\n1.0E+19 9223372036854775807 123456789012345678\n",
            "",
        ),
    );
    check_answer(
        "ticket-operators",
        &[(
            "main.php",
            "<?php\necho 2 ** 10, ' ', +'5', ' ', ~5, ' ', 6 & 3, ' ', 6 | 3, ' ', 6 ^ 3, ' ', 1 << 4, ' ', -16 >> 2, \"\\n\";\n",
        )],
        (0, "1024 5 -6 2 7 5 16 -4\n", ""),
    );
    check_answer(
        "operator-order",
        &[(
            "main.php",
            "<?php\necho 2 ** 3 ** 2, ' ', -2 ** 2, ' ', (-2) ** 2, ' ', 2 ** -1, ' ', 1 + 2 << 3, ' ', 1 | 2 & 3, ' ', 1 ^ 3 | 4, ' ', '1' . 2 << 1, ' ', 3 & 1 == 1, ' ', 2 * 3 ** 2, ' ', ~1 + 1, ' ', -~1, \"\\n\";\n",
        )],
        (0, "512 -4 4 0.5 24 3 6 14 1 18 -1 2\n", ""),
    );
    check_answer(
        "too-big",
        &[(
            "main.php",
            "<?php\n$a = PHP_INT_MAX;\necho $a + 1, ' ', $a * 2, ' ', 2 ** 63, ' ', 2 ** 62, ' ', (-2) ** 63, ' ', 3 ** 40, ' ', 7 ** 22, ' ', 0xFFFFFFFFFFFFFFFF, ' ', 9223372036854775808, ' ', -9223372036854775808, \"\\n\";\n",
        )],
        (
            0,
            "9.2233720368548E+18 1.844674407371E+19 9.2233720368548E+18 4611686018427387904 -9223372036854775808 1.2157665459057E+19 3909821048582988049 1.844674407371E+19 9.2233720368548E+18 -9.2233720368548E+18\n",
            "",
        ),
    );
    check_answer(
        "special-floats",
        &[(
            "main.php",
            "<?php\necho INF, ' ', -INF, ' ', -0.0, ' ', 1e308 * 10, ' ', PHP_FLOAT_MAX * -2, ' ', 0 ** -1, \"\\n\";\necho NAN, \"\\n\";\n",
        )],
        (
            0,
            "INF -INF -0 INF -INF \nDeprecated: Power of base 0 and negative exponent is deprecated in ROOT/main.php on line 2\nINF\n\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 3\nNAN\n",
            "",
        ),
    );
    check_answer(
        "constants",
        &[(
            "main.php",
            "<?php\necho PHP_INT_MAX, ' ', PHP_INT_MIN, ' ', PHP_FLOAT_EPSILON, ' ', PHP_FLOAT_MAX, ' ', PHP_FLOAT_MIN, ' ', PHP_FLOAT_DIG, ' ', INF, ' ', PHP_EOL;\necho constant('PHP_INT_MAX'), defined('NAN'), constant('PHP_EOL') === \"\\n\", PHP_INT_MIN === -PHP_INT_MAX - 1, \"\\n\";\n",
        )],
        (
            0,
            "9223372036854775807 -9223372036854775808 2.2204460492503E-16 1.7976931348623E+308 2.2250738585072E-308 15 INF \n9223372036854775807111\n",
            "",
        ),
    );
    check_answer(
        "shifts",
        &[(
            "main.php",
            "<?php\n$one = 1; $big = 64;\necho $one << 63, ' ', $one << $big, ' ', -8 >> $big, ' ', 8 >> $big, ' ', PHP_INT_MIN >> 63, ' ', '8' >> '1', \"\\n\";\n",
        )],
        (0, "-9223372036854775808 0 -1 0 -1 4\n", ""),
    );
    check_answer(
        "string-bits",
        &[(
            "main.php",
            "<?php\n$a = 'abc'; $b = 'AB ';\necho $a & $b, '|', '12' | '3', '|', 'ab' ^ '  ', '|', ~~'xyz', '|', ~'' === '', \"\\n\";\n",
        )],
        (0, "AB |32|AB|xyz|1\n", ""),
    );
    check_answer(
        "conversions",
        &[(
            "main.php",
            "<?php\necho 7.5 & 3, ' ', '5 apples' | 0, ' ', '1.9' % 2, ' ', '1e30' >> 70, ' ', INF | 0, ' ', ~2.5, \"\\n\";\n",
        )],
        (
            0,
            "\nDeprecated: Implicit conversion from float 7.5 to int loses precision in ROOT/main.php on line 2\n3 \nWarning: A non-numeric value encountered in ROOT/main.php on line 2\n5 \nDeprecated: Implicit conversion from float-string \"1.9\" to int loses precision in ROOT/main.php on line 2\n1 \nDeprecated: Implicit conversion from float-string \"1e30\" to int loses precision in ROOT/main.php on line 2\n0 \nWarning: The float INF is not representable as an int, cast occurred in ROOT/main.php on line 2\n0 \nDeprecated: Implicit conversion from float 2.5 to int loses precision in ROOT/main.php on line 2\n-3\n",
            "",
        ),
    );
}

/// A shift by a negative number, `%` by 0, `~` on null or true, and
/// operands that are no numbers: PHP's uncaught errors, with the left
/// side's warning before the right side fails.
#[test]
fn stop_where_php_stops() {
    check_answer(
        "negative-shift",
        &[(
            "main.php",
            "<?php\nfunction shift_by($count) {\n    return 1 << $count;\n}\necho 'before ';\necho shift_by(-1);\necho 'after';\n",
        )],
        (
            255,
            "before \nFatal error: Uncaught ArithmeticError: Bit shift by negative number in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(6): shift_by(-1)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "modulo-by-zero",
        &[("main.php", "<?php\n$zero = 0;\necho 5 % $zero;\n")],
        (
            255,
            "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "bit-not-null",
        &[("main.php", "<?php\n$n = null;\necho ~$n;\n")],
        (
            255,
            "\nFatal error: Uncaught TypeError: Cannot perform bitwise not on null in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "bit-not-true",
        &[("main.php", "<?php\necho ~true;\n")],
        (
            255,
            "\nFatal error: Uncaught TypeError: Cannot perform bitwise not on true in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "text-shift",
        &[("main.php", "<?php\necho 'a' << 1;\n")],
        (
            255,
            "\nFatal error: Uncaught TypeError: Unsupported operand types: string << int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "text-power",
        &[("main.php", "<?php\n$x = 'x';\necho $x ** 2;\n")],
        (
            255,
            "\nFatal error: Uncaught TypeError: Unsupported operand types: string ** int in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "text-plus",
        &[("main.php", "<?php\necho +'abc';\n")],
        (
            255,
            "\nFatal error: Uncaught TypeError: Unsupported operand types: string * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "left-warns-first",
        &[("main.php", "<?php\necho '5 apples' % 'abc';\n")],
        (
            255,
            "\nWarning: A non-numeric value encountered in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: Unsupported operand types: string % string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
}

/// A number PHP can't read is refused the same way in both modes, before
/// anything runs; one nphp doesn't understand yet is refused as such.
#[test]
fn refuse_broken_numbers() {
    check_answer(
        "invalid-octal",
        &[("main.php", "<?php\necho 1;\necho 08;\n")],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: syntax error: Invalid numeric literal in main.php on line 3\n",
        ),
    );
}

/// The functions on numbers given an array, or `min` and `max` given one
/// value that is none: PHP's message, and the call in its trace.
#[test]
fn refuse_wrong_arguments() {
    for (case_index, (call_text, error_text, shown_call)) in [
        (
            "min([])",
            "ValueError: min(): Argument #1 ($value) must contain at least one element",
            "min(Array)",
        ),
        (
            "max([])",
            "ValueError: max(): Argument #1 ($value) must contain at least one element",
            "max(Array)",
        ),
        (
            "min(true)",
            "TypeError: min(): Argument #1 ($value) must be of type array, true given",
            "min(true)",
        ),
        (
            "max(false)",
            "TypeError: max(): Argument #1 ($value) must be of type array, false given",
            "max(false)",
        ),
        (
            "min(1.5)",
            "TypeError: min(): Argument #1 ($value) must be of type array, float given",
            "min(1.5)",
        ),
        (
            "abs([])",
            "TypeError: abs(): Argument #1 ($num) must be of type int|float, array given",
            "abs(Array)",
        ),
        (
            "round(1, [2])",
            "TypeError: round(): Argument #2 ($precision) must be of type int, array given",
            "round(1, Array)",
        ),
        (
            "sqrt([1])",
            "TypeError: sqrt(): Argument #1 ($num) must be of type float, array given",
            "sqrt(Array)",
        ),
        (
            "pow([1], 2)",
            "TypeError: Unsupported operand types: array ** int",
            "pow(Array, 2)",
        ),
        (
            "intdiv(1, [1])",
            "TypeError: intdiv(): Argument #2 ($num2) must be of type int, array given",
            "intdiv(1, Array)",
        ),
        (
            "hexdec([])",
            "TypeError: hexdec(): Argument #1 ($hex_string) must be of type string, array given",
            "hexdec(Array)",
        ),
        (
            "dechex([])",
            "TypeError: dechex(): Argument #1 ($num) must be of type int, array given",
            "dechex(Array)",
        ),
        (
            "base_convert([], 2, 10)",
            "TypeError: base_convert(): Argument #1 ($num) must be of type string, array given",
            "base_convert(Array, 2, 10)",
        ),
        (
            "mt_rand([], 1)",
            "TypeError: mt_rand(): Argument #1 ($min) must be of type int, array given",
            "mt_rand(Array, 1)",
        ),
        (
            "mt_srand([])",
            "TypeError: mt_srand(): Argument #1 ($seed) must be of type ?int, array given",
            "mt_srand(Array)",
        ),
        (
            "count(true)",
            "TypeError: count(): Argument #1 ($value) must be of type Countable|array, true given",
            "",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // An error of an operator has no call of its own in the trace.
        let trace_text = if shown_call.is_empty() {
            "#0 {main}".to_string()
        } else {
            format!("#0 ROOT/main.php(2): {shown_call}\n#1 {{main}}")
        };
        check_answer(
            &format!("wrong-argument-{case_index}"),
            &[("main.php", &format!("<?php\necho {call_text};\n"))],
            (
                FAILURE_EXIT_CODE,
                &format!(
                    "\nFatal error: Uncaught {error_text} in ROOT/main.php:2\nStack trace:\n{trace_text}\n  thrown in ROOT/main.php on line 2\n"
                ),
                "",
            ),
        );
    }
}

/// PHP's functions on numbers called from a file with `strict_types`: a
/// value of another type stops the script, `null` too, but for a whole
/// number given for a float; and so in a call by a name worked out, by
/// `call_user_func` and with a value given by name. What the calls that
/// fit give is checked by `comparison/same_output/strict_numbers.php`.
#[test]
fn stop_numbers_under_strict_types() {
    for (case_index, (call_text, error_text, shown_call)) in [
        (
            "abs('5')",
            "abs(): Argument #1 ($num) must be of type int|float, string given",
            "abs('5')",
        ),
        (
            "sqrt(null)",
            "sqrt(): Argument #1 ($num) must be of type float, null given",
            "sqrt(NULL)",
        ),
        (
            "round(2.5, true)",
            "round(): Argument #2 ($precision) must be of type int, true given",
            "round(2.5, true)",
        ),
        (
            "intdiv(7, 2.0)",
            "intdiv(): Argument #2 ($num2) must be of type int, float given",
            "intdiv(7, 2.0)",
        ),
        (
            "hexdec(10)",
            "hexdec(): Argument #1 ($hex_string) must be of type string, int given",
            "hexdec(10)",
        ),
        (
            "dechex('10')",
            "dechex(): Argument #1 ($num) must be of type int, string given",
            "dechex('10')",
        ),
        (
            "mt_rand('1', 2)",
            "mt_rand(): Argument #1 ($min) must be of type int, string given",
            "mt_rand('1', 2)",
        ),
        (
            "fmod(7, $number_text)",
            "fmod(): Argument #2 ($num2) must be of type float, string given",
            "fmod(7, '16')",
        ),
        (
            "$function_name($number_text)",
            "sqrt(): Argument #1 ($num) must be of type float, string given",
            "sqrt('16')",
        ),
        (
            "$function_name(num: $number_text)",
            "sqrt(): Argument #1 ($num) must be of type float, string given",
            "sqrt('16')",
        ),
        (
            "call_user_func('floor', $number_text)",
            "floor(): Argument #1 ($num) must be of type int|float, string given",
            "floor('16')",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        check_answer(
            &format!("strict-argument-{case_index}"),
            &[(
                "main.php",
                &format!(
                    "<?php\ndeclare(strict_types=1);\n$function_name = 'sqrt'; $number_text = '16';\necho sqrt(16), max('5', 4), \"\\n\";\necho {call_text};\n"
                ),
            )],
            (
                FAILURE_EXIT_CODE,
                &format!(
                    "45\n\nFatal error: Uncaught TypeError: {error_text} in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(5): {shown_call}\n#1 {{main}}\n  thrown in ROOT/main.php on line 5\n"
                ),
                "",
            ),
        );
    }
}
