//! `eval`, epic 15 (#107), story 5, in both modes: what a script prints,
//! where nphp stops as PHP stops, a compiled program run alone and as a
//! web server, and hostile scripts. What PHP prints for the same scripts
//! is checked in `comparison/same_output/eval.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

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
        std::env::temp_dir().join(format!("nphp-eval-{}-{test_name}", std::process::id()));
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

/// Runs `main.php` in interpreter mode and as a compiled program, and
/// checks that both give the same answer; gives it.
fn run_both_modes(test_name: &str, script_text: impl AsRef<[u8]>) -> RunAnswer {
    let test_folder = create_test_folder(test_name);
    std::fs::write(test_folder.join("main.php"), script_text).expect("test file");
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
    script_text: &str,
    (exit_code, output_text, error_text): (i32, &str, &str),
) {
    let run_answer = run_both_modes(test_name, script_text);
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

/// The ticket's examples, the scope's variables (read, changed, made, and
/// found by name), `?>` text, what `eval` gives, and `eval` inside `eval`.
#[test]
fn run_code_from_eval() {
    check_answer(
        "ticket",
        "<?php\nfunction apply_rule($unit_price, $price_rule) {\n    eval($price_rule);\n    return $total_price;\n}\necho apply_rule(4, '$total_price = $unit_price * 3;'), \"\\n\";\neval('function double_price($net_price) { return $net_price * 2; }');\necho double_price(4), \"\\n\";",
        (0, "12\n8\n", ""),
    );
    check_answer(
        "variables",
        "<?php\n$a = 1;\neval('$b = $a + 1; $a++;');\necho $a, $b;\n$x = 'y';\neval('$$x = 5;');\necho $y, $$x;\nfunction keep_local() { $own = 'o'; eval('$own = $own . \"k\"; $fresh = 4;'); $n = 'fresh'; echo $own, $fresh, $$n; }\nkeep_local();",
        (0, "2255ok44", ""),
    );
    check_answer(
        "recursion",
        "<?php\nfunction r($n) { $v = 'x' . $n; eval('$w = $v . \"!\";'); if ($n > 0) { r($n - 1); } echo $w; }\nr(3);",
        (0, "x0!x1!x2!x3!", ""),
    );
    check_answer(
        "text-and-values",
        "<?php\neval('?>text<?php echo 2;');\neval('?>only');\necho eval('echo 1; return 2; echo 3;');\necho eval('return \"s\" . 1.5;'), eval('return null;') === null, eval('echo 9;') === null, eval('') === false;\necho eval('return eval(\"return 7;\") + 1;');",
        (0, "text2only12s1.519118", ""),
    );
    check_answer(
        "loops",
        "<?php\n$i = 0;\neval('for ($j = 0; $j < 3; $j++) { $i = $i + $j; echo $j; }');\necho ' ', $i, $j;\nfor ($k = 0; $k < 1000; $k++) { eval('$i = $i + 1;'); }\necho ' ', $i;",
        (0, "012 33 1003", ""),
    );
}

/// A variable code from `eval` makes keeps its own name, and the scope's
/// variables keep theirs; a variable the scope made by name, which the
/// script never names, is one the code reads by its name. PHP 8.5.13
/// prints the same.
#[test]
fn share_variables_made_by_name() {
    check_answer(
        "made-in-eval",
        "<?php\n$first_value = 1;\neval('$made_value = 5;');\n$name_text = 'made_value';\necho $first_value, ' ', $$name_text, \"\\n\";\nfunction keep_own() { $own_value = 'o'; eval('$other_value = 7;'); $name_text = 'other_value'; echo $own_value, $$name_text, \"\\n\"; }\nkeep_own();",
        (0, "1 5\no7\n", ""),
    );
    check_answer(
        "made-by-name",
        "<?php\n$eval_total = 0;\nfor ($loop_index = 0; $loop_index < 3; $loop_index++) {\n    $name_text = 'eval_' . 'value';\n    $$name_text = $loop_index;\n    $eval_total = $eval_total + eval('return $eval_value * 2;');\n}\necho $eval_total, ' ', $loop_index, \"\\n\";\nfunction read_made() { $name_text = 'inner_value'; $$name_text = 4; return eval('$inner_value++; return $inner_value;') . $$name_text; }\necho read_made(), \"\\n\";",
        (0, "6 3\n55\n", ""),
    ); // Code that names a variable gets it; code that finds variables by
    // name, or runs code from `eval`, reaches all of them; a function it
    // declares has its own.
    check_answer(
        "reached-variables",
        "<?php\n$first_value = 1;\n$second_value = 2;\n$third_value = 3;\n$name_text = 'second_value';\neval('$first_value++;');\neval('$$name_text = 20;');\neval('eval(\\'$third_value = 30;\\');');\neval('function read_own() { $first_value = 9; return $first_value; }');\necho $first_value, ' ', $second_value, ' ', $third_value, ' ', read_own(), ' ', $first_value, \"\\n\";\nfunction scope_test() { $local_value = 5; $other_value = 6; eval('$local_value = $local_value * 2;'); return $local_value + $other_value; }\necho scope_test(), \"\\n\";\n",
        (0, "2 20 30 9 2\n16\n", ""),
    );
}

/// Code from `eval` that runs again is kept (`eval_code_store.rs`), but
/// only for its place and scope: the same text, at another place or in
/// another scope, gives what PHP 8.5.13 gives, and a function it declares
/// again is PHP's error.
#[test]
fn run_same_code_again() {
    check_answer(
        "same-code",
        "<?php\nfunction run_code($code_text) { $local_value = 'f'; return eval($code_text); }\n$local_value = 't';\n$result_text = '';\nfor ($loop_index = 0; $loop_index < 40; $loop_index++) {\n    $result_text = $result_text . eval('return ' . ($loop_index % 20) . ';') . ',';\n    $result_text = $result_text . eval('return $local_value . __LINE__;');\n    $result_text = $result_text . run_code('return $local_value . __LINE__;') . ' ';\n}\necho $result_text, \"\\n\";\nif (eval('return __FILE__;') === eval('return __FILE__;')) { echo \"same\\n\"; }\nfor ($loop_index = 0; $loop_index < 2; $loop_index++) {\n    eval('function made_once() { return 1; }');\n    echo made_once(), \"\\n\";\n}\n",
        (
            255,
            "0,t1f1 1,t1f1 2,t1f1 3,t1f1 4,t1f1 5,t1f1 6,t1f1 7,t1f1 8,t1f1 9,t1f1 10,t1f1 11,t1f1 12,t1f1 13,t1f1 14,t1f1 15,t1f1 16,t1f1 17,t1f1 18,t1f1 19,t1f1 0,t1f1 1,t1f1 2,t1f1 3,t1f1 4,t1f1 5,t1f1 6,t1f1 7,t1f1 8,t1f1 9,t1f1 10,t1f1 11,t1f1 12,t1f1 13,t1f1 14,t1f1 15,t1f1 16,t1f1 17,t1f1 18,t1f1 19,t1f1 \nsame\n1\n\nFatal error: Cannot redeclare function made_once() (previously declared in ROOT/main.php(13) : eval()'d code:1) in ROOT/main.php(13) : eval()'d code on line 1\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
}

/// Short functions called across `eval` run with no interpreter once they
/// were read, when the values allow it (`quick_bodies.rs`): PHP 8.5.13
/// prints the same for whole numbers, for what is none, for a number too
/// large, for a value past the parameters, and for a trace.
#[test]
fn call_short_functions_again() {
    let function_text = "eval('function add_to(&$total, $added) { $total += $added; return $total; } function read_own($given) { return $own - $given; } function &pick_item(&$list, $key) { return $list[$key]; }');\nfunction own_add(&$total, $added) { $total += $added; }\n";
    check_answer(
        "short-values",
        &format!(
            "<?php\n{function_text}foreach ([1, 2.5, '7', 1, PHP_INT_MAX, 1] as $given) {{\n    $total = 1;\n    echo add_to($total, $given), ' ', $total, ' ';\n    eval('own_add($total, $given);');\n    echo $total, ' ', add_to($given, $given), \"\\n\";\n}}\n"
        ),
        (
            0,
            "2 2 3 2\n3.5 3.5 6 5\n8 8 15 14\n2 2 3 2\n9.2233720368548E+18 9.2233720368548E+18 1.844674407371E+19 1.844674407371E+19\n2 2 3 2\n",
            "",
        ),
    );
    check_answer(
        "short-elements",
        &format!(
            "<?php\n{function_text}$copies = [];\nfor ($turn = 0; $turn < 3; $turn++) {{\n    $list = [1, 'k' => 2];\n    $copy = $list;\n    foreach ([0, 'k', 'new'] as $key) {{\n        $item = &pick_item($list, $key);\n        $item = $turn . $key;\n        unset($item);\n    }}\n    echo $list[0], $list['k'], $list['new'], $copy[0], $copy['k'], count($copy), \"\\n\";\n}}\n"
        ),
        (0, "000k0new122\n101k1new122\n202k2new122\n", ""),
    );
    let warning_text =
        "\nWarning: Undefined variable $own in ROOT/main.php(2) : eval()'d code on line 1\n";
    check_answer(
        "short-extras",
        &format!(
            "<?php\n{function_text}for ($turn = 0; $turn < 3; $turn++) {{ echo read_own($turn, 100), \"\\n\"; }}\n"
        ),
        (
            0,
            &format!("{warning_text}0\n{warning_text}-1\n{warning_text}-2\n"),
            "",
        ),
    );
    check_answer(
        "short-trace",
        &format!(
            "<?php\n{function_text}$total = 1;\nfor ($turn = 0; $turn < 3; $turn++) {{\n    add_to($total, $turn);\n    if ($turn === 2) {{ add_to($total, []); }}\n}}\n"
        ),
        (
            255,
            "\nFatal error: Uncaught TypeError: Unsupported operand types: int + array in ROOT/main.php(2) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(7): add_to(4, Array)\n#1 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 1\n",
            "",
        ),
    );
}

/// More texts than there is room to keep, texts too long to keep, and kept
/// code that makes a variable in two scopes: what PHP 8.5.13 gives.
#[test]
fn keep_code_within_limits() {
    check_answer(
        "kept-code-limits",
        "<?php\n$code_total = 0;\nfor ($loop_index = 0; $loop_index < 40000; $loop_index++) {\n    $code_number = ($loop_index * 7919) % 12000;\n    $code_total = $code_total + eval('return ' . $code_number . ' + 1;');\n}\necho $code_total, \"\\n\";\n$padding_text = '';\nfor ($loop_index = 0; $loop_index < 5000; $loop_index++) {\n    $padding_text = $padding_text . ' ';\n}\n$long_total = 0;\nfor ($loop_index = 0; $loop_index < 3; $loop_index++) {\n    $long_total = $long_total + eval($padding_text . 'return ' . $loop_index . ' + __LINE__;');\n}\necho $long_total, \"\\n\";\nfunction make_copy($copy_number) { eval('$made_copy = ' . ($copy_number % 3) . ';'); return $made_copy; }\n$copy_text = '';\nfor ($loop_index = 0; $loop_index < 9; $loop_index++) {\n    eval('$made_copy = ' . ($loop_index % 3) . ' * 10;');\n    $copy_text = $copy_text . make_copy($loop_index) . $made_copy . ' ';\n}\necho $copy_text, \"\\n\";\n",
        (0, "240016000\n6\n00 110 220 00 110 220 00 110 220 \n", ""),
    );
}

/// Functions code from `eval` declares, called from the script (by their
/// names as written, and found by name), and the script's functions
/// called from that code; constants both make; output in order.
/// Code from `eval` inside `eval` runs as fast code does elsewhere
/// (epic 15, story 8): a loop's two remainders and its jump in one step,
/// with a float that takes the slower way, a constant read from its
/// cache, and calls by name, from an `eval` inside a loop of an `eval`
/// too. PHP 8.5.13 prints the same.
#[test]
fn run_eval_inside_eval() {
    check_answer(
        "nested",
        "<?php\nfunction make_label($v) { return 'n' . $v; }\ndefine('SCALE_DIVISOR', 8);\n$inner = '$even_count = 0; $float_total = 0.5; $last_label = \"\"; $label_function = \"make_label\";\nfor ($i = 0; $i < 1000; $i++) {\n    $v = $i % 100;\n    if ($v % 2 == 0) { $float_total = $float_total + $v / SCALE_DIVISOR; $even_count++; }\n    elseif ($v < 10) { $last_label = $label_function($v); }\n}\n$w = 7.0; $odd = $w % 5;\nreturn $even_count . \" \" . $float_total . \" \" . $last_label . \" \" . $odd;';\necho eval('return eval($inner);'), \"\\n\";\necho eval('$name = \"make_label\"; $r = \"\"; for ($k = 0; $k < 3; $k++) { $r = $r . eval(\\'return $name($k) . SCALE_DIVISOR;\\'); } return $r;'), \"\\n\";\n",
        (0, "500 3063 n9 2\nn08n18n28\n", ""),
    );
}

#[test]
fn share_functions_and_constants() {
    check_answer(
        "functions",
        "<?php\necho function_exists('later'), '/';\neval('function later($v) { return $v * 2; }');\necho function_exists('LATER'), later(2), LATER(3), call_user_func('later', 4), is_callable('later');\n$f = 'later';\necho $f(5);",
        (0, "/1468110", ""),
    );
    check_answer(
        "calls-both-ways",
        "<?php\nfunction twice($v) { return $v * 2; }\neval('function quad($v) { return twice(twice($v)); }');\necho quad(3), ' ', eval('return quad(1) + twice(1);'), \"\\n\";\neval('function fib($n) { if ($n < 2) { return $n; } return fib($n - 1) + fib($n - 2); }');\necho fib(15);",
        (0, "12 6\n610", ""),
    );
    check_answer(
        "output-order",
        "<?php\nfunction outer() { echo 'o'; return eval('return inner_one() . \"i\";'); }\necho 'a';\neval('echo \"b\"; function inner_one() { echo \"n\"; return \"r\"; }');\necho outer(), 'e';",
        (0, "abonrie", ""),
    );
    check_answer(
        "constants",
        "<?php\neval('define(\"K\", 5);');\necho K, defined('K'), '|';\ndefine('M', 'em');\neval('echo M, constant(\"K\"), defined(\"M\");');",
        (0, "51|em51", ""),
    );
}

/// A function code from `eval` declared, called with named arguments and
/// with too few after a table of thousands of keys was written and read:
/// what the program keeps for its large tables and for its code from
/// `eval` are not in one place.
#[test]
fn keep_eval_beside_large_tables() {
    let run_answer = run_both_modes(
        "large_tables",
        r#"<?php
eval('function join_pair($left, $right = 5) { return $left * 10 + $right; }');
$items = [];
$total = 0;
for ($index = 0; $index < 3000; $index++) {
    $items['some key ' . $index] = $index;
}
for ($index = 0; $index < 4000; $index++) {
    $total += $items['some key ' . $index] ?? 1;
}
echo $total, "\n";
$name = 'join_pair';
echo join_pair(right: 2, left: 1), ' ', $name(right: 3, left: 4), "\n";
echo join_pair();
"#,
    );
    // Both modes gave this; the numbers and the message are PHP's.
    assert_eq!(run_answer.exit_code, Some(255));
    let output_text = run_answer.output_text;
    assert!(output_text.starts_with("4499500\n12 43\n"), "{output_text}");
    let message_text = "Too few arguments to function join_pair(), 0 passed in";
    assert!(output_text.contains(message_text), "{output_text}");
    let place_text = "ROOT/main.php(2) : eval()'d code:1";
    assert!(output_text.contains(place_text), "{output_text}");
}

/// Where PHP stops (or warns), nphp stops with its message, at that
/// moment: what was printed before stays printed.
#[test]
fn stop_where_php_stops() {
    for (test_name, script_text, expected_answer) in [
        (
            "unset-variable",
            "<?php\necho 'a';\neval('echo 1; $z = $undefined + 1;');",
            (
                0,
                "a1\nWarning: Undefined variable $undefined in ROOT/main.php(3) : eval()'d code on line 1\n",
                "",
            ),
        ),
        (
            "syntax",
            "<?php\necho 'a';\neval(\"echo 1;\\necho 1 +;\");",
            (
                FAILURE_EXIT_CODE,
                "a",
                "nphp: syntax error: unexpected \";\", expecting a value in main.php(3) : eval()'d code on line 2\n",
            ),
        ),
        (
            "php-tag",
            "<?php\neval('<?php echo 1;');",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: syntax error: unexpected \"<\", expecting a value in main.php(2) : eval()'d code on line 1\n",
            ),
        ),
        (
            "not-supported",
            "<?php\necho 'a';\neval('echo 1, strlen(2);');",
            (
                FAILURE_EXIT_CODE,
                "a",
                "nphp: not supported: the function \"strlen()\" (only rand() and the functions the script declares are) in main.php(3) : eval()'d code on line 1\n",
            ),
        ),
        (
            "redeclare-script",
            "<?php\nfunction g() {}\neval('function g() {}');",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Cannot redeclare function g() (previously declared in ROOT/main.php:2) in ROOT/main.php(3) : eval()'d code on line 1\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "redeclare-eval",
            "<?php\neval('function z1() {}');\neval(\"\\n\\nfunction Z1() {}\");",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Cannot redeclare function Z1() (previously declared in ROOT/main.php(2) : eval()'d code:1) in ROOT/main.php(3) : eval()'d code on line 3\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "undefined-function",
            "<?php\neval('nope();');",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Call to undefined function nope() in ROOT/main.php(2) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(2): eval()\n#1 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 1\n",
                "",
            ),
        ),
        (
            "called-early",
            "<?php\necho 'a';\nlater();\neval('function later() {}');",
            (
                FAILURE_EXIT_CODE,
                "a\nFatal error: Uncaught Error: Call to undefined function later() in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "script-function-fails",
            "<?php\nfunction bad() { return $q; }\necho 'x';\neval('echo 2; bad();');",
            (
                0,
                "x2\nWarning: Undefined variable $q in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "too-few-values",
            "<?php\neval('function few($a) { return $a; }');\necho few();",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function few(), 0 passed in ROOT/main.php on line 3 and exactly 1 expected in ROOT/main.php(2) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(3): few()\n#1 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 1\n",
                "",
            ),
        ),
    ] {
        check_answer(test_name, script_text, expected_answer);
    }
    let nesting_answer = run_both_modes("nesting", "<?php\n$c = 'eval($c);';\neval($c);");
    assert_eq!(nesting_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert!(
        nesting_answer.error_text.starts_with(
            "nphp: error: eval and include, with calls between their code and the script, nest more than 64 deep in main.php(3) : eval()'d code(1) : "
        ),
        "{}",
        nesting_answer.error_text
    );
}

/// A compiled program that uses `eval` runs alone: from another folder,
/// with no environment (no nphp, no PHP to find).
#[test]
fn run_compiled_program_alone() {
    let test_folder = create_test_folder("alone");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php\neval('function shown($v) { return \"v\" . $v; }');\necho shown(eval('return 6 * 7;'));",
    )
    .expect("test file");
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_output = Command::new(test_folder.join("main"))
        .current_dir(std::env::temp_dir())
        .env_clear()
        .output_within_limit()
        .expect("the program runs");
    let _ = std::fs::remove_dir_all(&test_folder);
    assert_eq!(
        describe_output(program_output),
        RunAnswer {
            exit_code: Some(0),
            output_text: "v42".to_string(),
            error_text: String::new(),
        }
    );
}

/// The server a compiled program has: each request starts again, with no
/// function or constant code from `eval` made in another request.
#[test]
fn serve_code_from_eval() {
    let test_folder = create_test_folder("server");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php\necho function_exists('per_request'), '-';\neval('function per_request($v) { return $v * 2; } define(\"ONCE\", 1);');\necho per_request(21), ONCE;",
    )
    .expect("test file");
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "server"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    // Below Linux's ephemeral ports (32768 and up by default), so that a
    // client's socket never takes it before the server listens on it.
    let server_port = (10_000 + (std::process::id() % 20_000) as u16..32_768)
        .find(|&port_number| TcpListener::bind(("127.0.0.1", port_number)).is_ok())
        .expect("a free port");
    let server_process = Command::new(test_folder.join("server"))
        .current_dir(&test_folder)
        .args(["--http", &format!("127.0.0.1:{server_port}")])
        .stdout(Stdio::null())
        .spawn()
        .expect("the server starts");
    let running_server = RunningServer(server_process);
    let first_answer = send_http_get(server_port, "/main.php");
    let second_answer = send_http_get(server_port, "/main.php");
    drop(running_server);
    let _ = std::fs::remove_dir_all(&test_folder);
    for answer_text in [first_answer, second_answer] {
        assert!(answer_text.starts_with("HTTP/1.1 200"), "{answer_text}");
        assert!(answer_text.ends_with("\r\n\r\n-421"), "{answer_text}");
    }
}

/// An error in a function of the script that code from `eval` called: the
/// stack trace has the function's frame at its place in the code, and the
/// `eval`, once for each `eval` it is inside; a function for the end then
/// runs, and `exit` in such a function ends the script as anywhere.
#[test]
fn trace_calls_from_eval() {
    check_answer(
        "called-trace",
        "<?php\nfunction show($given) {\n    echo count($given), \"\\n\";\n    in_array(1, 'x');\n}\neval('show([1]);');\n",
        (
            255,
            "1\n\nFatal error: Uncaught TypeError: in_array(): Argument #2 ($haystack) must be of type array, string given in ROOT/main.php:4\nStack trace:\n#0 ROOT/main.php(4): in_array(1, 'x')\n#1 ROOT/main.php(6) : eval()'d code(1): show(Array)\n#2 ROOT/main.php(6): eval()\n#3 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "nested-trace",
        "<?php\nfunction outer_call($n) { eval('inner_call($n);'); }\nfunction inner_call(int $n) { return $n; }\nfunction last_call() { echo 'end'; eval('stop_call();'); echo 'never'; }\nfunction stop_call() { exit(3); }\nregister_shutdown_function('last_call');\neval('outer_call(\"a\\0b\");');\n",
        (
            3,
            "\nFatal error: Uncaught TypeError: inner_call(): Argument #1 ($n) must be of type int, string given, called in ROOT/main.php(2) : eval()'d code on line 1 and defined in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(2) : eval()'d code(1): inner_call('a\\x00b')\n#1 ROOT/main.php(2): eval()\n#2 ROOT/main.php(7) : eval()'d code(1): outer_call('a\\x00b')\n#3 ROOT/main.php(7): eval()\n#4 {main}\n  thrown in ROOT/main.php on line 3\nend",
            "",
        ),
    );
}

/// Code of 1 MiB, code with bytes that aren't UTF-8, deep nesting inside
/// the code, and ten thousand pieces of code: a result or an error, never
/// a crash.
#[test]
fn survive_hostile_eval() {
    check_answer(
        "large-code",
        "<?php\n$code = '$n = 0;';\nfor ($i = 0; $i < 17; $i++) { $code = $code . $code; }\neval($code . 'echo \"big\";');",
        (0, "big", ""),
    );
    let mut byte_script = b"<?php\neval(\"echo '".to_vec();
    byte_script.extend_from_slice(&[0xFF, 0xFE]);
    byte_script.extend_from_slice(b"';\");");
    let byte_answer = run_both_modes("not-utf8", byte_script);
    assert_eq!(byte_answer.output_text, "\u{fffd}\u{fffd}");
    let deep_answer = run_both_modes(
        "deep-code",
        format!(
            "<?php\neval('echo {}1{};');",
            "(".repeat(5000),
            ")".repeat(5000)
        ),
    );
    assert_eq!(deep_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert!(
        deep_answer
            .error_text
            .contains("main.php(2) : eval()'d code on line 1"),
        "{}",
        deep_answer.error_text
    );
    check_answer(
        "many-pieces",
        "<?php\n$total = 0;\nfor ($i = 0; $i < 10000; $i++) { eval('function f' . $i . '() { return 1; }'); }\nfor ($i = 0; $i < 10000; $i++) { $total = $total + call_user_func('f' . $i); }\necho $total;",
        (0, "10000", ""),
    );
}

/// 100,000 different pieces of code (improvement 15.1, #202): each read
/// on its own, as there is no cache of code, and the memory they used
/// given back, so a script holds no more after the last than after the
/// thousandth. Code read from inside the tags (as `eval` reads it now)
/// still leaves them with `?>` and ends at the code's last byte.
#[test]
fn hold_no_memory_for_eval() {
    check_answer(
        "many-different",
        "<?php
$total = 0;
for ($i = 0; $i < 100000; $i++) {
    $total = $total + eval('return ' . $i . ' + $i - ' . $i . ';');
    if ($i == 999) { $first_memory = memory_get_usage(); }
}
echo $total, ' ', memory_get_usage() - $first_memory < 65536;",
        (0, "4999950000 1", ""),
    );
    check_answer(
        "code-ends",
        "<?php
$abcdefghijklmnop = 16;
$v = 1;
echo eval('return $abcdefghijklmnop;'), eval('return $v;'), eval('return 1;');
eval('echo 2?>3<?php echo 4;');
eval('?>5<?= 6 ?>');
eval('echo 7;?>');
echo eval('RETURN $v+$v;');",
        (0, "16112345672", ""),
    );
}

/// The references and the closures that code from `eval` leaves in values of
/// its own (epic 19) are given back when it ends, as strings and arrays are.
#[test]
fn hold_no_references_for_eval() {
    for (check_name, code_text) in [
        ("left-references", "static $s = [1]; $s[] = 2;"),
        (
            "left-closures",
            "(fn($x) => $x + $i)(1); $f = fn() => 1; $f();",
        ),
    ] {
        check_answer(
            check_name,
            &format!(
                "<?php
function run_code($turn_count) {{
    for ($i = 0; $i < $turn_count; $i++) {{
        eval('{code_text}');
    }}
}}
run_code(1000);
$first_memory = memory_get_usage();
run_code(20000);
echo memory_get_usage() - $first_memory < 65536;"
            ),
            (0, "1", ""),
        );
    }
}

/// Code of 60 MiB, as the ticket asks. Each mode gives the result, or
/// stops with an error that names the file and the line of the `eval`
/// and keeps what was printed before it (PHP's for its memory limit, as
/// PHP stops too, or nphp's own): never a crash, and never an
/// exit with no message (a compiled program's heap can't hold what the
/// reader makes of code this large).
#[test]
fn survive_sixty_mib_eval() {
    let script_text = "<?php\necho \"built\\n\";\n$block = 'echo 1; ';\nfor ($i = 0; $i < 19; $i++) { $block = $block . $block; }\n$code = '';\nfor ($i = 0; $i < 15; $i++) { $code = $code . $block; }\neval($code);\necho \"\\nend\";";
    let test_folder = create_test_folder("sixty-mib");
    std::fs::write(test_folder.join("main.php"), script_text).expect("test file");
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &["main.php"]));
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_answer = describe_output(
        Command::new(test_folder.join("main"))
            .current_dir(&test_folder)
            .output_within_limit()
            .expect("the program runs"),
    );
    let _ = std::fs::remove_dir_all(&test_folder);
    let result_text = format!("built\n{}\nend", "1".repeat(60 << 20 >> 3));
    for (mode_name, run_answer) in [
        ("interpreter", interpreter_answer),
        ("compiled", program_answer),
    ] {
        if run_answer.exit_code == Some(0) {
            assert!(
                run_answer.output_text == result_text,
                "{mode_name}: {}",
                run_answer.error_text
            );
            assert_eq!(run_answer.error_text, "", "{mode_name}");
        } else if run_answer.output_text.starts_with("built\n\nFatal error: ") {
            // PHP's memory limit (epic 16, story 5), as PHP itself stops.
            assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{mode_name}");
            assert!(
                run_answer.output_text.starts_with(
                    "built\n\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate "
                ) && run_answer.output_text.ends_with("main.php on line 7\nStack trace:\n#0 {main}\n"),
                "{mode_name}: {}",
                run_answer.output_text
            );
            assert_eq!(run_answer.error_text, "", "{mode_name}");
        } else {
            assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{mode_name}");
            assert_eq!(run_answer.output_text, "built\n", "{mode_name}");
            assert_eq!(
                run_answer.error_text,
                "nphp: error: not enough memory to run the code of eval() in main.php on line 7\n",
                "{mode_name}"
            );
        }
    }
}

/// Stops the server when the test ends, also when it fails.
struct RunningServer(Child);

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `GET request_target` to the server, once it takes connections: the
/// whole answer.
fn send_http_get(server_port: u16, request_target: &str) -> String {
    let start_time = Instant::now();
    let mut server_stream = loop {
        match TcpStream::connect(("127.0.0.1", server_port)) {
            Ok(server_stream) => break server_stream,
            Err(_) if start_time.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(connect_error) => panic!("the server takes no connection: {connect_error}"),
        }
    };
    server_stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    server_stream
        .write_all(
            format!(
                "GET {request_target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .expect("the request is sent");
    let mut answer_bytes = Vec::new();
    let _ = server_stream.read_to_end(&mut answer_bytes);
    String::from_utf8_lossy(&answer_bytes).into_owned()
}
