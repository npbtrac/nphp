//! Giving a variable a value in every way, epic 17 (#127), story 3, in
//! both modes: `+=` and the other operators that work on the variable's
//! value, `??=`, `++` and `--` before and after a variable, giving a value
//! inside an expression, and all of it on a variable found by its name.
//! Each answer is what `php -n` 8.5.13 gives; every operator on every pair
//! of values is checked against PHP in
//! `comparison/same_output/assign_operators.php`.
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
        std::env::temp_dir().join(format!("nphp-assign-{}-{test_name}", std::process::id()));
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

/// Each operator that gives a variable a value, as a statement and as a value,
/// on numbers, strings and variables that may have no value.
#[test]
fn run_every_operator() {
    check_answer(
        "operators",
        &[(
            "main.php",
            "<?php\n$a = 7; $a += 3; echo $a, ' '; $a -= 4; echo $a, ' '; $a *= 5; echo $a, ' '; $a /= 4; echo $a, ' '; $a %= 4; echo $a, ' '; $a **= 5; echo $a, ' ';\n$a &= 250; echo $a, ' '; $a |= 8; echo $a, ' '; $a ^= 3; echo $a, ' '; $a <<= 4; echo $a, ' '; $a >>= 2; echo $a, ' '; $a .= 'x'; echo $a, \"\\n\";\n$b = 9223372036854775807; $b += 1; echo $b, ' '; $c = '5'; $c += '1.5'; echo $c, ' '; $d = 'ab'; $d ^= 'AB'; echo $d === '  ', \"\\n\";\necho $a = 5, $a += 2, $a .= 'z', ' ', ($a .= '!') . $a, \"\\n\";\n",
        )],
        (
            0,
            "10 6 30 7.5 \nDeprecated: Implicit conversion from float 7.5 to int loses precision in ROOT/main.php on line 2\n3 243 242 250 249 3984 996 996x\n9.2233720368548E+18 6.5 1\n577z 7z!7z!\n",
            "",
        ),
    );
    check_answer(
        "fill",
        &[(
            "main.php",
            "<?php\nfunction find_text($text) { echo '(', $text, ')'; return $text; }\n$a ??= find_text('first'); $a ??= find_text('never'); echo $a, ' ';\n$b = null; echo $b ??= find_text('null'), ' '; $c = false; $c ??= find_text('never'); echo $c === false, ' ';\n$d ??= $e ??= find_text('both'); echo $d, $e, ' '; $f ??= null; echo $f === null, \"\\n\";\n$g ??= $missing;\n",
        )],
        (
            0,
            "(first)first (null)null 1 (both)bothboth 1\n\nWarning: Undefined variable $missing in ROOT/main.php on line 6\n",
            "",
        ),
    );
    check_answer(
        "growing-strings",
        &[(
            "main.php",
            "<?php\n$long_text = ''; for ($i = 0; $i < 300000; $i++) { $long_text .= 'abcdefgh'; }\n$kept_text = $long_text; $long_text .= 'end'; echo $kept_text === $long_text, '-', $long_text === $kept_text . 'end', ' ';\n$s = 'ab'; $s .= $s; $s .= $s .= 'c'; $s .= 1; $s .= 2.5; $s .= true; $s .= null; echo $s, ' ';\necho eval('$t = \"\"; for ($i = 0; $i < 200000; $i++) { $t .= $i; } return $t === \"\";') === false, ' ';\nfor ($i = 0; $i < 3; $i++) { $word = 'same'; $word .= $i; echo $word; }\necho \"\\n\";\n",
        )],
        (0, "-1 ababcababc12.51 1 same0same1same2\n", ""),
    );
}

/// Giving a value is a value, and binds to the variable just before it,
/// wherever it is (`!$a = 0`, `1 + $c = 3`).
#[test]
fn nest_in_expressions() {
    check_answer(
        "values",
        &[(
            "main.php",
            "<?php\nfunction find_item($number) { if ($number > 2) { return false; } return $number; }\n$a = $b = $c = 1; echo $a, $b, $c, ' ';\n$i = 0; while (($found_item = find_item($i++)) !== false) { echo $found_item; } echo ' ';\nif (!$none = find_item(9)) { echo 'none '; }\necho 1 + $d = 3 + 4, $d, ' ', -$e = 2, $e, ' ', 2 ** $f = 3, $f, ' ';\n$a && $g = 5 || 1; echo $g === true, ' ';\n$x = 1; $x += $x += $x; echo $x, ' '; $y = 5; $y -= $y -= 2; echo $y, ' '; $z = 5; $z += ($z = 7); echo $z, ' ', ($z += 1) + ($z += 1), \"\\n\";\n$p = 2; $q = 3; $p **= $q **= 2; echo $p, ' ', $q, ' '; $w = 2; $w *= 3 + 4; echo $w, \"\\n\";\n",
        )],
        (0, "111 012 none 87 -22 83 1 4 0 14 31\n512 9 14\n", ""),
    );
}

/// `++` and `--` before and after a variable, on every type of value.
#[test]
fn step_before_and_after() {
    check_answer(
        "steps",
        &[(
            "main.php",
            "<?php\n$a = 5; echo ++$a, $a++, $a, --$a, $a--, $a, ' ', $a++ + ++$a, ' ', - --$a, \"\\n\";\n$b = 1.5; echo ++$b, ' ', --$b, ' '; $c = null; echo ++$c, ' '; $d = 9223372036854775807; echo ++$d, ' '; $e = '5.5'; echo ++$e, ' '; $f = '9'; echo --$f, \"\\n\";\n$g = 'a'; echo ++$g; $h = 'Az'; echo ++$h; $k = 'zZ9'; echo ++$k, \"\\n\";\n$l = ''; echo --$l; $m = null; echo --$m === null; $n = true; echo ++$n === true, \"\\n\";\nfor ($i = 0; $i < 3; ++$i) { echo $i; } for ($i = 3; $i > 0; --$i) { echo $i; } echo \"\\n\";\n++$missing; --$lost;\n",
        )],
        (
            0,
            "667665 12 -6\n2.5 1.5 1 9.2233720368548E+18 6.5 8\n\nDeprecated: Increment on non-numeric string is deprecated, use str_increment() instead in ROOT/main.php on line 4\nb\nDeprecated: Increment on non-numeric string is deprecated, use str_increment() instead in ROOT/main.php on line 4\nBa\nDeprecated: Increment on non-numeric string is deprecated, use str_increment() instead in ROOT/main.php on line 4\naaA0\n\nDeprecated: Decrement on empty string is deprecated as non-numeric in ROOT/main.php on line 5\n-1\nWarning: Decrement on type null has no effect, this will change in the next major version of PHP in ROOT/main.php on line 5\n1\nWarning: Increment on type bool has no effect, this will change in the next major version of PHP in ROOT/main.php on line 5\n1\n012321\n\nWarning: Undefined variable $missing in ROOT/main.php on line 7\n\nWarning: Undefined variable $lost in ROOT/main.php on line 7\n\nWarning: Decrement on type null has no effect, this will change in the next major version of PHP in ROOT/main.php on line 7\n",
            "",
        ),
    );
}

/// All of it on a variable found by its name, whose name is worked out once.
#[test]
fn change_by_name() {
    check_answer(
        "by-name",
        &[(
            "main.php",
            "<?php\nfunction find_name($name) { echo '<', $name, '>'; return $name; }\n$n = 'one'; $$n = 1; $$n += 1; $$n .= 'x'; echo $one, ' ', $$n .= 'y', ' ', $one, ' ';\n$n = 'two'; echo $$n ??= 5, $two, ' '; $$n ??= 6; echo ++$$n, $$n++, $two, --$$n, $$n--, $two, ' '; $$n **= 2; echo $two, \"\\n\";\n${find_name('three')} = 3; ${find_name('three')} *= 2; echo ${find_name('three')}++, ' ', ++${find_name('three')}, ' ', ${find_name('four')} ??= 4, \"\\n\";\n$n = 'one'; $$n .= ($n = 'two') . '!'; echo $one, ' ', $two, \"\\n\";\nfunction change_name($count) { $total = 1; $name = 'total'; $$name += $count; $$name <<= 2; return $total . $$name; } echo change_name(4), \"\\n\";\n$m = 'unset'; $$m += 1; echo $unset, \"\\n\"; $m = 'unset2'; echo $$m++; echo $unset2, \"\\n\"; $$nothing = 1; $$nothing2 -= 1; $$nothing3 ??= 2;\n",
        )],
        (
            0,
            "2x 2xy 2xy 55 667665 25\n<three><three><three>6 <three>8 <four>4\n2xy 25two!\n2020\n\nWarning: Undefined variable $unset in ROOT/main.php on line 8\n1\n\nWarning: Undefined variable $unset2 in ROOT/main.php on line 8\n1\n\nWarning: Undefined variable $nothing in ROOT/main.php on line 8\n\nWarning: Undefined variable $nothing2 in ROOT/main.php on line 8\n\nWarning: Undefined variable $nothing3 in ROOT/main.php on line 8\n",
            "",
        ),
    );
}

/// The same in a function, an included file, `eval` and an error handler.
#[test]
fn work_everywhere() {
    check_answer(
        "places",
        &[
            (
                "main.php",
                "<?php\nfunction sum_up($count) { $total = 0; for ($i = 0; $i < $count; ++$i) { $total += $i; } return $total; }\nfunction add_to($value, $added) { $value += $added; return $value; }\nfunction keep_default($value) { $value ??= 'default'; return $value; }\nfunction take_message($level, $message, $file, $line) { echo '[', $message, ' ', $line, ']'; return true; }\n$total = 1; include 'part.php'; echo $total, ' ', sum_up(101), ' ', add_to(1, 2), add_to('2', 0.5), ' ', keep_default(null), keep_default(0), ' ';\necho eval('$total .= \"e\"; $made ??= 4; return ++$made;'), $total, $made, \"\\n\";\nset_error_handler('take_message');\n$a += $b; $c .= $d; $e ??= $f; $g++; --$h; $$i .= 1; $k = '5 x'; $k += '6 y'; echo $k, \"\\n\";\n",
            ),
            (
                "part.php",
                "<?php\n$total += 4; $total .= 'p'; $part ??= $total; echo $part, ' ';\n",
            ),
        ],
        (
            0,
            "5p 5p 5050 32.5 default0 55pe5\n[Undefined variable $b 9][Undefined variable $a 9][Undefined variable $d 9][Undefined variable $c 9][Undefined variable $f 9][Undefined variable $g 9][Undefined variable $h 9][Decrement on type null has no effect, this will change in the next major version of PHP 9][Undefined variable $i 9][Undefined variable $ 9][A non-numeric value encountered 9][A non-numeric value encountered 9]11\n",
            "",
        ),
    );
}

/// The line a warning names, when an expression is on several.
#[test]
fn name_lines_like_php() {
    check_answer(
        "lines",
        &[(
            "main.php",
            "<?php\n$a\n +=\n $b\n ;\n$c =\n $d;\n$e\n ??=\n $f\n ;\n$n = 'made';\n$$n\n .=\n '1' .\n $g\n ;\n++\n $h\n ;\n$k = -\n $m;\n$o = $p +\n $q;\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $b in ROOT/main.php on line 4\n\nWarning: Undefined variable $a in ROOT/main.php on line 4\n\nWarning: Undefined variable $d in ROOT/main.php on line 6\n\nWarning: Undefined variable $f in ROOT/main.php on line 8\n\nWarning: Undefined variable $g in ROOT/main.php on line 16\n\nWarning: Undefined variable $made in ROOT/main.php on line 13\n\nWarning: Undefined variable $h in ROOT/main.php on line 19\n\nWarning: Undefined variable $m in ROOT/main.php on line 22\n\nWarning: Undefined variable $p in ROOT/main.php on line 24\n\nWarning: Undefined variable $q in ROOT/main.php on line 24\n",
            "",
        ),
    );
}

/// Where PHP stops.
#[test]
fn stop_like_php() {
    check_answer(
        "text-plus",
        &[("main.php", "<?php\n$a = 'abc';\n$a += 1;\necho 'no';\n")],
        (
            255,
            "\nFatal error: Uncaught TypeError: Unsupported operand types: string + int in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "zero-modulo",
        &[("main.php", "<?php\n$a = 1; echo $a;\n$a %= 0;\n")],
        (
            255,
            "1\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "zero-divide",
        &[("main.php", "<?php\n$a = 1; $n = 'a';\n$$n /= 0;\n")],
        (
            255,
            "\nFatal error: Uncaught DivisionByZeroError: Division by zero in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "shift-below-zero",
        &[("main.php", "<?php\n$a = 1;\necho $a <<= -1;\n")],
        (
            255,
            "\nFatal error: Uncaught ArithmeticError: Bit shift by negative number in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
}
/// What can't be given a value is refused before the script runs.
#[test]
fn refuse_before_running() {
    for (test_name, script_line) in [
        ("parentheses", "($a) = 5;"),
        ("name-parentheses", "($$a) = 5;"),
        ("number", "1 += 2;"),
        ("step-then-assign", "$a++ = 5;"),
        ("assign-after-step", "++$a = 5;"),
        ("step-number", "++5;"),
        ("step-twice", "++$a++;"),
        ("step-parentheses", "++($a);"),
        ("step-call", "find_item()++;"),
        ("no-value", "$a += ;"),
        ("pipe", "$a = 5 |> strlen;"),
    ] {
        let script_text = format!("<?php echo 'ran';\n$a = 1; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "", "{test_name}");
        assert!(
            run_answer.error_text.ends_with(" in main.php on line 2\n"),
            "{test_name}: {run_answer:?}"
        );
    }
}
