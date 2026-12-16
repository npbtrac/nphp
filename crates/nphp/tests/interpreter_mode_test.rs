//! Interpreter mode, `nphp <file.php>`, on the two scripts and on scripts
//! it must refuse, as a user runs it.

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

/// Script 1 adds fifty million numbers from 1 to 10: the sum is about
/// 275,000,000 (the chance of it being outside 274,775,000 to
/// 275,225,000, eleven standard deviations, is far below one in a
/// billion).
#[test]
fn run_script_one() {
    let script_output = run_nphp_in(&find_comparison_folder("script1"), &["loop_sum.php"]);
    assert_eq!(script_output.status.code(), Some(0));
    assert!(script_output.stderr.is_empty());
    let printed_sum: i64 = String::from_utf8_lossy(&script_output.stdout)
        .parse()
        .expect("a whole number and nothing else");
    assert!(
        (274_775_000..=275_225_000).contains(&printed_sum),
        "{printed_sum}"
    );
}

/// Script 2 prints `<strong> Value is N1`, N from 2 to 200, as PHP
/// 8.5.13 does; run from its folder and from another.
#[test]
fn run_script_two() {
    let script_folder = find_comparison_folder("script2");
    for (working_folder, script_path) in [
        (script_folder.clone(), "index.php".to_string()),
        (script_folder.join(".."), "script2/index.php".to_string()),
    ] {
        let script_output = run_nphp_in(&working_folder, &[&script_path]);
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
        "question-marks",
        &[("main.php", "<?php\n$a = 1;\necho $a ?? 1;")],
        "nphp: not supported: the operator \"??\" in main.php on line 3",
    );
    // Arrays, objects, classes, user functions, constants and the forms
    // the list leaves out.
    for (test_name, script_text, refusal_text) in [
        ("array", "<?php $a = [1];", "the operator \"[\""),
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
        (
            "if-colon",
            "<?php if (1): endif;",
            "if with \":\" (only with { })",
        ),
        ("for-empty", "<?php for (;;) {}", "a for loop with no start"),
        ("attribute", "<?php #[A] echo 1;", "attributes (\"#[\")"),
        (
            "escape",
            "<?php echo \"\\x41\";",
            "the escape \"\\x\" in a string in double quotes (only \\n, \\t, \\r, \\\\, \\\" and \\$ are)",
        ),
    ] {
        check_refusal(
            test_name,
            &[("main.php", script_text)],
            &format!("nphp: not supported: {refusal_text} in main.php on line 1"),
        );
    }
    check_refusal(
        "switch",
        &[("main.php", "<?php switch (1) { }")],
        "nphp: not supported: the keyword \"switch\" in main.php on line 1",
    );
    check_refusal(
        "strlen",
        &[("main.php", "<?php echo strlen(1);")],
        "nphp: not supported: the function \"strlen()\" (only rand() and the functions the script declares are) in main.php on line 1",
    );
    check_refusal(
        "string",
        &[("main.php", "<?php $a = 1; echo \"a $a\";")],
        "nphp: not supported: a variable inside a string in double quotes (\"$name\") in main.php on line 1",
    );
    check_refusal(
        "rand-one",
        &[("main.php", "<?php echo rand(1);")],
        "nphp: not supported: rand() with other than two values in main.php on line 1",
    );
    check_refusal(
        "if-without-braces",
        &[("main.php", "<?php\nif (1)\n echo 1;")],
        "nphp: not supported: if without { } in main.php on line 3",
    );
    check_refusal(
        "while-colon",
        &[("main.php", "<?php while (0): endwhile;")],
        "nphp: not supported: while with \":\" (only with { }) in main.php on line 1",
    );
    check_refusal(
        "else-without-braces",
        &[("main.php", "<?php if (1) { } else echo 2;")],
        "nphp: not supported: else without { } in main.php on line 1",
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
        &[("main.php", "<?php for ($i = 0; $i <> 2; $i++) {}")],
        "nphp: not supported: the operator \"<>\" in main.php on line 1",
    );
    check_refusal(
        "syntax",
        &[("main.php", "<?php echo 1")],
        "nphp: syntax error: unexpected end of file, expecting \";\" in main.php on line 1",
    );
    check_refusal(
        "late-error",
        &[("main.php", "<?php echo 1;\n\n\necho 2 <=> 3;")],
        "nphp: not supported: the operator \"<=>\" in main.php on line 4",
    );
}

#[test]
fn refuse_bad_includes() {
    check_refusal(
        "in-include",
        &[
            ("main.php", "<?php echo 1; include('part.php');"),
            ("part.php", "<?php\necho 1 <> 2;"),
        ],
        "nphp: not supported: the operator \"<>\" in part.php on line 2",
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
