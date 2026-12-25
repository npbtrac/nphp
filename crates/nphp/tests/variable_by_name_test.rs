//! A variable found by its name (`$$name`, `${...}`, epic 15, #107), in
//! both modes: what a script prints, where nphp stops as PHP warns or
//! stops, what is refused before the script runs, and hostile scripts.
//! What PHP prints for the same scripts is checked in
//! `comparison/same_output/variable_by_name.php`.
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
        std::env::temp_dir().join(format!("nphp-by-name-{}-{test_name}", std::process::id()));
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

/// The ticket's script, and names from every type of value.
#[test]
fn find_variables_by_name() {
    check_answer(
        "ticket",
        &[(
            "main.php",
            "<?php\n$field_name = 'unit_price';\n$$field_name = 4;\necho $unit_price, ' ', ${'unit' . '_price'} + 1, \"\\n\";\n",
        )],
        (0, "4 5\n", ""),
    );
    check_answer(
        "value-types",
        &[(
            "main.php",
            "<?php\n${'a' . 'b'} = 'joined'; ${7} = 'seven'; ${2.5} = 'float'; ${true} = 'true'; ${null} = 'null';\necho $ab, ${'7'}, ${'2.5'}, ${'1'}, ${''}, ${false}, ${'unit price'} = 'spaced', ${'unit price'};",
        )],
        (0, "joinedsevenfloattruenullnullspacedspaced", ""),
    );
    // Made by name and read by its plain name, the other way round, in
    // a loop, and `$$$name`.
    check_answer(
        "plain-names",
        &[(
            "main.php",
            "<?php\n$label_name = 'plain_label';\n$$label_name = 'by name';\necho $plain_label;\n$plain_label = 'plain';\necho $$label_name;\nfor ($i = 0; $i < 3; $i++) { ${'v' . $i} = $i; }\necho $v0 + $v1 + $v2;\n$first_link = 'label_name';\necho $$$first_link;",
        )],
        (0, "by nameplain3plain", ""),
    );
}

/// Inside a function, `$$name` works on the function's own variables;
/// the variables it made are gone when the call ends.
#[test]
fn find_variables_inside_functions() {
    check_answer(
        "function-scope",
        &[(
            "main.php",
            "<?php\n$shared_name = 'outside';\nfunction change_by_name($variable_name) {\n    $$variable_name = 'inside';\n    ${'made_' . $variable_name} = 1;\n    return $$variable_name . ${'made_' . $variable_name};\n}\necho change_by_name('shared_name'), $shared_name, change_by_name('shared_name');\n",
        )],
        (0, "inside1outsideinside1", ""),
    );
    check_answer(
        "made-then-gone",
        &[(
            "main.php",
            "<?php\nfunction make_one($n) { if ($n) { ${'kept'} = 1; } return ${'kept'}; }\necho make_one(1);\necho make_one(0);\n",
        )],
        (
            0,
            "1\nWarning: Undefined variable $kept in ROOT/main.php on line 2\n",
            "",
        ),
    );
    // A function that calls itself: each call has its own variables, and
    // a million calls take no more memory than one.
    check_answer(
        "recursion",
        &[(
            "main.php",
            "<?php\nfunction count_down($k) { ${'level' . $k} = $k; if ($k == 0) { return 0; } return count_down($k - 1) + ${'level' . $k}; }\necho count_down(1000), ' ';\nfunction make_two($k) { ${'v' . $k} = 's' . $k; ${'w'} = $k; return ${'v' . $k} . ${'w'}; }\nfor ($i = 0; $i < 1000000; $i++) { $last_text = make_two($i); }\necho $last_text;",
        )],
        (0, "500500 s999999999999", ""),
    );
    // In an included file, at the top level and inside a function.
    check_answer(
        "included",
        &[
            (
                "main.php",
                "<?php\n$which = 'top_made';\ninclude 'part.php';\necho $top_made;\nfunction run_part() { $which = 'inner_made'; include 'part.php'; echo $inner_made; }\nrun_part();\n",
            ),
            ("part.php", "<?php\n$$which = $which . '!';\n"),
        ],
        (0, "top_made!inner_made!", ""),
    );
}

/// Where PHP warns or stops, nphp stops with the file and the line, and
/// what was printed stays printed.
#[test]
fn stop_where_php_warns() {
    for (test_name, script_text, expected_answer) in [
        (
            "unset",
            "<?php\necho 'before';\n$n = 'missing';\necho $$n;",
            (
                0,
                "before\nWarning: Undefined variable $missing in ROOT/main.php on line 4\n",
                "",
            ),
        ),
        (
            "unset-slot",
            "<?php\n$n = 'later';\necho 'x', ${$n};\n$later = 1;",
            (
                0,
                "x\nWarning: Undefined variable $later in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "nan-name",
            "<?php\n$n = 1e308 * 10;\n$n = $n - $n;\necho ${$n};",
            (
                0,
                "\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 4\n\nWarning: Undefined variable $NAN in ROOT/main.php on line 4\n",
                "",
            ),
        ),
        (
            "this",
            "<?php\n$n = 'this';\n$$n = 1;",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught Error: Cannot re-assign $this in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "superglobal",
            "<?php\nfunction read_get() { $n = '_GET'; return $$n; }\necho read_get();",
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: error: the variable $_GET is an array in PHP, which nphp doesn't support yet in main.php on line 2\n",
            ),
        ),
        (
            "globals",
            "<?php\n${'GLOBALS'} = 1;",
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        (
            "long-name",
            "<?php\n$n = 'xé';\nfor ($i = 0; $i < 7; $i++) { $n = $n . $n; }\necho $$n;",
            (
                0,
                "\nWarning: Undefined variable $xéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxéxé in ROOT/main.php on line 4\n",
                "",
            ),
        ),
    ] {
        check_answer(test_name, &[("main.php", script_text)], expected_answer);
    }
}

/// What nphp doesn't understand yet is refused before the script runs.
#[test]
fn refuse_before_running() {
    check_answer(
        "lone-dollar",
        &[("main.php", "<?php echo 1;\n$ a = 1;")],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: not supported: a \"$\" that doesn't start a variable's name in main.php on line 2\n",
        ),
    );
}

/// A name of 1 MiB, ten million variables made by name, and `$` nested
/// a hundred thousand deep: a result or an error, never a crash.
#[test]
fn survive_hostile_names() {
    check_answer(
        "huge-name",
        &[(
            "main.php",
            "<?php\n$n = 'a';\nfor ($i = 0; $i < 20; $i++) { $n = $n . $n; }\n$$n = 7;\necho $$n;\n$m = $n . 'b';\necho $$m;",
        )],
        (
            0,
            &format!(
                "7\nWarning: Undefined variable ${}b in ROOT/main.php on line 7\n",
                "a".repeat(1 << 20)
            ),
            "",
        ),
    );
    check_answer(
        "ten-million",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 10000000; $i++) {\n    ${'v' . $i} = $i;\n}\necho 'done';",
        )],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: error: more than 1048576 variables made by name in one scope in main.php on line 3\n",
        ),
    );
    // Ten thousand names, each written again and again where it is
    // (improvement 15.1, #202), and read back.
    check_answer(
        "ten-thousand",
        &[(
            "main.php",
            "<?php\nfor ($r = 0; $r < 3; $r++) {\n    for ($i = 0; $i < 10000; $i++) {\n        ${'v' . $i} = $i + $r;\n    }\n}\n$t = 0;\nfor ($i = 0; $i < 10000; $i++) {\n    $t = $t + ${'v' . $i};\n}\necho $t, ' ', $v9999;",
        )],
        (0, "50015000 10001", ""),
    );
    let nested_script = format!("<?php\n$a = 'a';\necho {}a;", "$".repeat(100_000));
    check_answer(
        "nested",
        &[("main.php", &nested_script)],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: not supported: nesting deeper than 1000 levels in main.php on line 3\n",
        ),
    );
}

/// Only a program whose script finds variables by name carries the
/// runtime's piece for them: any other program is as it was.
#[test]
fn carry_the_piece_only_when_needed() {
    let test_folder = create_test_folder("program-headers");
    std::fs::write(test_folder.join("plain.php"), "<?php $a = 1; echo $a;").expect("test file");
    std::fs::write(
        test_folder.join("named.php"),
        "<?php $a = 'b'; $$a = 1; echo $b;",
    )
    .expect("test file");
    let mut header_counts = Vec::new();
    for script_name in ["plain", "named"] {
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
    // The constant data of the piece and its code have a header each.
    assert_eq!(header_counts, [5, 7]);
}

/// `${'<text>' . $value}` read in a loop and in a function, where its
/// name is put together on the stack: a frame's variable, one made by
/// name, missing ones and `$this` (PHP's warnings), a float and `null`
/// on the right, a name too long for the stack, an empty text on the
/// left. The output is PHP 8.5's.
#[test]
fn read_joined_names() {
    check_answer(
        "joined-names",
        &[(
            "main.php",
            r#"<?php
$slot_0 = 'zero';
$is_part = 'is';
$half = 1.5;
$null_value = null;
$long_part = 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx';
function read_joined($number) {
    $value_1 = 'one';
    ${'made_' . $number} = $number * 2;
    return ${'made_' . $number} . '|' . ${'value_' . $number};
}
for ($turn = 0; $turn < 3; $turn++) {
    echo read_joined($turn), "\n";
    ${'item_' . $turn} = $turn + 10;
    echo ${'item_' . $turn}, ' ', ${'slot_' . $turn} ?? 'none', "\n";
    echo ${'item_' . $half}, "|\n";
    echo ${'missing_' . $turn}, "|\n";
    ${'p_' . $long_part} = $turn;
    echo ${'p_' . $long_part}, "\n";
    ${'item_'} = 'bare';
    echo ${'item_' . $null_value}, "\n";
    echo ${'th' . $is_part}, "|\n";
    $name_text = 'turn';
    echo ${'' . $name_text}, "\n";
}
"#,
        )],
        (
            0,
            r#"
Warning: Undefined variable $value_0 in ROOT/main.php on line 10
0|
10 zero

Warning: Undefined variable $item_1.5 in ROOT/main.php on line 16
|

Warning: Undefined variable $missing_0 in ROOT/main.php on line 17
|
0
bare

Warning: Undefined variable $this in ROOT/main.php on line 22
|
0
2|one
11 none

Warning: Undefined variable $item_1.5 in ROOT/main.php on line 16
|

Warning: Undefined variable $missing_1 in ROOT/main.php on line 17
|
1
bare

Warning: Undefined variable $this in ROOT/main.php on line 22
|
1

Warning: Undefined variable $value_2 in ROOT/main.php on line 10
4|
12 none

Warning: Undefined variable $item_1.5 in ROOT/main.php on line 16
|

Warning: Undefined variable $missing_2 in ROOT/main.php on line 17
|
2
bare

Warning: Undefined variable $this in ROOT/main.php on line 22
|
2
"#,
            "",
        ),
    );
}
