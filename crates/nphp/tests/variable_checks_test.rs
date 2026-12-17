//! Casts, `isset`, `empty` and `unset`, epic 17 (#127), story 6, in both
//! modes. Each answer is what `php -n` 8.5.13 gives, except the refusals,
//! which are nphp's own words; more are in `comparison/same_output/casts.php`
//! and `variable_checks.php`.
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
        std::env::temp_dir().join(format!("nphp-check-{}-{test_name}", std::process::id()));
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

/// `(int)`, `(float)`, `(string)`, `(bool)` and `(binary)` of every kind of
/// value, with PHP's warnings at their lines.
#[test]
fn cast_values_like_php() {
    check_answer(
        "kinds",
        &[(
            "main.php",
            "<?php\n$w = '12abc'; $f = 1e19; $b = true; $z = null;\necho (int) $w, (int) '1e3', (float) ' 1.5x', (int) 3.99, (int) -3.99, (int) $b, (int) $z, '|', (float) $w, (float) $b, (float) 7, \"\\n\";\necho (string) 0.1, (string) (1 / 3), (string) 1e25, (string) true, (string) null, (string) -0.0, (binary) 5, b'x', \"\\n\";\necho (bool) '0' ? 't' : 'f', (bool) '0.0' ? 't' : 'f', (bool) 0.0 ? 't' : 'f', (bool) '' ? 't' : 'f', (bool) 'a' ? 't' : 'f', \"\\n\";\necho (int) '9223372036854775808', ' ', (int) '1e1000', ' ', (int) '-9999999999999999999', ' ', (float) '9223372036854775807', \"\\n\";\n",
        )],
        (
            0,
            "\nDeprecated: Non-canonical cast (binary) is deprecated, use the (string) cast instead in ROOT/main.php on line 4\n1210001.53-310|1217\n0.10.333333333333331.0E+251-05x\nftfft\n9223372036854775807 0 -9223372036854775808 9.2233720368548E+18\n",
            "",
        ),
    );
    check_answer(
        "too-big",
        &[(
            "main.php",
            "<?php\n$f = 1e19; $n = NAN; $i = INF;\necho (int) $f, \"\\n\";\necho (int)\n  $n, (int) $i, \"\\n\";\necho (string) $n, (bool) $n ? 1 : 2,\n  (int) NAN, \"\\n\";\necho (int) $missing, (string) $missing, (bool) $missing ? 1 : 2, \"\\n\";\n",
        )],
        (
            0,
            "\nWarning: The float 1.0E+19 is not representable as an int, cast occurred in ROOT/main.php on line 3\n-8446744073709551616\n\nWarning: The float NAN is not representable as an int, cast occurred in ROOT/main.php on line 5\n0\nWarning: The float INF is not representable as an int, cast occurred in ROOT/main.php on line 5\n0\n\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 6\nNAN\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 6\n1\nWarning: The float NAN is not representable as an int, cast occurred in ROOT/main.php on line 7\n0\n\nWarning: Undefined variable $missing in ROOT/main.php on line 8\n0\nWarning: Undefined variable $missing in ROOT/main.php on line 8\n\nWarning: Undefined variable $missing in ROOT/main.php on line 8\n2\n",
            "",
        ),
    );
    check_answer(
        "binding",
        &[(
            "main.php",
            "<?php\n$a = '3.7'; echo (int) $a + 1, -(int) $a, (int) $a ** 2, (int) -$a, !(int) '0' ? 'y' : 'n', (int) (float) $a, (int) $a . 'x', (string) 1 + 1, \"\\n\";\n$t = (int) $a === 3; echo $t ? 'same' : 'other', ( INT ) $a, (\tfloat\t) $a, \"\\n\";\nfunction get_text() { return '42 things'; } echo (int) get_text(), \"\\n\"; (void) get_text(); (void) $a; (int) $a; for ((void) $i = 0; $i < 2; (void) $i++) { echo $i; }\n",
        )],
        (0, "4-313-3y33x2\nsame33.7\n42\n01", ""),
    );
    check_answer(
        "old-names",
        &[(
            "main.php",
            "<?php\necho (integer) '5x',\n (boolean) 1, (double) '1.5';\n",
        )],
        (
            0,
            "\nDeprecated: Non-canonical cast (integer) is deprecated, use the (int) cast instead in ROOT/main.php on line 2\n\nDeprecated: Non-canonical cast (boolean) is deprecated, use the (bool) cast instead in ROOT/main.php on line 3\n\nDeprecated: Non-canonical cast (double) is deprecated, use the (float) cast instead in ROOT/main.php on line 3\n511.5",
            "",
        ),
    );
}

/// `isset` and `empty` of variables and offsets, with no warning.
#[test]
fn check_variables_like_php() {
    check_answer(
        "plain",
        &[(
            "main.php",
            "<?php\n$n = null; $z = 0; $s = 'ab'; $e = '';\necho isset($u) ? 1 : 0, isset($n) ? 1 : 0, isset($z) ? 1 : 0, isset($z, $s) ? 1 : 0, isset($z, $u) ? 1 : 0, isset($z, $s,) ? 1 : 0, \"\\n\";\necho empty($u) ? 1 : 0, empty($n) ? 1 : 0, empty($z) ? 1 : 0, empty($s) ? 1 : 0, empty($e) ? 1 : 0, empty('0') ? 1 : 0, empty(1 + 1) ? 1 : 0, \"\\n\";\necho $u ?? 'none', ' ', $n ?? 'none', \"\\n\"; if (!isset($u) && !empty($s)) { echo \"both\\n\"; }\n",
        )],
        (0, "001101\n1110110\nnone none\nboth\n", ""),
    );
    check_answer(
        "offsets",
        &[(
            "main.php",
            "<?php\n$s = 'ab'; $n = 5; $k = '1'; $x = '1x'; $f = 1.7;\necho isset($s[0]) ? 1 : 0, isset($s[2]) ? 1 : 0, isset($s[-2]) ? 1 : 0, isset($s[-3]) ? 1 : 0, isset($s[$k]) ? 1 : 0, isset($s[$x]) ? 1 : 0, isset($s['a']) ? 1 : 0, isset($n[0]) ? 1 : 0, isset($u[0][1]) ? 1 : 0, isset($s[0][0]) ? 1 : 0, \"\\n\";\necho isset($s[$f]) ? 1 : 0, empty($s[0]) ? 1 : 0, empty($s[9]) ? 1 : 0, isset($s[null]) ? 1 : 0, isset($s[true]) ? 1 : 0, \"\\n\";\n",
        )],
        (
            0,
            "1010100001\n\nDeprecated: Implicit conversion from float 1.7 to int loses precision in ROOT/main.php on line 4\n10111\n",
            "",
        ),
    );
    check_answer(
        "by-name",
        &[(
            "main.php",
            "<?php\n$n = 'one'; $one = 'x'; $two = null;\necho isset($$n) ? 1 : 0, isset(${'two'}) ? 1 : 0, isset(${'t' . 'hree'}) ? 1 : 0, empty($$n) ? 1 : 0, empty(${'three'}) ? 1 : 0, isset($$n[0]) ? 1 : 0, isset($$u) ? 1 : 0, \"\\n\";\necho isset($$n, $$u) ? 1 : 0, $$u ?? 'none';\n",
        )],
        (
            0,
            "1000110\n0\nWarning: Undefined variable $u in ROOT/main.php on line 4\nnone",
            "",
        ),
    );
}

/// `unset` in every place: the variable has no value after it.
#[test]
fn unset_variables_like_php() {
    check_answer(
        "places",
        &[(
            "main.php",
            "<?php\nfunction take_away($q) { $v = 'kept'; if ($q) { unset($v); } return $v ?? 'gone'; }\nfunction count_given() { $c = 0; for ($i = 0; $i < 9; $i++) { if ($i % 3 == 0) { $g = $i; } $c += isset($g) ? 10 : 1; unset($g); } return $c; }\nfunction name_again($n) { $one = 1; unset($$n); return $one ?? 'gone'; }\nfunction drop_argument($a, $b) { unset($a, $b); echo func_get_arg(0) ?? 'null'; return $b; }\necho take_away(0), take_away(1), count_given(), name_again('one'), name_again('two'), \"\\n\", drop_argument(1, 2), \"\\n\";\n$a = 1; unset($a, $never); echo $a, isset($a) ? 1 : 2; $a = 3; echo $a; unset($a); $a .= 'x'; echo $a, \"\\n\";\n",
        )],
        (
            0,
            "keptgone36gone1\nnull\nWarning: Undefined variable $b in ROOT/main.php on line 5\n\n\nWarning: Undefined variable $a in ROOT/main.php on line 7\n23\nWarning: Undefined variable $a in ROOT/main.php on line 7\nx\n",
            "",
        ),
    );
    check_answer(
        "code-and-files",
        &[
            (
                "main.php",
                "<?php\n$a = 1; $b = 'two'; $n = 'b';\neval('unset($a); $c = 3;'); echo isset($a) ? 1 : 2, $c; eval('unset($$n);'); echo isset($b) ? 1 : 2; $b = 4; include 'part.php'; echo isset($b) ? 1 : 2, $d; $$n = 5; $m = 'made'; $$m = 6; eval('unset($made);'); echo isset($$m) ? 1 : 2, $b, \"\\n\";\n",
            ),
            ("part.php", "<?php unset($b); $d = 'd';\n"),
        ],
        (0, "2322d25\n", ""),
    );
    check_answer(
        "offset-of-string",
        &[(
            "main.php",
            "<?php\n$s = 'ab'; $n = null; unset($n[0], $u[1]); echo 'ok'; $f = false; unset($f[0]); $k = 5; unset($s[$k]);\n",
        )],
        (
            255,
            "\nWarning: Undefined variable $u in ROOT/main.php on line 2\nok\nDeprecated: Automatic conversion of false to array is deprecated in ROOT/main.php on line 2\n\nFatal error: Uncaught Error: Cannot unset string offsets in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "offset-of-number",
        &[("main.php", "<?php\n$i = 5; unset($i[0]);\n")],
        (
            255,
            "\nFatal error: Uncaught Error: Cannot unset offset in a non-array variable in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "stack-trace",
        &[(
            "main.php",
            "<?php\nfunction fail_after($a, $b) { unset($a); return $b % 0; }\nfail_after(1, 2);\n",
        )],
        (
            255,
            "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): fail_after(NULL, 2)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
}

/// What PHP refuses when it reads the script.
#[test]
fn stop_like_php() {
    check_answer(
        "isset-of-value",
        &[("main.php", "<?php\necho isset(1);\n")],
        (
            255,
            "\nFatal error: Cannot use isset() on the result of an expression (you can use \"null !== expression\" instead) in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "isset-of-sum",
        &[("main.php", "<?php\necho 1;\necho isset($a, $b + 1);\n")],
        (
            255,
            "\nFatal error: Cannot use isset() on the result of an expression (you can use \"null !== expression\" instead) in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "unset-this",
        &[("main.php", "<?php\nunset($this);\n")],
        (
            255,
            "\nFatal error: Cannot unset $this in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "unset-cast",
        &[("main.php", "<?php\necho (unset) $a;\n")],
        (
            255,
            "\nFatal error: The (unset) cast is no longer supported in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "append-unset",
        &[("main.php", "<?php\nunset($a[]);\n")],
        (
            255,
            "\nFatal error: Cannot use [] for unsetting in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "append-isset",
        &[("main.php", "<?php\nisset($a[]);\n")],
        (
            255,
            "\nFatal error: Cannot use [] for reading in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "unset-call",
        &[(
            "main.php",
            "<?php\nfunction get_one() { return 1; }\nunset(get_one());\n",
        )],
        (
            255,
            "\nFatal error: Can't use function return value in write context in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
}

/// What is a syntax mistake, or not here yet (epics 18 and 22), in nphp's
/// own words.
#[test]
fn refuse_other_forms() {
    check_answer(
        "array",
        &[("main.php", "<?php\necho 1;\n$a = (array) 1;\n")],
        (
            255,
            "",
            "nphp: not supported: the cast \"(array)\" in main.php on line 3\n",
        ),
    );
    check_answer(
        "object",
        &[("main.php", "<?php\n$a = (object) 1;\n")],
        (
            255,
            "",
            "nphp: not supported: the cast \"(object)\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "real",
        &[("main.php", "<?php\necho (real) 1;\n")],
        (
            255,
            "",
            "nphp: syntax error: The (real) cast has been removed, use (float) instead in main.php on line 2\n",
        ),
    );
    check_answer(
        "void",
        &[("main.php", "<?php\n$a = (void) 1;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected token \"(void)\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "void-condition",
        &[("main.php", "<?php\nfor ($i = 0; (void) $i; $i++) {}\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected token \"(void)\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "empty-list",
        &[("main.php", "<?php\nisset();\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \")\", expecting a value in main.php on line 2\n",
        ),
    );
    check_answer(
        "two-empty",
        &[("main.php", "<?php\nempty($a, $b);\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \",\", expecting \")\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "unset-value",
        &[("main.php", "<?php\nunset(5);\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected number 5, expecting a variable in main.php on line 2\n",
        ),
    );
    check_answer(
        "cast-end",
        &[("main.php", "<?php\necho 5 (int);\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"(int)\", expecting \";\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "get",
        &[("main.php", "<?php\necho isset($_GET);\n")],
        (
            255,
            "",
            "nphp: not supported: the variable $_GET (an array in PHP) in main.php on line 2\n",
        ),
    );
    check_answer(
        "isset-offset",
        &[("main.php", "<?php\necho isset($a)[0];\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"[\", expecting \";\" in main.php on line 2\n",
        ),
    );
}
