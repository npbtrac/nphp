//! Functions written in PHP (epic 14, #108), in both modes: what a call
//! prints, where a call stops the script as PHP stops it, what is refused
//! before the script runs, and hostile scripts. What PHP prints for the
//! same scripts is checked in `comparison/same_output/functions.php`.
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
        std::env::temp_dir().join(format!("nphp-function-{}-{test_name}", std::process::id()));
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

/// The manual tests' script: a call above its declaration, in another
/// case, and a parameter that is a copy.
#[test]
fn call_functions_in_both_modes() {
    check_answer(
        "declare-call",
        &[(
            "main.php",
            "<?php\nshow_tax(100, 8);\nShow_Tax(50, 10);\nfunction show_tax($net_price, $tax_percent) {\n    $net_price = $net_price + $net_price * $tax_percent / 100;\n    echo $net_price, \"\\n\";\n}\n$net_price = 1;\nshow_tax($net_price, 0);\necho $net_price;\n",
        )],
        (0, "108\n55\n1\n1", ""),
    );
    // The same variable name inside and outside, a string parameter, a
    // call alone and in an expression.
    check_answer(
        "own-variables",
        &[(
            "main.php",
            "<?php\nfunction join_label($label_text) { $label_text = $label_text . '!'; echo $label_text; }\n$label_text = 'n' . 9;\njoin_label($label_text);\necho $label_text, join_label('x') === null;",
        )],
        (0, "n9!n9x!1", ""),
    );
}

/// `return` gives a value or none, ends the call at any depth inside
/// `if`, `while` and `for`, and moves a string out of the frame.
#[test]
fn return_from_functions() {
    check_answer(
        "return-forms",
        &[(
            "main.php",
            "<?php\nfunction add_two($first_number, $second_number) { return $first_number + $second_number; }\nfunction give_nothing() { return; }\nfunction end_alone() { }\nfunction name_item($item_number) { $item_name = 'n' . $item_number; return $item_name; }\nfunction give_constant() { return 'fixed'; }\necho add_two(2, 3), give_nothing() === null, end_alone() === null, name_item(9), give_constant(), 1.5, \"\\n\";\n$total_value = 1;\nfor ($i = 0; $i < 5; $i++) { $total_value = add_two($total_value, $i); }\necho $total_value, ' ', add_two(1, 2) + add_two(3, 4) . name_item(1);\n",
        )],
        (0, "511n9fixed1.5\n11 10n1", ""),
    );
    check_answer(
        "return-nested",
        &[(
            "main.php",
            "<?php\nfunction find_place($wanted_number) {\n    $outer_count = 0;\n    while (true) {\n        if ($outer_count > 3) {\n            for ($j = 0; $j < 10; $j++) {\n                if ($j == $wanted_number) { return $outer_count * 100 + $j; }\n            }\n            return -1;\n        }\n        $outer_count++;\n    }\n    echo 'never';\n}\necho find_place(5), ' ', find_place(20);\n",
        )],
        (0, "405 -1", ""),
    );
    // A string given back stays the caller's after the frame ends.
    check_answer(
        "return-string",
        &[(
            "main.php",
            "<?php\nfunction give_back($given_text) { return $given_text; }\n$first_text = 'abc';\n$second_text = give_back($first_text);\n$first_text = 'x';\necho $first_text, $second_text, give_back($second_text . 'd');\n",
        )],
        (0, "xabcabcd", ""),
    );
    check_answer(
        "return-unset",
        &[(
            "main.php",
            "<?php\nfunction give_missing() {\n    return\n        $missing_value;\n}\necho 'before';\ngive_missing();\n",
        )],
        (
            0,
            "before\nWarning: Undefined variable $missing_value in ROOT/main.php on line 4\n",
            "",
        ),
    );
}

/// A function that calls itself 100,000 deep, and two that call each
/// other 150,000 deep, give their results in both modes; each call has
/// its own variables.
#[test]
fn recurse_deep_in_both_modes() {
    check_answer(
        "recurse-deep",
        &[(
            "main.php",
            "<?php\nfunction sum_down($count_value) {\n    if ($count_value == 0) { return 0; }\n    $own_value = $count_value;\n    $rest_sum = sum_down($count_value - 1);\n    return $own_value + $rest_sum;\n}\nfunction is_even_count($count_value) {\n    if ($count_value == 0) { return true; }\n    return is_odd_count($count_value - 1);\n}\nfunction is_odd_count($count_value) {\n    if ($count_value == 0) { return false; }\n    return is_even_count($count_value - 1);\n}\necho sum_down(100000), ' ', is_even_count(150000), ' ', is_odd_count(150000) === false, ' ', is_odd_count(7);\n",
        )],
        (0, "5000050000 1 1 1", ""),
    );
}

/// Calls without end run out of memory, as in PHP (epic 16, story 5);
/// with no memory limit, calls with large frames stop at nphp's own
/// limit, when their variables would take more than 1 GiB; in both modes, with the file
/// and the line, and what was printed stays.
#[test]
fn stop_calls_too_deep() {
    let variable_list = (0..3000)
        .map(|variable_index| format!("$v{variable_index} = {variable_index};\n"))
        .collect::<String>();
    check_answer(
        "large-frames",
        &[(
            "main.php",
            &format!(
                "<?php\nfunction fill_frame($call_count) {{\n{variable_list}    return fill_frame($call_count + 1);\n}}\necho 'before';\nini_set('memory_limit', '-1');\nfill_frame(1);\n"
            ),
        )],
        (
            FAILURE_EXIT_CODE,
            "before",
            "nphp: error: calls nested so deep that their variables take more than 1024 MiB, in fill_frame() in main.php on line 3003\n",
        ),
    );
}

/// The cases where PHP stops when the call is reached: what the script
/// printed before stays printed.
#[test]
fn stop_where_php_stops() {
    check_answer(
        "too-few",
        &[(
            "main.php",
            "<?php\necho 'before';\nfunction add_two($first_number, $second_number) { echo 1; }\nadd_two(1\n);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "before\nFatal error: Uncaught ArgumentCountError: Too few arguments to function add_two(), 1 passed in ROOT/main.php on line 4 and exactly 2 expected in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(4): add_two(1)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "undefined",
        &[(
            "main.php",
            "<?php\necho 'before';\nmissing_function(print_note());\nfunction print_note() { echo 'note'; }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "before\nFatal error: Uncaught Error: Call to undefined function missing_function() in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    // PHP warns and goes on with null; nphp stops, as for every variable
    // read before it has a value.
    check_answer(
        "caller-variable",
        &[(
            "main.php",
            "<?php\n$item_count = 3;\nfunction show_count() {\n    echo $item_count;\n}\necho 'before';\nshow_count();\n",
        )],
        (
            0,
            "before\nWarning: Undefined variable $item_count in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "unset-argument",
        &[(
            "main.php",
            "<?php\nfunction show_one($first_value) { echo $first_value; }\nshow_one(1, $missing_value);\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $missing_value in ROOT/main.php on line 3\n1",
            "",
        ),
    );
    // Calls without end run out of memory, in both modes; how deep they
    // got is nphp's own.
    check_answer(
        "without-end",
        &[(
            "main.php",
            "<?php\nfunction call_again() {\n    call_again();\n}\necho 'before';\ncall_again();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "before\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 80 bytes) in ROOT/main.php on line 3\nStack trace:\n#0 ROOT/main.php(3): call_again()\n#1 {main}\n",
            "",
        ),
    );
}

/// Small functions are copied into their callers, and calls of plain
/// variables run in one step: a failure still names the caller's
/// variable and line, or the function's line, in both modes.
#[test]
fn stop_in_fast_calls() {
    let function_text = "<?php\nfunction add_one($number_value) {\n    return $number_value + 1;\n}\nfunction count_down($count_value) {\n    $count_value = $count_value + 1;\n    while ($count_value > 0) { $count_value--; }\n    return $count_value;\n}\necho 'before';\n";
    for (test_name, call_text, expected_answer) in [
        (
            "copied-unset",
            "echo add_one(\n    $missing_value);\n",
            (
                0,
                "before\nWarning: Undefined variable $missing_value in ROOT/main.php on line 12\n1",
                "",
            ),
        ),
        (
            "copied-failure",
            "echo add_one('abc');\n",
            (
                FAILURE_EXIT_CODE,
                "before\nFatal error: Uncaught TypeError: Unsupported operand types: string + int in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(11): add_one('abc')\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "direct-unset",
            "echo count_down(\n    $missing_value);\n",
            (
                0,
                "before\nWarning: Undefined variable $missing_value in ROOT/main.php on line 12\n0",
                "",
            ),
        ),
        (
            "direct-failure",
            "echo count_down('abc');\n",
            (
                FAILURE_EXIT_CODE,
                "before\nFatal error: Uncaught TypeError: Unsupported operand types: string + int in ROOT/main.php:6\nStack trace:\n#0 ROOT/main.php(11): count_down('abc')\n#1 {main}\n  thrown in ROOT/main.php on line 6\n",
                "",
            ),
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", &format!("{function_text}{call_text}"))],
            expected_answer,
        );
    }
}

/// What PHP refuses before the script runs, and what is not on the list
/// yet: refused before anything runs, with the file and the line.
#[test]
fn refuse_before_running() {
    for (test_name, script_text, expected_answer) in [
        (
            "twice",
            "<?php\nfunction add_two($a, $b) {}\nfunction ADD_TWO($a, $b) {}\n",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Cannot redeclare function ADD_TWO() (previously declared in ROOT/main.php:2) in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "rand",
            "<?php echo 1;\nfunction rand($low_number, $high_number) {}\n",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Cannot redeclare function rand() in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "strlen",
            "<?php echo 1;\nfunction strlen($text) {}\n",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Cannot redeclare function strlen() in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "parameter-twice",
            "<?php echo 1;\nfunction add_two($first_number,\n $first_number) {}\n",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Redefinition of parameter $first_number in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "built-in",
            "<?php echo 1;\necho strlen('a');\nfunction strlen_two() {}\n",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: the function \"strlen()\" (only rand() and the functions the script declares are) in main.php on line 2\n",
            ),
        ),
        (
            "type",
            "<?php function add_two(int $a) {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a type of a parameter in main.php on line 1\n",
            ),
        ),
        (
            "nullable",
            "<?php function add_two(?int $a) {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a type of a parameter in main.php on line 1\n",
            ),
        ),
        (
            "result-type",
            "<?php function add_two($a): int {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a type of a function's result in main.php on line 1\n",
            ),
        ),
        (
            "reference",
            "<?php function add_two(&$a) {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a parameter by reference (\"&\") in main.php on line 1\n",
            ),
        ),
        (
            "reference-result",
            "<?php function &add_two($a) {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a function that gives a reference (\"&\") in main.php on line 1\n",
            ),
        ),
        (
            "variadic",
            "<?php function add_two(...$a) {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a parameter with \"...\" in main.php on line 1\n",
            ),
        ),
        (
            "spread",
            "<?php function add_two($a) {}\nadd_two(...$b);",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: \"...\" in a call in main.php on line 2\n",
            ),
        ),
        (
            "static",
            "<?php function add_two() { static $a; }",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: the keyword \"static\" in main.php on line 1\n",
            ),
        ),
        (
            "global",
            "<?php function add_two() { global $a; }",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: the keyword \"global\" in main.php on line 1\n",
            ),
        ),
        (
            "closure",
            "<?php $add_two = function ($a) {};",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a function without a name in main.php on line 1\n",
            ),
        ),
        (
            "arrow",
            "<?php $add_two = fn ($a) => $a;",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a function without a name in main.php on line 1\n",
            ),
        ),
        (
            "inside-if",
            "<?php if (true) {\n function add_two() {}\n}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a function declared inside if, while, for or another function in main.php on line 2\n",
            ),
        ),
        (
            "inside-function",
            "<?php function add_two() {\n function add_three() {}\n}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: not supported: a function declared inside if, while, for or another function in main.php on line 2\n",
            ),
        ),
        (
            "keyword-name",
            "<?php function echo() {}",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: syntax error: unexpected \"echo\", expecting a function's name in main.php on line 1\n",
            ),
        ),
        (
            "return-value",
            "<?php function add_two($a) { $b = return $a; }",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: syntax error: unexpected \"return\" in main.php on line 1\n",
            ),
        ),
        (
            "return-without-end",
            "<?php function add_two($a) { return $a }",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: syntax error: unexpected \"}\", expecting \";\" in main.php on line 1\n",
            ),
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text), ("other.php", "<?php echo 1;")],
            expected_answer,
        );
    }
    // A `return` at a file's top level ends the file (epic 15, story 6,
    // tested in `include_path_test.rs`).
    // PHP stops when the include runs; nphp refuses it before.
    check_answer(
        "two-files",
        &[
            (
                "main.php",
                "<?php\nfunction add_two() {}\ninclude 'other.php';",
            ),
            ("other.php", "<?php\nfunction ADD_TWO() {}\n"),
        ],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: not supported: the function ADD_TWO() declared in two files in other.php on line 2\n",
        ),
    );
    check_answer(
        "twice-in-included",
        &[
            ("main.php", "<?php include 'other.php';"),
            (
                "other.php",
                "<?php\nfunction add_two() {}\nfunction add_two() {}\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Cannot redeclare function add_two() (previously declared in ROOT/other.php:2) in ROOT/other.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
}

/// An included file's functions exist from the moment its include runs,
/// can be called above their declaration inside it, and a compiled
/// program holds them; an include inside a function gives the file that
/// function's variables.
#[test]
fn call_included_functions() {
    let helper_text = "<?php\necho shout_text('early'), \"\\n\";\nfunction add_two($first_number, $second_number) { return $first_number + $second_number; }\nfunction shout_text($given_text) { return $given_text . '!'; }\n";
    let view_text = "<?php\necho '[', $title_text, ' ', $page_count, \"]\\n\";\n$page_count = $page_count + 10;\n";
    check_answer(
        "included-functions",
        &[
            (
                "main.php",
                "<?php\nif (true) { include 'helpers.php'; }\necho add_two(1, 2), ' ', SHOUT_TEXT('hi'), \"\\n\";\nfunction load_view($title_text) {\n    $page_count = 3;\n    include 'view.php';\n    return $page_count;\n}\necho load_view('Home'), \"\\n\";\necho load_view('About'), \"\\n\";\n$title_text = 'top';\n$page_count = 0;\ninclude 'view.php';\necho $page_count;\n",
            ),
            ("helpers.php", helper_text),
            ("view.php", view_text),
        ],
        (
            0,
            "early!\n3 hi!\n[Home 3]\n13\n[About 3]\n13\n[top 0]\n10",
            "",
        ),
    );
    // A function's include switches the file's functions on for the
    // whole script.
    check_answer(
        "function-include",
        &[
            (
                "main.php",
                "<?php\nfunction load_helpers() { include 'helpers.php'; return add_two(5, 5); }\necho load_helpers(), ' ', add_two(1, 1);\n",
            ),
            ("helpers.php", helper_text),
        ],
        (0, "early!\n10 2", ""),
    );
    // A program compiled from these files runs with no PHP file next to
    // it.
    let test_folder = create_test_folder("no-files");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php\ninclude 'helpers.php';\necho add_two(20, 22);\n",
    )
    .expect("test file");
    std::fs::write(test_folder.join("helpers.php"), helper_text).expect("test file");
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_path = std::env::temp_dir().join(format!(
        "nphp-function-{}-moved-program",
        std::process::id()
    ));
    std::fs::rename(test_folder.join("main"), &program_path).expect("the program moves");
    let _ = std::fs::remove_dir_all(&test_folder);
    let program_output = Command::new(&program_path)
        .output_within_limit()
        .expect("the program runs");
    let _ = std::fs::remove_file(&program_path);
    assert_eq!(
        String::from_utf8_lossy(&program_output.stdout),
        "early!\n42"
    );
}

/// An included file's function called before its include has run, and a
/// file that declares a function included a second time, stop the script
/// where PHP stops it, in both modes.
#[test]
fn stop_included_functions() {
    let helper_text = "<?php\nfunction add_two($first_number, $second_number) {\n    return $first_number + $second_number;\n}\n";
    check_answer(
        "call-before-include",
        &[
            (
                "main.php",
                "<?php\necho 'before';\necho add_two(1, 2);\ninclude 'helpers.php';\n",
            ),
            ("helpers.php", helper_text),
        ],
        (
            FAILURE_EXIT_CODE,
            "before\nFatal error: Uncaught Error: Call to undefined function add_two() in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "include-twice",
        &[
            (
                "main.php",
                "<?php\ninclude 'helpers.php';\necho add_two(1, 2);\ninclude 'helpers.php';\n",
            ),
            ("helpers.php", helper_text),
        ],
        (
            FAILURE_EXIT_CODE,
            "3\nFatal error: Cannot redeclare function add_two() (previously declared in ROOT/helpers.php:2) in ROOT/helpers.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    // Once by the script and once by a function: still twice.
    check_answer(
        "include-script-and-function",
        &[
            (
                "main.php",
                "<?php\nfunction load_helpers() { include 'helpers.php'; }\ninclude 'helpers.php';\necho add_two(2, 2);\nload_helpers();\n",
            ),
            ("helpers.php", helper_text),
        ],
        (
            FAILURE_EXIT_CODE,
            "4\nFatal error: Cannot redeclare function add_two() (previously declared in ROOT/helpers.php:2) in ROOT/helpers.php on line 2\nStack trace:\n#0 ROOT/main.php(5): load_helpers()\n#1 {main}\n",
            "",
        ),
    );
}

/// Hostile scripts give an error or a result in both modes, never a
/// crash: thousands of parameters and values, and calls nested deep in
/// one expression.
#[test]
fn survive_hostile_functions() {
    let parameter_list = (0..5000)
        .map(|parameter_index| format!("$p{parameter_index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let value_list = (0..5000)
        .map(|value_index| value_index.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let many_script = format!(
        "<?php\nfunction take_many({parameter_list}) {{ echo $p0, $p4999; }}\ntake_many({value_list});\nfunction take_one($p0) {{ echo $p0; }}\ntake_one({value_list});\n"
    );
    check_answer("many", &[("main.php", &many_script)], (0, "049990", ""));
    let nested_script = format!(
        "<?php\nfunction pass_on($a) {{ }}\npass_on({}1{});",
        "pass_on(".repeat(2000),
        ")".repeat(2000)
    );
    check_answer(
        "nested",
        &[("main.php", &nested_script)],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: not supported: nesting deeper than 1000 levels in main.php on line 3\n",
        ),
    );
    // A call nested in the values of others, a few hundred deep, each
    // with a large frame: a result, not a crash.
    let wide_script = format!(
        "<?php\nfunction pass_on({parameter_list}) {{ }}\npass_on({}1{});\necho 'done';",
        "pass_on(".repeat(300),
        ")".repeat(300)
    );
    check_answer(
        "wide",
        &[("main.php", &wide_script)],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function pass_on(), 1 passed in ROOT/main.php on line 3 and exactly 5000 expected in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): pass_on(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
}

/// A string or a number worked out for a call whose body is copied is
/// there for the stack trace of a failure in it, though one step of the
/// body alone reads it (epic 19, with improvement 18.1).
#[test]
fn traces_values_read_once() {
    for (test_name, body_text, passed_value, shown_value) in [
        (
            "cast",
            "$b = (int) $a; return $b % 0;",
            "(string) $n",
            "'5'",
        ),
        ("cut", "return (int) $a % 0;", "$n . ' x'", "'5 x'"),
        (
            "same",
            "$b = $a === 'n5'; return $b % 0;",
            "'n' . $n",
            "'n5'",
        ),
        (
            "choice",
            "if ($a === 'q5') { return 1; } return 5 % 0;",
            "'n' . $n",
            "'n5'",
        ),
        ("sum", "$b = $a * 2; return $b % 0;", "$n + 1", "6"),
    ] {
        for call_text in [
            "$n = rand(5, 5); echo f(VALUE);",
            "for ($i = 0; $i < 3; $i++) { $n = 5 + rand(0, 0); if ($i > 1) { echo f(VALUE); } }",
        ] {
            let script_text = format!(
                "<?php\nfunction f($a) {{ {body_text} }}\n{}\n",
                call_text.replace("VALUE", passed_value)
            );
            let run_answer = run_both_modes(
                &format!("trace-{test_name}-{}", call_text.len()),
                &[("main.php", &script_text)],
            );
            assert!(
                run_answer.output_text.contains(&format!(
                    "#0 ROOT/main.php(3): f({shown_value})\n#1 {{main}}"
                )),
                "{script_text}: {}",
                run_answer.output_text
            );
        }
    }
}
