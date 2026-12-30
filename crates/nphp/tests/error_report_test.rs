//! PHP's warnings, notices, deprecations and errors (epic 16, #126,
//! story 2), in both modes: `error_reporting`, `trigger_error`,
//! `user_error`, `error_log`, `@`, and the report of an error that ends
//! the script, with the file and the line, as PHP 8.5.13 prints them
//! (each answer here is PHP's own, with the test's folder as `ROOT`).
//! Broken and hostile scripts end with PHP's error, never a crash.
//! `comparison/same_output/warnings.php` and `uncaught_error.php` check
//! the same against PHP itself.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A script's files: names and texts, `main.php` first.
type ScriptFiles<'text> = &'text [(&'text str, &'text str)];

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
        "nphp-error-report-{}-{test_name}",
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

/// A trace's `include('<path>')`, whose first 15 bytes of the test's
/// folder show, as `include(PATH)`.
fn hide_include_paths(output_text: &str) -> String {
    let mut hidden_text = String::new();
    let mut rest_text = output_text;
    while let Some(include_start) = rest_text.find("include('") {
        let path_start = include_start + "include('".len();
        let Some(path_length) = rest_text[path_start..].find("')") else {
            break;
        };
        hidden_text.push_str(&rest_text[..include_start]);
        hidden_text.push_str("include(PATH)");
        rest_text = &rest_text[path_start + path_length + 2..];
    }
    hidden_text.push_str(rest_text);
    hidden_text
}

/// The run's answer, with the test's folder as `ROOT`.
fn describe_output(script_output: Output, folder_text: &str) -> RunAnswer {
    RunAnswer {
        exit_code: script_output.status.code(),
        output_text: hide_include_paths(&String::from_utf8_lossy(&script_output.stdout))
            .replace(folder_text, "ROOT"),
        error_text: String::from_utf8_lossy(&script_output.stderr).replace(folder_text, "ROOT"),
    }
}

/// Takes away the logs a run wrote, so that the next run starts again.
fn remove_log_files(test_folder: &Path) {
    for folder_entry in std::fs::read_dir(test_folder).expect("test folder") {
        let entry_path = folder_entry.expect("an entry").path();
        if entry_path
            .extension()
            .is_some_and(|extension| extension == "log")
        {
            std::fs::remove_file(entry_path).expect("a log removed");
        }
    }
}

/// Runs `main.php` in interpreter mode and as a compiled program, run
/// from another folder, and checks that both give the same answer; gives
/// it.
fn run_both_modes(test_name: &str, file_items: ScriptFiles<'_>) -> RunAnswer {
    let test_folder = create_test_folder(test_name);
    for (file_name, file_text) in file_items {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let folder_text = test_folder.to_string_lossy().into_owned();
    let interpreter_answer =
        describe_output(run_nphp_in(&test_folder, &["main.php"]), &folder_text);
    remove_log_files(&test_folder);
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(
        compile_output.status.success(),
        "{test_name}: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let program_answer = describe_output(
        Command::new(test_folder.join("main"))
            .current_dir(std::env::temp_dir())
            .output_within_limit()
            .expect("the program runs"),
        &folder_text,
    );
    let _ = std::fs::remove_dir_all(&test_folder);
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
}

fn check_answers(case_items: &[(&str, ScriptFiles<'_>, (i32, &str, &str))]) {
    for &(test_name, file_items, (exit_code, output_text, error_text)) in case_items {
        assert_eq!(
            run_both_modes(test_name, file_items),
            RunAnswer {
                exit_code: Some(exit_code),
                output_text: output_text.to_string(),
                error_text: error_text.to_string(),
            },
            "{test_name}"
        );
    }
}

/// Compiled programs look whether a variable has a value only where
/// some way to the read leaves it with none: a value set in one branch,
/// by an earlier turn of a loop, in a loop that may not run, or by a
/// function's `if`, still warns as PHP does; one set by an include,
/// `$$name` or `eval` reads without a warning.
#[test]
fn warn_where_a_variable_may_have_no_value() {
    check_answers(&[(
        "may-have-no-value",
        &[
            (
                "main.php",
                "<?php\nfunction add_later($first_value) {\n    if ($first_value > 5) {\n        $later_value = 1;\n    }\n    return $first_value + $later_value;\n}\n$turn_count = 0;\nif ($turn_count > 1) {\n    $branch_value = 'set';\n} elseif ($turn_count < 0) {\n    $branch_value = 'other';\n}\necho $branch_value, \"|\\n\";\nwhile ($turn_count < 3) {\n    echo $carried_value, \"-\\n\";\n    $carried_value = $turn_count;\n    $stepped_value++;\n    $turn_count++;\n}\necho $carried_value, ' ', $stepped_value, \"\\n\";\necho add_later(2), ' ', add_later(7), \"\\n\";\ninclude 'part.inc';\necho $part_value, \"\\n\";\n$made_name = 'made_value';\n$$made_name = 5;\necho $made_value, \"\\n\";\neval('$eval_value = 3;');\necho $eval_value, \"\\n\";\nwhile ($turn_count < 0) {\n    $loop_value = 1;\n}\necho $loop_value, \"end\\n\";\n",
            ),
            ("part.inc", "<?php\n$part_value = \"from part\";\n"),
        ],
        (
            0,
            "\nWarning: Undefined variable $branch_value in ROOT/main.php on line 14\n|\n\nWarning: Undefined variable $carried_value in ROOT/main.php on line 16\n-\n\nWarning: Undefined variable $stepped_value in ROOT/main.php on line 18\n0-\n1-\n2 3\n\nWarning: Undefined variable $later_value in ROOT/main.php on line 6\n2 8\nfrom part\n5\n3\n\nWarning: Undefined variable $loop_value in ROOT/main.php on line 33\nend\n",
            "",
        ),
    )]);
}

/// The levels and `error_reporting`, a script's own messages, its own
/// fatal error, wrong arguments, `@`, `error_log` into a file and on the
/// error output, and an uncaught error through includes.
#[test]
fn report_as_php_does() {
    check_answers(&[
        (
            "levels",
            &[(
                "main.php",
                "<?php\necho error_reporting(), \"\\n\";\necho error_reporting(E_ALL - E_NOTICE - E_USER_NOTICE), \"\\n\";\ntrigger_error('hidden notice');\ntrigger_error('shown warning', E_USER_WARNING);\necho error_reporting(-1), \"\\n\";\necho error_reporting('8'), \"\\n\";\necho error_reporting(null), \"\\n\";\necho error_reporting(0), \"\\n\";\necho $missing_value, \"quiet\\n\";\nerror_reporting(E_ALL);\necho E_ALL, ' ', E_USER_ERROR, ' ', E_USER_WARNING, ' ', E_USER_NOTICE, ' ', E_USER_DEPRECATED, \"\\n\";\n",
            )],
            (
                0,
                "30719\n30719\n\nWarning: shown warning in ROOT/main.php on line 5\n29687\n-1\n8\n8\nquiet\n30719 256 512 1024 16384\n",
                "",
            ),
        ),
        (
            "own-messages",
            &[(
                "main.php",
                "<?php\ntrigger_error('a notice');\ntrigger_error('a warning', E_USER_WARNING);\nuser_error('a deprecation', E_USER_DEPRECATED);\ntrigger_error(1.5);\ntrigger_error(true, E_USER_NOTICE);\ntrigger_error(null);\ntrigger_error(\"two\\nlines\");\n@trigger_error('silenced');\necho \"end\\n\";\n",
            )],
            (
                0,
                "\nNotice: a notice in ROOT/main.php on line 2\n\nWarning: a warning in ROOT/main.php on line 3\n\nDeprecated: a deprecation in ROOT/main.php on line 4\n\nNotice: 1.5 in ROOT/main.php on line 5\n\nNotice: 1 in ROOT/main.php on line 6\n\nDeprecated: trigger_error(): Passing null to parameter #1 ($message) of type string is deprecated in ROOT/main.php on line 7\n\nNotice:  in ROOT/main.php on line 7\n\nNotice: two\nlines in ROOT/main.php on line 8\nend\n",
                "",
            ),
        ),
        (
            "own-fatal",
            &[(
                "main.php",
                "<?php\nfunction stop_now($reason_text) {\n    echo \"stopping\\n\";\n    trigger_error($reason_text, E_USER_ERROR);\n    echo \"never\\n\";\n}\nstop_now('the end');\n",
            )],
            (
                255,
                "stopping\n\nDeprecated: Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead in ROOT/main.php on line 4\n\nFatal error: the end in ROOT/main.php on line 4\nStack trace:\n#0 ROOT/main.php(4): trigger_error('the end', 256)\n#1 ROOT/main.php(7): stop_now('the end')\n#2 {main}\n",
                "",
            ),
        ),
        (
            "wrong-level",
            &[(
                "main.php",
                "<?php\necho \"before\\n\";\ntrigger_error('x', E_WARNING);\n",
            )],
            (
                255,
                "before\n\nFatal error: Uncaught ValueError: trigger_error(): Argument #2 ($error_level) must be one of E_USER_ERROR, E_USER_WARNING, E_USER_NOTICE, or E_USER_DEPRECATED in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(3): trigger_error('x', 2)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "wrong-count",
            &[(
                "main.php",
                "<?php\nfunction call_it() { trigger_error(); }\ncall_it();\n",
            )],
            (
                255,
                "\nFatal error: Uncaught ArgumentCountError: trigger_error() expects at least 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): trigger_error()\n#1 ROOT/main.php(3): call_it()\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "wrong-handler-count",
            &[(
                "main.php",
                "<?php\nfunction call_it() {\n    return\n        set_error_handler();\n}\ncall_it();\n",
            )],
            (
                255,
                "\nFatal error: Uncaught ArgumentCountError: set_error_handler() expects at least 1 argument, 0 given in ROOT/main.php:4\nStack trace:\n#0 ROOT/main.php(4): set_error_handler()\n#1 ROOT/main.php(6): call_it()\n#2 {main}\n  thrown in ROOT/main.php on line 4\n",
                "",
            ),
        ),
        (
            "silence",
            &[(
                "main.php",
                "<?php\nfunction read_missing() { return $missing_value; }\necho @read_missing(), \"|\\n\";\necho @(@$a . @$b), \"|\\n\";\necho error_reporting(), \"\\n\";\n$saved_level = @error_reporting(E_ALL - E_WARNING);\necho $saved_level, ' ', error_reporting(), \"\\n\";\nerror_reporting(E_ALL);\necho @$missing_value . read_missing(), \"|\\n\";\n",
            )],
            (
                0,
                "|\n|\n30719\n4437 30717\n\nWarning: Undefined variable $missing_value in ROOT/main.php on line 2\n|\n",
                "",
            ),
        ),
        (
            "log-file",
            &[(
                "main.php",
                "<?php\nif (error_log(\"first line\\n\", 3, __DIR__ . '/out.log')) {\n    echo \"written\\n\";\n}\nerror_log(\"second line\\n\", 3, __DIR__ . '/out.log');\ninclude __DIR__ . '/out.log';\nif (!error_log(\"x\", 3, __DIR__)) {\n    echo \"not written\\n\";\n}\nerror_log(\"to the error output\", 4);\nerror_log(\"also there\");\n",
            )],
            (
                0,
                "written\nfirst line\nsecond line\n\nWarning: error_log(ROOT): Failed to open stream: Is a directory in ROOT/main.php on line 7\nnot written\n",
                "to the error output\nalso there\n",
            ),
        ),
        (
            "uncaught-include",
            &[
                (
                    "main.php",
                    "<?php\nfunction divide_by($divisor_value) {\n    return 10 % $divisor_value;\n}\n$part_name = 'part.php';\ninclude __DIR__ . '/' . $part_name;\ninclude 'part.php';\n",
                ),
                (
                    "part.php",
                    "<?php\necho \"in part\\n\";\nif ($part_name === 'part.php') {\n    $part_name = 'again';\n} else {\n    divide_by(0);\n}\n",
                ),
            ],
            (
                255,
                "in part\nin part\n\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3\nStack trace:\n#0 ROOT/part.php(6): divide_by(0)\n#1 ROOT/main.php(7): include(PATH)\n#2 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
    ]);
}

/// Broken and hostile uses: levels past 32 bits and of every type, `@`
/// 900 deep, a log on a full device and in a folder that doesn't exist.
#[test]
fn survive_hostile_reports() {
    check_answers(&[
        (
            "deep-silence",
            &[(
                "main.php",
                "<?php\necho @@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@$missing_value, \"end\\n\";\necho $missing_value, \"|\\n\";\n",
            )],
            (
                0,
                "end\n\nWarning: Undefined variable $missing_value in ROOT/main.php on line 3\n|\n",
                "",
            ),
        ),
        (
            "odd-levels",
            &[(
                "main.php",
                "<?php\necho error_reporting(9223372036854775807), \"\\n\";\necho error_reporting(-9223372036854775807 - 1), \"\\n\";\necho error_reporting(' 12 '), \"\\n\";\necho error_reporting(1.9), \"\\n\";\necho error_reporting(true), \"\\n\";\necho error_reporting('abc'), \"\\n\";\n",
            )],
            (
                255,
                "30719\n-1\n0\n12\n1\n\nFatal error: Uncaught TypeError: error_reporting(): Argument #1 ($error_level) must be of type ?int, string given in ROOT/main.php:7\nStack trace:\n#0 ROOT/main.php(7): error_reporting('abc')\n#1 {main}\n  thrown in ROOT/main.php on line 7\n",
                "",
            ),
        ),
        (
            "full-device",
            &[(
                "main.php",
                "<?php\nif (!error_log(\"x\", 3, '/dev/full')) {\n    echo \"not written\\n\";\n}\nif (!error_log(\"x\", 3, '/no/such/folder/out.log')) {\n    echo \"no folder\\n\";\n}\necho \"end\\n\";\n",
            )],
            (
                0,
                "\nNotice: error_log(): Write of 1 bytes failed with errno=28 No space left on device in ROOT/main.php on line 2\nnot written\n\nWarning: error_log(/no/such/folder/out.log): Failed to open stream: No such file or directory in ROOT/main.php on line 5\nno folder\nend\n",
                "",
            ),
        ),
    ]);
}

/// A message of 1 MiB, from `trigger_error` and from `error_log`, is
/// printed whole.
#[test]
fn print_huge_messages() {
    let run_answer = run_both_modes(
        "huge-message",
        &[(
            "main.php",
            "<?php\n$long_text = 'm';\nfor ($step_index = 0; $step_index < 20; $step_index++) {\n    $long_text = $long_text . $long_text;\n}\ntrigger_error($long_text, E_USER_WARNING);\nerror_log($long_text, 4);\necho \"end\\n\";\n",
        )],
    );
    let long_text = "m".repeat(1 << 20);
    assert_eq!(
        run_answer,
        RunAnswer {
            exit_code: Some(0),
            output_text: format!("\nWarning: {long_text} in ROOT/main.php on line 6\nend\n"),
            error_text: format!("{long_text}\n"),
        }
    );
}
