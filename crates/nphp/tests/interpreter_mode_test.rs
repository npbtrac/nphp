//! Interpreter mode, `nphp <file.php>`, on the comparison's scripts and
//! on scripts it must refuse, as a user runs it.

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The exit code of a refused or failed script, as PHP's for a fatal
/// error.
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

fn find_comparison_folder(script_folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../comparison")
        .join(script_folder)
}

/// A new, empty folder for one test's files.
fn create_test_folder(test_name: &str) -> PathBuf {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-test-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

/// Writes the files, runs `main.php`, and gives its exit code, output
/// and error output.
fn run_files(test_name: &str, file_items: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let test_folder = create_test_folder(test_name);
    for (file_name, file_text) in file_items {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let script_output = run_nphp_in(&test_folder, &["main.php"]);
    let _ = std::fs::remove_dir_all(&test_folder);
    // PHP's messages name files by their full paths: the folder is ROOT.
    let folder_text = test_folder.to_string_lossy().into_owned();
    (
        script_output.status.code(),
        String::from_utf8_lossy(&script_output.stdout).replace(&folder_text, "ROOT"),
        String::from_utf8_lossy(&script_output.stderr).replace(&folder_text, "ROOT"),
    )
}

fn check_refusal(test_name: &str, file_items: &[(&str, &str)], expected_error: &str) {
    let (exit_code, output_text, error_text) = run_files(test_name, file_items);
    assert_eq!(
        exit_code,
        Some(FAILURE_EXIT_CODE),
        "{test_name}: {error_text}"
    );
    assert_eq!(output_text, "", "{test_name}: refused before anything runs");
    assert_eq!(error_text, format!("{expected_error}\n"), "{test_name}");
}

/// A loop adds a million numbers from 1 to 10: the sum is about
/// 5,500,000 (the chance of it being outside 5,468,000 to 5,532,000,
/// eleven standard deviations, is far below one in a billion).
#[test]
fn run_random_sum() {
    let (exit_code, output_text, error_text) = run_files(
        "random-sum",
        &[(
            "main.php",
            "<?php\n$sum = 0;\nfor ($i = 0; $i < 1000000; $i++) {\n    $sum = $sum + rand(1, 10);\n}\necho $sum;",
        )],
    );
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    let printed_sum: i64 = output_text
        .parse()
        .expect("a whole number and nothing else");
    assert!(
        (5_468_000..=5_532_000).contains(&printed_sum),
        "{printed_sum}"
    );
}

/// `script-web.php` prints `<strong> Value is N1`, N from 2 to 200, as PHP
/// 8.5.13 does; run from its folder and from another.
#[test]
fn run_web_script() {
    let script_folder = find_comparison_folder(".");
    for (working_folder, script_path) in [
        (script_folder.clone(), "script-web.php"),
        (script_folder.join(".."), "comparison/script-web.php"),
    ] {
        let script_output = run_nphp_in(&working_folder, &[script_path]);
        assert_eq!(script_output.status.code(), Some(0));
        let output_text = String::from_utf8_lossy(&script_output.stdout).into_owned();
        let value_text = output_text
            .strip_prefix("<strong> Value is ")
            .and_then(|rest_text| rest_text.strip_suffix('1'))
            .unwrap_or_else(|| panic!("{output_text:?}"));
        let printed_sum: i64 = value_text.parse().expect("a whole number");
        assert!((2..=200).contains(&printed_sum), "{output_text}");
    }
}

/// Runs `main.php` while its files change: the script waits at each
/// include of `gate1.php`, `gate2.php`..., pipes, until the change of the
/// same number is made. With `is_settled`, the files are old enough for
/// nphp to trust their times when the script starts; with `is_compiled`,
/// it runs as a compiled program.
fn run_changing_files(
    test_name: &str,
    file_items: &[(&str, &str)],
    change_items: &[fn(&Path)],
    (is_settled, is_compiled): (bool, bool),
) -> String {
    let test_folder = create_test_folder(&format!("{test_name}-{is_settled}-{is_compiled}"));
    for (file_name, file_text) in file_items {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let gate_paths: Vec<PathBuf> = (1..=change_items.len())
        .map(|gate_number| test_folder.join(format!("gate{gate_number}.php")))
        .collect();
    for gate_path in &gate_paths {
        let pipe_status = Command::new("mkfifo").arg(gate_path).status();
        assert!(pipe_status.expect("mkfifo runs").success());
    }
    if is_compiled {
        let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
        assert_eq!(compile_output.status.code(), Some(0));
    }
    if is_settled {
        std::thread::sleep(std::time::Duration::from_millis(3200));
    }
    let script_output = std::thread::scope(|test_scope| {
        // Opening a pipe waits for the script to open it too. A script
        // that ends before a gate would leave this thread waiting, so each
        // opens its pipe to read as well, once the script has ended.
        let change_thread = test_scope.spawn(|| {
            for (gate_path, change_files) in gate_paths.iter().zip(change_items) {
                let gate_file = std::fs::OpenOptions::new().write(true).open(gate_path);
                change_files(&test_folder);
                drop(gate_file);
            }
        });
        let script_output = match is_compiled {
            false => run_nphp_in(&test_folder, &["main.php"]),
            true => Command::new(test_folder.join("main"))
                .arg("--root")
                .arg(&test_folder)
                .output_within_limit()
                .expect("the program runs"),
        };
        for gate_path in &gate_paths {
            if !change_thread.is_finished() {
                let _ = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(gate_path)
                    .map(|gate_file| {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        drop(gate_file);
                    });
            }
        }
        script_output
    });
    let _ = std::fs::remove_dir_all(&test_folder);
    let folder_text = test_folder.to_string_lossy().into_owned();
    String::from_utf8_lossy(&script_output.stdout).replace(&folder_text, "ROOT")
}

/// Writes the file again in its place, with its earlier time of change.
fn rewrite_file(file_path: &Path, file_text: &str) {
    let written_time = std::fs::metadata(file_path)
        .and_then(|file_metadata| file_metadata.modified())
        .expect("a time");
    std::fs::write(file_path, file_text).expect("test file");
    std::fs::File::options()
        .write(true)
        .open(file_path)
        .and_then(|open_file| open_file.set_modified(written_time))
        .expect("the time is set");
}

/// The code of files included many times by a path worked out while the
/// script runs is kept, in both modes, and read again once its file, or
/// one that file includes, is written again with the same size and time,
/// replaced, or removed. PHP 8.5.13 prints the same (it changes the files
/// itself: it doesn't include a pipe).
#[test]
fn read_changed_kept_code_again() {
    for run_mode in [(false, false), (true, false), (false, true), (true, true)] {
        assert_eq!(
            run_changing_files(
                "kept-code",
                &[
                    (
                        "main.php",
                        "<?php\n$a = 0;\nfunction f($p) { $a = 10; for ($i = 0; $i < 3; $i++) { echo include $p; } return $a; }\nfor ($r = 1; $r <= 5; $r++) {\nfor ($i = 0; $i < 3; $i++) { $p = __DIR__ . '/part.php'; echo include $p; }\necho $a, ' ', f($p), \"\\n\";\nif ($r < 5) { include \"gate$r.php\"; }\n}\n",
                    ),
                    (
                        "part.php",
                        "<?php $a++; return include __DIR__ . '/inner.php';"
                    ),
                    ("inner.php", "<?php return 'x';"),
                ],
                &[
                    |test_folder| {
                        rewrite_file(&test_folder.join("inner.php"), "<?php return 'y';");
                    },
                    |test_folder| {
                        rewrite_file(
                            &test_folder.join("part.php"),
                            "<?php $a--; return include __DIR__ . '/inner.php';",
                        );
                    },
                    |test_folder| {
                        let new_path = test_folder.join("new.php");
                        std::fs::write(&new_path, "<?php $b = 1; return 'z' . $a;")
                            .expect("a file");
                        std::fs::rename(new_path, test_folder.join("part.php")).expect("renamed");
                    },
                    |test_folder| {
                        std::fs::remove_file(test_folder.join("part.php")).expect("removed");
                    },
                ],
                run_mode,
            ),
            "xxx3 xxx13\nyyy6 yyy13\nyyy3 yyy7\nz3z3z33 z10z10z1010\n\nWarning: include(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 5\n\nWarning: include(): Failed opening 'ROOT/part.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 5\n\nWarning: include(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 5\n\nWarning: include(): Failed opening 'ROOT/part.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 5\n\nWarning: include(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 5\n\nWarning: include(): Failed opening 'ROOT/part.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 5\n3 \nWarning: include(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 3\n\nWarning: include(): Failed opening 'ROOT/part.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 3\n\nWarning: include(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 3\n\nWarning: include(): Failed opening 'ROOT/part.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 3\n\nWarning: include(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 3\n\nWarning: include(): Failed opening 'ROOT/part.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 3\n10\n"
        );
    }
}

/// Beside `&`, `global` or `static`, a file included by its fixed name that
/// changed since nphp read it stops the run: its code could make
/// references nphp didn't see.
#[test]
fn stop_at_changed_files_beside_links() {
    for script_line in [
        "function f() { static $n = 0; return ++$n; }",
        "function f() { $n = 1; $m = &$n; return ++$m; }",
    ] {
        let script_text = format!(
            "<?php\n{script_line}\n$a = 1; echo include 'part.php', ' ', include 'part.php', ' ';\ninclude 'gate1.php';\necho include 'part.php';\n"
        );
        assert_eq!(
            run_changing_files(
                "linked-files",
                &[
                    ("main.php", script_text.as_str()),
                    ("part.php", "<?php return ++$a;"),
                ],
                &[|test_folder| {
                    rewrite_file(&test_folder.join("part.php"), "<?php return --$a;");
                }],
                (false, false),
            ),
            "2 3 "
        );
    }
}

/// A file included by its fixed name that changes while the script runs
/// is read again, though nphp read it before the start: written again
/// with the same size and time, replaced, or removed; in a function, and
/// with functions of its own. PHP 8.5.13 prints the same (its pipes are
/// read with `file_get_contents`: it doesn't include one).
#[test]
fn read_changed_files_again() {
    for is_settled in [false, true] {
        assert_eq!(
            run_changing_files(
                "rewritten",
                &[
                    (
                        "main.php",
                        "<?php\n$a = 1;\nfor ($i = 1; $i <= 3; $i++) { echo include 'part.php', $a, ' '; if ($i < 3) { include \"gate$i.php\"; } }\n",
                    ),
                    ("part.php", "<?php $a++; return \"x\";"),
                ],
                &[
                    |test_folder| {
                        rewrite_file(&test_folder.join("part.php"), "<?php $a--; return \"y\";");
                    },
                    |test_folder| {
                        let new_path = test_folder.join("new.php");
                        std::fs::write(&new_path, "<?php $a=9; return \"z\";").expect("a file");
                        std::fs::rename(new_path, test_folder.join("part.php")).expect("renamed");
                    },
                ],
                (is_settled, false),
            ),
            "x2 y1 z9 "
        );
        assert_eq!(
            run_changing_files(
                "removed",
                &[
                    (
                        "main.php",
                        "<?php\nfunction f() { $v = 5; $r = include 'part.php'; echo $v, '|', $r, \"\\n\"; }\nf();\ninclude 'gate1.php';\nf();\ninclude 'gate2.php';\nf();\necho include_once 'part.php', include_once './part.php';\ninclude 'gate3.php';\necho include_once 'part.php';\nrequire 'part.php';",
                    ),
                    ("part.php", "<?php $v = 6;"),
                ],
                &[
                    |test_folder| {
                        rewrite_file(&test_folder.join("part.php"), "<?php unset($v);");
                    },
                    |test_folder| {
                        rewrite_file(
                            &test_folder.join("part.php"),
                            "<?php eval('$v = $v . \"e\";'); return \"r\";",
                        );
                    },
                    |test_folder| {
                        std::fs::remove_file(test_folder.join("part.php")).expect("removed");
                    },
                ],
                (is_settled, false),
            ),
            "6|1\n\nWarning: Undefined variable $v in ROOT/main.php on line 2\n|1\n5e|r\n111\nWarning: require(ROOT/part.php): Failed to open stream: No such file or directory in ROOT/main.php on line 11\n\nFatal error: Uncaught Error: Failed opening required 'part.php' (include_path='.:/usr/share/php') in ROOT/main.php:11\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 11\n"
        );
        assert_eq!(
            run_changing_files(
                "new-functions",
                &[
                    (
                        "main.php",
                        "<?php\ninclude 'gate1.php'; include 'lib.php';\necho help_it(4), HELP_IT(5), function_exists('help_it'), \"\\n\"; $x = 'help_it'; echo $x(2), call_user_func('help_it', 3);\ninclude 'lib.php';",
                    ),
                    ("lib.php", "<?php function help_it($n) { return $n * 2; }"),
                ],
                &[|test_folder| {
                    rewrite_file(
                        &test_folder.join("lib.php"),
                        "<?php function other_one() { return 1; } function help_it($n) { return other_one() + $n * 100; }",
                    );
                }],
                (is_settled, false),
            ),
            "4015011\n201301\nFatal error: Cannot redeclare function other_one() (previously declared in ROOT/lib.php:1) in ROOT/lib.php on line 1\nStack trace:\n#0 {main}\n"
        );
        assert_eq!(
            run_changing_files(
                "new-conditional-functions",
                &[
                    (
                        "main.php",
                        "<?php\ninclude 'gate1.php';\nif (true) { function early_one() { return 'early'; } }\ninclude 'lib.php';\necho help_it(4), early_one(), late_one(), \"\\n\";\nif (true) { function help_it($n) { return $n; } }\n",
                    ),
                    (
                        "lib.php",
                        "<?php if (true) { function help_it($n) { return $n * 2; } function late_one() { return 'late'; } }",
                    ),
                ],
                &[|test_folder| {
                    rewrite_file(
                        &test_folder.join("lib.php"),
                        "<?php\nif (!function_exists('early_one')) { function early_one() { return 'never'; } }\nif (true) { function help_it($n) { return early_one() . $n; } function late_one() { return 'later'; } }",
                    );
                }],
                (is_settled, false),
            ),
            "early4earlylater\n\nFatal error: Cannot redeclare function help_it() (previously declared in ROOT/lib.php:3) in ROOT/main.php on line 6\nStack trace:\n#0 {main}\n"
        );
    }
}

/// Answers checked against `php -n` 8.5.13.
#[test]
fn run_like_php() {
    let (exit_code, output_text, _) = run_files(
        "like-php",
        &[
            (
                "main.php",
                "<?php\n$a = 1;\necho include('part.php');\necho include 'part.php';\necho $b;",
            ),
            ("part.php", "[<?php echo $a; $a++; $b = 40 + $a ?>]\n"),
        ],
    );
    assert_eq!(exit_code, Some(0));
    assert_eq!(output_text, "[1]\n1[2]\n143");
}

#[test]
fn refuse_what_is_not_on_the_list() {
    check_refusal(
        "arrow",
        &[("main.php", "<?php\n$a = 1;\necho $a -> b;")],
        "nphp: not supported: the operator \"->\" in main.php on line 3",
    );
    // References to what a call gives and to variables found by their
    // names, objects, classes, constants and the forms the list leaves
    // out.
    for (test_name, script_text, refusal_text) in [
        (
            "array",
            "<?php function f() { return [1]; } [&$a, $b] = f();",
            "a reference (\"&\") to an element of what a call gives",
        ),
        (
            "named-reference",
            "<?php $a = 'b'; $c = &$$a;",
            "a reference (\"&\") to a variable found by its name",
        ),
        ("new", "<?php $a = new Foo();", "the keyword \"new\""),
        ("class", "<?php class A {}", "the keyword \"class\""),
        (
            "closure",
            "<?php $f = function () {};",
            "a function without a name",
        ),
        ("arrow", "<?php $a = 1; echo $a->b;", "the operator \"->\""),
        ("static-call", "<?php A::b();", "the name \"A\""),
        (
            "constant",
            "<?php echo PHP_VERSION;",
            "the constant PHP_VERSION",
        ),
        ("try", "<?php try { } finally { }", "the keyword \"try\""),
        ("attribute", "<?php #[A] echo 1;", "attributes (\"#[\")"),
        (
            "property",
            "<?php $a = 'x'; echo \"$a->b\";",
            "an object's property inside a string (\"$name->property\")",
        ),
    ] {
        check_refusal(
            test_name,
            &[("main.php", script_text)],
            &format!("nphp: not supported: {refusal_text} in main.php on line 1"),
        );
    }
    check_refusal(
        "strlen",
        &[("main.php", "<?php echo strlen(1);")],
        "nphp: not supported: the function \"strlen()\" (only rand() and the functions the script declares are) in main.php on line 1",
    );
    check_refusal(
        "sin",
        &[("main.php", "<?php echo sin(1);")],
        "nphp: not supported: the function \"sin()\" (only rand() and the functions the script declares are) in main.php on line 1",
    );
    check_refusal(
        "comment-open",
        &[("main.php", "<?php echo 1; /* never closed")],
        "nphp: syntax error: a comment that is never closed (\"/*\" with no \"*/\") in main.php on line 1",
    );
    check_refusal(
        "chained-comparison",
        &[("main.php", "<?php echo 1 < 2 < 3;")],
        "nphp: syntax error: unexpected \"<\" in main.php on line 1",
    );
    check_refusal(
        "for-condition",
        &[("main.php", "<?php for ($i = 0; $i :: 2; $i++) {}")],
        "nphp: not supported: the operator \"::\" in main.php on line 1",
    );
    check_refusal(
        "syntax",
        &[("main.php", "<?php echo 1")],
        "nphp: syntax error: unexpected end of file, expecting \";\" in main.php on line 1",
    );
    check_refusal(
        "late-error",
        &[("main.php", "<?php echo 1;\n\n\necho 2 |> 3;")],
        "nphp: not supported: the operator \"|>\" in main.php on line 4",
    );
}

#[test]
fn refuse_bad_includes() {
    check_refusal(
        "in-include",
        &[
            ("main.php", "<?php echo 1; include('part.php');"),
            ("part.php", "<?php\necho 1 |> 2;"),
        ],
        "nphp: not supported: the operator \"|>\" in part.php on line 2",
    );
    // A file that isn't there: PHP's two warnings, and the script goes
    // on.
    let (exit_code, output_text, error_text) = run_files(
        "missing",
        &[("main.php", "<?php\ninclude('gone.php'); echo 2;")],
    );
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        output_text,
        "\nWarning: include(gone.php): Failed to open stream: No such file or directory in ROOT/main.php on line 2\n\
         \nWarning: include(): Failed opening 'gone.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 2\n2"
    );
    // A file that includes itself, a path outside the folder and a
    // worked-out path are tested in `include_path_test.rs`.
}

/// PHP's errors as PHP prints them (epic 16, story 2): a warning, and
/// the script goes on; an error that ends it, after what it printed,
/// with exit code 255. One of nphp's own limits stays nphp's message.
#[test]
fn stop_where_php_stops() {
    let (exit_code, output_text, error_text) = run_files(
        "division",
        &[("main.php", "<?php\n$a = 0;\necho 1;\necho 5 / $a;")],
    );
    assert_eq!(
        (exit_code, error_text.as_str()),
        (Some(FAILURE_EXIT_CODE), "")
    );
    assert_eq!(
        output_text,
        "1\nFatal error: Uncaught DivisionByZeroError: Division by zero in ROOT/main.php:4\n\
         Stack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n"
    );
    let (exit_code, output_text, error_text) = run_files(
        "unset",
        &[
            ("main.php", "<?php echo include('v.php');"),
            ("v.php", "\n<?php echo $sum ?>"),
        ],
    );
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        output_text,
        "\n\nWarning: Undefined variable $sum in ROOT/v.php on line 2\n1"
    );
    // PHP's memory limit stops the strings first (epic 16, story 5)...
    let (exit_code, output_text, error_text) = run_files(
        "text-too-large",
        &[(
            "main.php",
            "<?php\n$s = 'x';\nfor ($i = 0; $i < 31; $i++) { $s = $s . $s; }",
        )],
    );
    assert_eq!(
        (exit_code, error_text.as_str()),
        (Some(FAILURE_EXIT_CODE), "")
    );
    assert_eq!(
        output_text,
        "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 134217728 bytes) in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n"
    );
    // ... and with no limit, nphp's own.
    let (exit_code, _, error_text) = run_files(
        "text-too-large-no-limit",
        &[(
            "main.php",
            "<?php ini_set('memory_limit', '-1');\n$s = 'x';\nfor ($i = 0; $i < 31; $i++) { $s = $s . $s; }",
        )],
    );
    assert_eq!(exit_code, Some(FAILURE_EXIT_CODE));
    assert_eq!(
        error_text,
        "nphp: error: the strings would take more than 1 GiB of memory in main.php on line 3\n"
    );
}

/// Hostile scripts: deep nesting, long chains and odd bytes are refused
/// or run, never crash nphp.
#[test]
fn survive_hostile_scripts() {
    let deep_parentheses = format!(
        "<?php echo {}1{};",
        "(".repeat(100_000),
        ")".repeat(100_000)
    );
    check_refusal(
        "parentheses",
        &[("main.php", &deep_parentheses)],
        "nphp: not supported: nesting deeper than 1000 levels in main.php on line 1",
    );
    let deep_loops = format!(
        "<?php {} {}",
        "for ($i = 0; $i < 1; $i++) {".repeat(5_000),
        "}".repeat(5_000)
    );
    check_refusal(
        "loops",
        &[("main.php", &deep_loops)],
        "nphp: not supported: nesting deeper than 1000 levels in main.php on line 1",
    );
    let long_sum = format!("<?php echo 1{};", " + 1".repeat(900));
    let (exit_code, output_text, _) = run_files("sum", &[("main.php", &long_sum)]);
    assert_eq!((exit_code, output_text.as_str()), (Some(0), "901"));
    let longer_sum = format!("<?php echo 1{};", " + 1".repeat(100_000));
    check_refusal(
        "longer-sum",
        &[("main.php", &longer_sum)],
        "nphp: not supported: nesting deeper than 1000 levels in main.php on line 1",
    );
    let (exit_code, output_text, _) =
        run_files("bytes", &[("main.php", "\u{0}\u{ff}<?php echo 1;")]);
    assert_eq!((exit_code, output_text.as_str()), (Some(0), "\u{0}\u{ff}1"));
}

/// A function of the script that fails when code from `eval` called it:
/// the script's variables go back to its frame, not to the function's
/// smaller one. PHP 8.5.13 prints the same.
#[test]
fn fail_in_function_called_from_eval() {
    let (exit_code, output_text, _) = run_files(
        "eval-failure",
        &[(
            "main.php",
            "<?php\nfunction find_half($value) {\n    return $value % 2;\n}\nfunction ask_half($value) {\n    return find_half($value);\n}\n$first = 1; $second = 2; $third = 3; $fourth = 4; $fifth = 5; $sixth = 6;\n$name = 'sixth';\neval('echo $$name, \"\\n\"; echo ask_half(\"x\");');\n",
        )],
    );
    assert_eq!(exit_code, Some(FAILURE_EXIT_CODE), "{output_text}");
    assert_eq!(
        output_text,
        "6\n\nFatal error: Uncaught TypeError: Unsupported operand types: string % int in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(6): find_half('x')\n#1 ROOT/main.php(10) : eval()'d code(1): ask_half('x')\n#2 ROOT/main.php(10): eval()\n#3 {main}\n  thrown in ROOT/main.php on line 3\n"
    );
}
