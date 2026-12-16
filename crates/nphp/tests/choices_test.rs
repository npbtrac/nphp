//! Comparing and choosing, epic 17 (#127), story 4, in both modes: `<=>`
//! and `<>`, `and`, `or` and `xor`, `? :`, `?:` and `??`. Each answer is
//! what `php -n` 8.5.13 gives; every pair of values is compared with PHP
//! in `comparison/same_output/order_operators.php`.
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
        std::env::temp_dir().join(format!("nphp-choice-{}-{test_name}", std::process::id()));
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

/// `<=>` and `<>`, and PHP 8's rules for values of two types: strings that
/// are numbers, with spaces around them, and `null`, `true` and `false`.
#[test]
fn order_values() {
    check_answer(
        "numbers-and-strings",
        &[(
            "main.php",
            "<?php\nfunction compare_pair($left, $right) { echo $left <=> $right, $left <> $right ? 't' : 'f', $left == $right ? 't' : 'f', $left < $right ? 't' : 'f', $left >= $right ? 't' : 'f', ' '; }\ncompare_pair('abc', 0); compare_pair('1e3', '1000'); compare_pair(' 1', 1); compare_pair('1 ', '1'); compare_pair('1 x', 1); compare_pair('', 0); compare_pair('a', 'b'); echo \"\\n\";\ncompare_pair(null, false); compare_pair(null, 'a'); compare_pair(null, ''); compare_pair(null, -1); compare_pair(true, 'a'); compare_pair(true, '0'); compare_pair(false, '0.0'); compare_pair(true, 5); echo \"\\n\";\ncompare_pair(1.5, 1); compare_pair(NAN, 1); compare_pair(1, NAN); compare_pair(NAN, 'a'); compare_pair(INF, '1e999'); compare_pair(-0.0, 0); compare_pair(PHP_INT_MAX, 9223372036854775808.0); echo \"\\n\";\necho 1 <=> 2, 'b' <=> 'a', 2 <=> 2.0, -5 <=> 5, (1 <=> 2) <=> 3, 1 + 1 <=> 2, 1 < 2 <=> true, \"\\n\";\n",
        )],
        (
            0,
            "1tfft 0ftft 0ftft 0ftft 1tfft -1tftf -1tftf \n0ftft -1tftf 0ftft -1tftf 0ftft 1tfft -1tftf 0ftft \n1tfft 1tfff 1tfff 1tfff 0ftft 0ftft 0ftft \n-110-1-100\n",
            "",
        ),
    );
    check_answer(
        "numbers-too-large",
        &[(
            "main.php",
            "<?php\nfunction compare_pair($left, $right) { echo $left <=> $right, $left == $right ? 't' : 'f', ' '; }\ncompare_pair('9223372036854775807', '9223372036854775808'); compare_pair('9223372036854775808', '9223372036854775809'); compare_pair('9223372036854775808', '9223372036854775808.0');\ncompare_pair('-9223372036854775809', '-9223372036854775810'); compare_pair('9223372036854775808', '-9223372036854775809'); compare_pair(' 9223372036854775808', '9223372036854775808'); compare_pair('1e1000', '1e1001'); compare_pair('00012345678901234567890', '12345678901234567890'); echo \"\\n\";\n",
        )],
        (0, "-1f -1f 0t -1f 1f -1f -1f -1f \n", ""),
    );
}

/// `? :`, `?:` and `??`: one side only is worked out, and `??` is quiet.
#[test]
fn choose_values() {
    check_answer(
        "choices",
        &[(
            "main.php",
            "<?php\nfunction show_call($value) { echo '(', $value, ')'; return $value; }\necho true ? show_call('a') : show_call('b'), false ? show_call('a') : show_call('b'), show_call(0) ?: show_call('c'), show_call('d') ?: show_call('e'), \"\\n\";\necho null ?? show_call('f'), show_call('g') ?? show_call('h'), $missing ?? show_call('i'), $missing ?? $lost ?? show_call('j'), \"\\n\";\necho true ? false ? 1 : 2 : 3, (false ? 1 : 0) ? 2 : 3, false ? 1 : (true ? 2 : 3), 0 ?: '' ?: 'last', \"\\n\";\n$a = 1; $b = $a ? $a + 1 : $a; $a = $a ?? 5; $c = null; $c = $c ?? $a; $d = $c ?: 9; $d = $d ?: 9; echo $a, $b, $c, $d, \"\\n\";\n$a = $x ?? $y = 4; echo $a, $y; $e = $a == 4 ? $f = 'yes' : $f = 'no'; echo $e, $f; $g = 'k' . 'l' ?? 'm'; echo $g, 1 + 1 ? 'n' : 'o', !$a ? 'p' : 'q', \"\\n\";\n",
        )],
        (
            0,
            "(a)a(b)b(0)(c)c(d)d\n(f)f(g)g(i)i(j)j\n232last\n1211\n44yesyesklnq\n",
            "",
        ),
    );
    check_answer(
        "in-loops",
        &[(
            "main.php",
            "<?php\n$odd_count = 0; $last_text = ''; $nothing = null;\nfor ($i = 0; $i < 1000; ++$i) { $odd_count += $i % 2 ? 1 : 0; $last_text = $i % 10 ?: $last_text; $total_count = ($total_count ?? 0) + ($nothing ?? $i) + ($i <=> 500); }\necho $odd_count, ' ', $last_text, ' ', $total_count, ' '; $n = 5; while ($n ?: false) { echo $n--; } $s = 'text'; for ($i = 0; $i < 3; ++$i) { $k = $s ?: 'none'; $k .= $i; $m = $nothing ?? $s; $m .= $i; echo $k, $m; } echo $s, \"\\n\";\n$limit = 3; for ($i = 0; $i < $limit; ++$i) { echo $i == $limit - 1 ? 'end' : $i; } $left = 1.5; $right = '1.5'; while ($left == $right) { ++$left; } echo $left, \"\\n\";\n",
        )],
        (
            0,
            "500 9 499499 54321text0text0text1text1text2text2text\n01end2.5\n",
            "",
        ),
    );
    check_answer(
        "strange-values",
        &[(
            "main.php",
            "<?php\necho $u1 ? 1 : 2, $u2 ?: 3, NAN ? 4 : 5, NAN ?: 6, @$u3 ? 7 : 8, @$u4 ?: 9, $u5 . 'x' ?? 'y', \"\\n\";\necho $u6 <=> $u7, $u8 <> null ? 1 : 2, \"\\n\"; $z = $u9 ?? $u10;\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $u1 in ROOT/main.php on line 2\n2\nWarning: Undefined variable $u2 in ROOT/main.php on line 2\n3\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 2\n4\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 2\n\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 2\nNAN89\nWarning: Undefined variable $u5 in ROOT/main.php on line 2\nx\n\nWarning: Undefined variable $u6 in ROOT/main.php on line 3\n\nWarning: Undefined variable $u7 in ROOT/main.php on line 3\n0\nWarning: Undefined variable $u8 in ROOT/main.php on line 3\n2\n\nWarning: Undefined variable $u10 in ROOT/main.php on line 3\n",
            "",
        ),
    );
}

/// `and`, `or` and `xor`, in any case, below giving a value.
#[test]
fn join_by_words() {
    check_answer(
        "words",
        &[(
            "main.php",
            "<?php\nfunction show_call($value) { echo '(', $value, ')'; return $value; }\n$a = true and false; $b = false or true; $c = true xor true; echo $a === true, $b === false, $c === true, ' ';\nshow_call(0) and show_call(1); show_call(1) or show_call(2); show_call(1) xor show_call(1); show_call(0) || show_call(0) AND show_call(5); echo \"\\n\";\necho (1 and 'a') === true, (0 or '') === false, (1 xor 0) === true, ('a' xor 2.5) === false, (1 < 2 xor 2 < 1) === true, (true xor !1) === true, ' ';\nif (1 or 0 and 0) { echo 'x'; } if ((1 xor 1) or 0) { echo 'no'; } if (1 xor 1 and 0) { echo 'y'; } if (0 Or 1 XoR 1) { echo 'no'; } elseif (1) { echo 'z'; } echo \"\\n\";\n$d = 0 or $d = 7; echo $d, 1 + 1 <=> 2 or 1, \"\\n\"; $n = 0; while ($n < 5 and $n !== 3) { echo $n++; } echo \"\\n\";\n$u1 and $u2; $u3 or $u4; $u5 xor $u6; NAN xor $u7;\n",
        )],
        (
            0,
            "111 (0)(1)(1)(1)(0)(0)\n111111 xyz\n71\n012\n\nWarning: Undefined variable $u1 in ROOT/main.php on line 8\n\nWarning: Undefined variable $u3 in ROOT/main.php on line 8\n\nWarning: Undefined variable $u4 in ROOT/main.php on line 8\n\nWarning: Undefined variable $u5 in ROOT/main.php on line 8\n\nWarning: Undefined variable $u6 in ROOT/main.php on line 8\n\nWarning: Undefined variable $u7 in ROOT/main.php on line 8\n\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 8\n",
            "",
        ),
    );
}

/// All of it on a variable found by its name.
#[test]
fn choose_by_name() {
    check_answer(
        "by-name",
        &[(
            "main.php",
            "<?php\nfunction find_name($name) { echo '<', $name, '>'; return $name; }\n$n = 'one'; echo $$n ?? 'none', ' '; $one = 5; echo $$n ?? 'none', $$n ?: 'zero', $$n ? 'yes' : 'no', $$n <=> 4, ' ', ${find_name('two')} ?? ${find_name('one')}, \"\\n\";\necho $$lost_name ?? 'default', \"\\n\";\n",
        )],
        (
            0,
            "none 55yes1 <two><one>5\n\nWarning: Undefined variable $lost_name in ROOT/main.php on line 4\ndefault\n",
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
                "<?php\nfunction find_size($number) { return $number > 99 ? 'big' : ($number > 9 ? 'middle' : 'small'); }\nfunction keep_default($value) { return $value ?? 'default'; }\nfunction order_pair($left, $right) { return $left <=> $right; }\nfunction test_pair($left, $right) { return ($left xor $right) ? 'one' : 'same'; }\nfunction take_message($level, $message, $file, $line) { echo '[', $message, ' ', $line, ']'; return true; }\necho find_size(5), find_size(50), find_size(500), keep_default(null), keep_default(0), order_pair(1, 2), order_pair('b', 'a'), test_pair(0, 'a'), test_pair(1, 2), \"\\n\"; include 'part.php';\necho eval('return $part ?? \"none\";'), eval('return (1 <=> 2) . ($lost ?? \"eval\") . ($part ? 1 : 2) . ($part ?: 3); '), eval('if (1 xor 0 and 1) { return \"word\"; }'), \"\\n\";\nset_error_handler('take_message');\necho $a ? 1 : 2, $b ?: 3, $c ?? 4, $d <=> 5, NAN ? 6 : 7; $e xor $f; echo \"\\n\";\n",
            ),
            (
                "part.php",
                "<?php\n$part = $part ?? 'made'; echo $part ? 'full' : 'empty', 2 <> 3 and $part, ' ';\n",
            ),
        ],
        (
            0,
            "smallmiddlebigdefault0-11onesame\nfull1 made-1eval1madeword\n[Undefined variable $a 10]2[Undefined variable $b 10]34[Undefined variable $d 10]-1[unexpected NAN value was coerced to bool 10]6[Undefined variable $e 10][Undefined variable $f 10]\n",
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
            "<?php\necho $u1\n ??\n $u2\n ;\necho $u3\n ?\n 1\n :\n $u4\n ;\necho $u5\n ?:\n $u6\n ;\n$a = true\n ?\n $u7\n : 2;\n$u8\n xor\n $u9\n ;\n$u10\n and\n 1;\necho $u11\n <=>\n $u12\n ;\necho NAN\n ? 1\n : 2;\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $u2 in ROOT/main.php on line 4\n\nWarning: Undefined variable $u3 in ROOT/main.php on line 6\n\nWarning: Undefined variable $u4 in ROOT/main.php on line 10\n\nWarning: Undefined variable $u5 in ROOT/main.php on line 12\n\nWarning: Undefined variable $u6 in ROOT/main.php on line 14\n\nWarning: Undefined variable $u7 in ROOT/main.php on line 18\n\nWarning: Undefined variable $u8 in ROOT/main.php on line 22\n\nWarning: Undefined variable $u9 in ROOT/main.php on line 22\n\nWarning: Undefined variable $u10 in ROOT/main.php on line 24\n\nWarning: Undefined variable $u11 in ROOT/main.php on line 29\n\nWarning: Undefined variable $u12 in ROOT/main.php on line 29\n0\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 31\n1",
            "",
        ),
    );
}

/// Two `? :` in a row need parentheses: PHP stops before the script runs.
#[test]
fn stop_like_php() {
    check_answer(
        "twice-full",
        &[("main.php", "<?php\necho 1;\necho true ? 1 : 2 ? 3 : 4;\n")],
        (
            255,
            "\nFatal error: Unparenthesized `a ? b : c ? d : e` is not supported. Use either `(a ? b : c) ? d : e` or `a ? b : (c ? d : e)` in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "full-then-short",
        &[("main.php", "<?php\necho 1;\necho true ? 1 : 2 ?: 4;\n")],
        (
            255,
            "\nFatal error: Unparenthesized `a ? b : c ?: d` is not supported. Use either `(a ? b : c) ?: d` or `a ? b : (c ?: d)` in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "short-then-full",
        &[("main.php", "<?php\necho 1;\necho true ?: 2 ? 3 : 4;\n")],
        (
            255,
            "\nFatal error: Unparenthesized `a ?: b ? c : d` is not supported. Use either `(a ?: b) ? c : d` or `a ?: (b ? c : d)` in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "twice-on-lines",
        &[(
            "main.php",
            "<?php\necho 1;\necho true\n ? 1\n : 2\n ? 3\n : 4;\n",
        )],
        (
            255,
            "\nFatal error: Unparenthesized `a ? b : c ? d : e` is not supported. Use either `(a ? b : c) ? d : e` or `a ? b : (c ? d : e)` in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "twice-in-eval",
        &[(
            "main.php",
            "<?php\necho 1;\neval('echo true ? 1 : 2 ? 3 : 4;');\necho 2;\n",
        )],
        (
            255,
            "1\nFatal error: Unparenthesized `a ? b : c ? d : e` is not supported. Use either `(a ? b : c) ? d : e` or `a ? b : (c ? d : e)` in ROOT/main.php(3) : eval()'d code on line 1\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "twice-in-function-eval",
        &[(
            "main.php",
            "<?php\nfunction run_code($code) { return eval($code); }\necho 1;\nrun_code('echo 5 ? 1 : 2 ?: 4;');\necho 2;\n",
        )],
        (
            255,
            "1\nFatal error: Unparenthesized `a ? b : c ?: d` is not supported. Use either `(a ? b : c) ?: d` or `a ? b : (c ?: d)` in ROOT/main.php(2) : eval()'d code on line 1\nStack trace:\n#0 ROOT/main.php(4): run_code('echo 5 ? 1 : 2 ...')\n#1 {main}\n",
            "",
        ),
    );
    check_answer(
        "twice-in-include",
        &[
            (
                "main.php",
                "<?php\necho 1;\n$part_name = 'part.php';\ninclude $part_name;\necho 2;\n",
            ),
            ("part.php", "<?php\necho 5 ?: 2 ? 3 : 4;\n"),
        ],
        (
            255,
            "1\nFatal error: Unparenthesized `a ?: b ? c : d` is not supported. Use either `(a ?: b) ? c : d` or `a ?: (b ? c : d)` in ROOT/part.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "redeclare-in-eval",
        &[(
            "main.php",
            "<?php\nfunction run_code($code) { return eval($code); }\necho 1;\nrun_code('function twice_made() {} function twice_made() {}');\necho 2;\n",
        )],
        (
            255,
            "1\nFatal error: Cannot redeclare function twice_made() (previously declared in ROOT/main.php(2) : eval()'d code:1) in ROOT/main.php(2) : eval()'d code on line 1\nStack trace:\n#0 ROOT/main.php(4): run_code('function twice_...')\n#1 {main}\n",
            "",
        ),
    );
}
/// What PHP can't read is refused before the script runs.
#[test]
fn refuse_before_running() {
    for (test_name, script_line) in [
        ("order-twice", "echo 1 <=> 2 <=> 3;"),
        ("equal-then-order", "echo 1 == 2 <=> 3;"),
        ("different-then-equal", "echo 1 <> 2 == 3;"),
        ("choice-no-other", "echo 1 ? 2;"),
        ("choice-no-value", "echo 1 ? 2 : ;"),
        ("short-no-value", "echo 1 ?: ;"),
        ("fallback-no-value", "echo $a ?? ;"),
        ("fallback-no-left", "echo ?? 1;"),
        ("colon-alone", "echo 1 : 2;"),
        ("word-first", "echo and 1;"),
        ("word-last", "1 or ;"),
        ("word-call", "xor(1, 2);"),
    ] {
        let script_text = format!("<?php echo 'ran';\n$a = 1; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "", "{test_name}");
        assert!(
            run_answer.error_text.starts_with("nphp: syntax error: ")
                && run_answer.error_text.ends_with(" in main.php on line 2\n"),
            "{test_name}: {run_answer:?}"
        );
    }
}
