//! PHP's own tests (epic 17, story 1): the `.phpt` files of php-src at
//! the tag of PHP 8.5.13, run with PHP and with nphp in both modes. Each
//! ends as one of four: it passes (PHP passes it, and nphp does in both
//! modes), it differs, it is refused (nphp says `not supported`), or it
//! is left out (PHP itself skips it or fails it).
//!
//! The tests are not in the repository; fetch them first:
//!
//! ```text
//! sh comparison/php_tests/fetch_php_tests.sh [php-src clone]
//! ```
//!
//! CI runs the tests of `comparison/php_tests/passing_tests.txt`, and
//! fails when one of them stops passing:
//!
//! ```text
//! cargo test --release --test php_tests_test -- --ignored --nocapture pass_listed_tests
//! ```
//!
//! All of them, which writes the outcomes, the counts for
//! `dev-docs/07-php-tests.md` and the tests that newly pass into
//! `target/php-tests/` (`dev-docs/07-php-tests.md` says what to do with
//! them):
//!
//! ```text
//! cargo test --release --test php_tests_test -- --ignored --nocapture run_all_tests
//! ```
//!
//! With `PHP_TEST_FOLDER=ext/ctype/tests` before it, only those of a folder,
//! as an extension's (`comparison/php_tests/extension_tests.txt` lists the
//! extensions whose tests are fetched).
//!
//! Both need PHP 8.5.13 (`PHP_BINARY` names another than the `php` in
//! PATH). The runner's own tests run with every `cargo test`, and with
//! `--ignored` those that need PHP.

#[path = "php_tests/test_runner.rs"]
mod test_runner;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use test_runner::{PhpTest, TEST_TAG_NAME, TestOutcome, TestReport, TestRunner};

/// The core's folders of tests, as `fetch_php_tests.sh` fetches them.
const CORE_FOLDER_ITEMS: &[&str] = &[
    "Zend/tests",
    "tests",
    "ext/standard/tests",
    "ext/spl/tests",
    "ext/reflection/tests",
    "ext/pcre/tests",
    "ext/date/tests",
    "ext/json/tests",
    "ext/hash/tests",
    "ext/random/tests",
    "ext/uri/tests",
    "ext/opcache/tests",
];

/// How long one run of a program (PHP, nphp or a compiled program) may
/// take: past it, it is stopped.
const TEST_RUN_LIMIT: Duration = Duration::from_secs(20);

#[test]
fn read_each_section() {
    let fixture_folder = find_fixture_folder();
    let read_fixture = |file_name: &str| PhpTest::read_test(&fixture_folder.join(file_name));

    let skipped_test = read_fixture("skipped.phpt").expect("skipped.phpt reads");
    assert!(skipped_test.is_section_filled("SKIPIF"));
    assert_eq!(
        skipped_test.read_section("FILE"),
        b"<?php\necho \"never run\";\n"
    );
    assert_eq!(skipped_test.read_section("EXPECT"), b"never run\n");

    let end_test = read_fixture("file_end.phpt").expect("file_end.phpt reads");
    assert_eq!(
        end_test.read_section("FILE"),
        b"<?php\necho \"no line end\";\n?>"
    );
    assert!(!end_test.has_section("FILEEOF"));

    let external_test = read_fixture("external_files.phpt").expect("external_files.phpt reads");
    assert_eq!(
        external_test.read_section("FILE"),
        b"<?php\necho \"from a file\";\n"
    );
    assert_eq!(external_test.read_section("EXPECT"), b"from a file\n");

    let done_test = read_fixture("done_marker.phpt").expect("done_marker.phpt reads");
    assert_eq!(
        done_test.read_section("FILE"),
        b"<?php\necho \"before\";\n?>\n===DONE===\n"
    );

    for (file_name, section_name) in [
        ("environment.phpt", "ENV"),
        ("arguments.phpt", "ARGS"),
        ("script_input.phpt", "STDIN"),
        ("settings.phpt", "INI"),
        ("clean_after.phpt", "CLEAN"),
        ("expect_format.phpt", "EXPECTF"),
        ("expect_pattern.phpt", "EXPECTREGEX"),
    ] {
        let php_test = read_fixture(file_name)
            .unwrap_or_else(|read_error| panic!("{file_name}: {read_error}"));
        assert!(
            php_test.is_section_filled(section_name),
            "{file_name}: --{section_name}--"
        );
    }
    let request_test = read_fixture("web_request.phpt").expect("web_request.phpt reads");
    assert!(request_test.is_needing_request());

    let unknown_error = read_fixture("unknown_section.phpt").err();
    assert_eq!(
        unknown_error.as_deref(),
        Some("Unknown section \"NOT_A_SECTION\"")
    );
}

#[test]
fn refuse_broken_tests() {
    let broken_folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("php_tests_broken");
    std::fs::create_dir_all(&broken_folder).expect("a folder for broken tests");
    for (file_name, test_text, expected_error) in [
        (
            "no_test.phpt",
            "--FILE--\n<?php\n--EXPECT--\n",
            "tests must start with --TEST--",
        ),
        (
            "no_file.phpt",
            "--TEST--\nx\n--EXPECT--\n1\n",
            "missing section --FILE--",
        ),
        (
            "no_expect.phpt",
            "--TEST--\nx\n--FILE--\n<?php\n",
            "missing section --EXPECT--, --EXPECTF-- or --EXPECTREGEX--",
        ),
        (
            "two_expect.phpt",
            "--TEST--\nx\n--FILE--\n<?php\n--EXPECT--\n1\n--EXPECTF--\n1\n",
            "missing section --EXPECT--, --EXPECTF-- or --EXPECTREGEX--",
        ),
        (
            "twice.phpt",
            "--TEST--\nx\n--FILE--\n<?php\n--FILE--\n<?php\n--EXPECT--\n",
            "duplicated FILE section",
        ),
    ] {
        let test_path = broken_folder.join(file_name);
        std::fs::write(&test_path, test_text).expect("a broken test");
        let read_error = PhpTest::read_test(&test_path).err();
        assert_eq!(read_error.as_deref(), Some(expected_error), "{file_name}");
    }
}

/// A run of nphp that never ends is stopped at the time limit and is a
/// finding, and the run goes on. A stand-in for PHP passes the test, so
/// that nphp's own runs are judged.
#[test]
fn stop_hanging_nphp() {
    let hang_folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("php_tests_hang");
    std::fs::create_dir_all(&hang_folder).expect("a folder for the test");
    let stand_in_path = hang_folder.join("php_stand_in.sh");
    std::fs::write(&stand_in_path, "#!/bin/sh\necho done\n").expect("a stand-in for PHP");
    std::process::Command::new("chmod")
        .arg("+x")
        .arg(&stand_in_path)
        .status()
        .expect("chmod");
    let test_path = hang_folder.join("hangs.phpt");
    std::fs::write(
        &test_path,
        "--TEST--\nnphp never ends\n--FILE--\n<?php\nwhile (true) {\n}\n--EXPECT--\ndone\n",
    )
    .expect("the test");
    let hang_limit = Duration::from_secs(1);
    let test_runner = TestRunner::create_runner(
        &stand_in_path,
        Path::new(env!("CARGO_BIN_EXE_nphp")),
        &hang_folder,
        hang_limit,
    );
    let start_time = Instant::now();
    let test_report = test_runner.judge_test(&test_path);
    assert_eq!(
        test_report.test_outcome,
        TestOutcome::NphpDiffers,
        "{test_report:?}"
    );
    assert_eq!(
        test_report.finding_text.as_deref(),
        Some("nphp runs past 1s in interpreter mode; nphp runs past 1s in compiler mode")
    );
    assert!(
        start_time.elapsed() < Duration::from_secs(10),
        "{:?}",
        start_time.elapsed()
    );
    check_nothing_left(&hang_folder, &["hangs.phpt", "php_stand_in.sh"]);
}

/// Every fixture ends as it should: one of each outcome, and each kind of
/// section given to the runs as PHP's runner gives it.
#[test]
#[ignore = "needs PHP 8.5; run with --ignored"]
fn judge_each_kind_of_test() {
    let copy_folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("php_tests_fixtures");
    let _ = std::fs::remove_dir_all(&copy_folder);
    std::fs::create_dir_all(&copy_folder).expect("a folder for the fixtures");
    let mut fixture_items = Vec::new();
    for folder_entry in std::fs::read_dir(find_fixture_folder()).expect("the fixtures") {
        let fixture_path = folder_entry.expect("a fixture").path();
        let file_name = fixture_path
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        std::fs::copy(&fixture_path, copy_folder.join(&file_name)).expect("a copy");
        fixture_items.push(file_name);
    }
    let test_runner = TestRunner::create_runner(
        &find_php_binary(),
        Path::new(env!("CARGO_BIN_EXE_nphp")),
        &copy_folder,
        Duration::from_secs(3),
    );
    let expected_items = [
        ("passes.phpt", TestOutcome::BothPass, ""),
        ("expect_format.phpt", TestOutcome::BothPass, ""),
        ("expect_pattern.phpt", TestOutcome::BothPass, ""),
        ("settings.phpt", TestOutcome::BothPass, ""),
        ("file_end.phpt", TestOutcome::BothPass, ""),
        ("external_files.phpt", TestOutcome::BothPass, ""),
        ("done_marker.phpt", TestOutcome::BothPass, ""),
        (
            "differs.phpt",
            TestOutcome::NphpDiffers,
            "interpreter mode, compiler mode",
        ),
        (
            "refused.phpt",
            TestOutcome::NphpRefuses,
            "nphp: not supported: the function \"serialize()\"",
        ),
        (
            "environment.phpt",
            TestOutcome::NphpRefuses,
            "nphp: not supported: the function \"getenv()\"",
        ),
        (
            "arguments.phpt",
            TestOutcome::NphpRefuses,
            "nphp: not supported: arguments to a script",
        ),
        (
            "script_input.phpt",
            TestOutcome::NphpRefuses,
            "nphp: not supported: the constant STDIN",
        ),
        (
            "clean_after.phpt",
            TestOutcome::NphpRefuses,
            "nphp: not supported: the function",
        ),
        (
            "skipped.phpt",
            TestOutcome::LeftOut,
            "PHP skips it: always skipped",
        ),
        ("never_ends.phpt", TestOutcome::LeftOut, "PHP fails it"),
        (
            "web_request.phpt",
            TestOutcome::LeftOut,
            "it needs a web request",
        ),
        (
            "unknown_section.phpt",
            TestOutcome::LeftOut,
            "PHP's runner refuses it",
        ),
    ];
    for (file_name, expected_outcome, expected_start) in expected_items {
        let test_report = test_runner.judge_test(&copy_folder.join(file_name));
        assert_eq!(
            (
                test_report.test_outcome,
                test_report.finding_text.as_deref()
            ),
            (expected_outcome, None),
            "{file_name}: {test_report:?}"
        );
        assert!(
            test_report.detail_text.starts_with(expected_start),
            "{file_name}: {:?} doesn't start with {expected_start:?}",
            test_report.detail_text
        );
    }
    let fixture_count = fixture_items
        .iter()
        .filter(|file_name| file_name.ends_with(".phpt"))
        .count();
    assert_eq!(
        fixture_count,
        expected_items.len(),
        "every fixture is judged"
    );
    // --CLEAN-- removed what PHP's run of clean_after.phpt left.
    let kept_items: Vec<&str> = fixture_items.iter().map(String::as_str).collect();
    check_nothing_left(&copy_folder, &kept_items);
}

/// The CI check: every test of the list of passing tests still passes.
#[test]
#[ignore = "needs PHP 8.5 and PHP's tests; run with --ignored"]
fn pass_listed_tests() {
    let test_root = find_test_root();
    let listed_items = read_passing_list();
    let path_items: Vec<PathBuf> = listed_items
        .iter()
        .map(|test_name| test_root.join(test_name))
        .collect();
    let report_items = judge_all_tests(&test_root, &path_items);
    let failed_items: Vec<String> = report_items
        .iter()
        .filter(|test_report| test_report.test_outcome != TestOutcome::BothPass)
        .map(describe_report)
        .collect();
    println!(
        "{} of the {} listed tests pass",
        report_items.len() - failed_items.len(),
        report_items.len()
    );
    assert!(
        failed_items.is_empty(),
        "listed tests that don't pass:\n{}",
        failed_items.join("\n")
    );
}

/// All of PHP's tests: writes the outcome of each, the counts and the
/// tests that newly pass into `target/php-tests/`, and fails when a
/// listed test stopped passing.
#[test]
#[ignore = "needs PHP 8.5 and PHP's tests; run with --ignored"]
fn run_all_tests() {
    let test_root = find_test_root();
    let mut path_items = Vec::new();
    // `PHP_TEST_FOLDER=ext/ctype/tests`: only the tests of a folder.
    let asked_folder = std::env::var("PHP_TEST_FOLDER").ok();
    let is_asked = |test_name: &str| {
        asked_folder
            .as_ref()
            .is_none_or(|asked_folder| Path::new(test_name).starts_with(asked_folder))
    };
    for folder_name in list_test_folders() {
        if is_asked(&folder_name) {
            collect_test_paths(&test_root.join(folder_name), &mut path_items);
        }
    }
    path_items.sort();
    let start_time = Instant::now();
    let report_items = judge_all_tests(&test_root, &path_items);
    println!(
        "{} tests in {:.0?}",
        report_items.len(),
        start_time.elapsed()
    );

    let report_folder = test_root.parent().expect("target/php-tests").to_path_buf();
    let outcome_text: String = report_items
        .iter()
        .map(|test_report| format!("{}\n", describe_report(test_report)))
        .collect();
    std::fs::write(report_folder.join("outcomes.txt"), outcome_text).expect("outcomes.txt");

    let count_table = write_count_table(&report_items);
    std::fs::write(report_folder.join("counts.md"), &count_table).expect("counts.md");
    println!("{count_table}");

    let finding_items: Vec<String> = report_items
        .iter()
        .filter_map(|test_report| {
            test_report
                .finding_text
                .as_ref()
                .map(|finding_text| format!("{}: {finding_text}", test_report.test_name))
        })
        .collect();
    let test_runner = TestRunner::create_runner(
        &find_php_binary(),
        Path::new(env!("CARGO_BIN_EXE_nphp")),
        &test_root,
        TEST_RUN_LIMIT,
    );
    println!(
        "PHP's runner's settings nphp doesn't take yet: {}",
        test_runner.list_dropped_settings().join(" ")
    );
    println!("hangs and crashes of nphp: {}", finding_items.len());
    for finding_line in &finding_items {
        println!("  {finding_line}");
    }

    let mut listed_items = read_passing_list();
    listed_items.retain(|test_name| is_asked(test_name));
    let passing_items: BTreeSet<String> = report_items
        .iter()
        .filter(|test_report| test_report.test_outcome == TestOutcome::BothPass)
        .map(|test_report| test_report.test_name.clone())
        .collect();
    let new_items: Vec<&String> = passing_items.difference(&listed_items).collect();
    let lost_items: Vec<&String> = listed_items.difference(&passing_items).collect();
    // Those of the folders that weren't asked for stay as they are.
    let mut kept_items = read_passing_list();
    kept_items.retain(|test_name| !is_asked(test_name));
    let mut list_text = read_list_header();
    for test_name in kept_items.union(&passing_items) {
        list_text.push_str(test_name);
        list_text.push('\n');
    }
    std::fs::write(report_folder.join("passing_tests.txt"), list_text).expect("passing_tests.txt");
    println!(
        "newly passing: {} (the whole new list is in {})",
        new_items.len(),
        report_folder.join("passing_tests.txt").display()
    );
    for test_name in &new_items {
        println!("  {test_name}");
    }
    assert!(
        lost_items.is_empty(),
        "listed tests that stopped passing:\n{}",
        lost_items
            .iter()
            .map(|test_name| test_name.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn find_fixture_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/php_tests/fixtures")
}

fn find_php_binary() -> PathBuf {
    PathBuf::from(std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string()))
}

fn find_test_root() -> PathBuf {
    let test_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/php-tests")
        .join(TEST_TAG_NAME);
    assert!(
        test_root.join(".checked").is_file(),
        "PHP's tests are not in {}: run sh comparison/php_tests/fetch_php_tests.sh first",
        test_root.display()
    );
    test_root
}

/// The folders of tests, the core's and those of the extensions of
/// `comparison/php_tests/extension_tests.txt`: the counts are given for
/// each.
fn list_test_folders() -> Vec<String> {
    let list_path = find_list_path().with_file_name("extension_tests.txt");
    let list_text = std::fs::read_to_string(list_path).expect("extension_tests.txt");
    let extension_folders = list_text
        .lines()
        .filter(|list_line| !list_line.starts_with('#'))
        .filter_map(|list_line| list_line.split_whitespace().next())
        .map(|extension_name| format!("ext/{extension_name}/tests"));
    CORE_FOLDER_ITEMS
        .iter()
        .map(|folder_name| folder_name.to_string())
        .chain(extension_folders)
        .collect()
}

fn find_list_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison/php_tests/passing_tests.txt")
}

/// The tests of the list of passing tests.
fn read_passing_list() -> BTreeSet<String> {
    std::fs::read_to_string(find_list_path())
        .expect("comparison/php_tests/passing_tests.txt")
        .lines()
        .map(str::trim)
        .filter(|list_line| !list_line.is_empty() && !list_line.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// The comment lines at the top of the list of passing tests.
fn read_list_header() -> String {
    std::fs::read_to_string(find_list_path())
        .expect("comparison/php_tests/passing_tests.txt")
        .lines()
        .take_while(|list_line| list_line.starts_with('#'))
        .map(|list_line| format!("{list_line}\n"))
        .collect()
}

fn collect_test_paths(folder_path: &Path, path_items: &mut Vec<PathBuf>) {
    let Ok(folder_entries) = std::fs::read_dir(folder_path) else {
        return;
    };
    for folder_entry in folder_entries.flatten() {
        let entry_path = folder_entry.path();
        if entry_path.is_dir() {
            collect_test_paths(&entry_path, path_items);
        } else if entry_path
            .extension()
            .is_some_and(|file_ending| file_ending == "phpt")
        {
            path_items.push(entry_path);
        }
    }
}

/// Judges the tests on as many threads as the machine has, then those
/// that may not run beside others (PHP's runner's `--CONFLICTS--`, or a
/// `CONFLICTS` file in their folder) one by one. The reports come in the
/// order of `path_items`.
fn judge_all_tests(test_root: &Path, path_items: &[PathBuf]) -> Vec<TestReport> {
    let test_runner = TestRunner::create_runner(
        &find_php_binary(),
        Path::new(env!("CARGO_BIN_EXE_nphp")),
        test_root,
        TEST_RUN_LIMIT,
    );
    let (lone_items, shared_items): (Vec<usize>, Vec<usize>) =
        (0..path_items.len()).partition(|&path_index| is_running_alone(&path_items[path_index]));
    let report_map = Mutex::new(BTreeMap::new());
    let next_index = AtomicUsize::new(0);
    let done_count = AtomicUsize::new(0);
    let thread_count =
        std::thread::available_parallelism().map_or(4, |thread_count| thread_count.get());
    std::thread::scope(|thread_scope| {
        for _ in 0..thread_count {
            thread_scope.spawn(|| {
                loop {
                    let shared_index = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(&path_index) = shared_items.get(shared_index) else {
                        break;
                    };
                    let test_report = test_runner.judge_test(&path_items[path_index]);
                    report_map
                        .lock()
                        .expect("the reports")
                        .insert(path_index, test_report);
                    show_progress(
                        done_count.fetch_add(1, Ordering::Relaxed) + 1,
                        path_items.len(),
                    );
                }
            });
        }
    });
    for path_index in lone_items {
        let test_report = test_runner.judge_test(&path_items[path_index]);
        report_map
            .lock()
            .expect("the reports")
            .insert(path_index, test_report);
        show_progress(
            done_count.fetch_add(1, Ordering::Relaxed) + 1,
            path_items.len(),
        );
    }
    report_map
        .into_inner()
        .expect("the reports")
        .into_values()
        .collect()
}

fn show_progress(done_count: usize, test_count: usize) {
    if done_count.is_multiple_of(1000) || done_count == test_count {
        eprintln!("{done_count} of {test_count} tests");
    }
}

fn is_running_alone(test_path: &Path) -> bool {
    let has_section = std::fs::read(test_path).is_ok_and(|test_bytes| {
        test_bytes
            .windows(15)
            .any(|byte_window| byte_window == b"\n--CONFLICTS--\n")
    });
    has_section || test_path.with_file_name("CONFLICTS").is_file()
}

/// A line of `outcomes.txt`: the outcome, the test and why.
fn describe_report(test_report: &TestReport) -> String {
    let mut report_line = format!(
        "{}\t{}\t{}",
        test_report.test_outcome.describe_outcome(),
        test_report.test_name,
        test_report.detail_text
    );
    if let Some(finding_text) = &test_report.finding_text {
        report_line.push_str(&format!(" [finding: {finding_text}]"));
    }
    report_line
}

/// The counts for each folder, as a Markdown table for
/// `dev-docs/07-php-tests.md`.
fn write_count_table(report_items: &[TestReport]) -> String {
    let folder_items = list_test_folders();
    let mut count_map: BTreeMap<&str, [usize; 4]> = BTreeMap::new();
    for test_report in report_items {
        let folder_name = folder_items
            .iter()
            .map(String::as_str)
            .filter(|folder_name| {
                test_report
                    .test_name
                    .starts_with(&format!("{folder_name}/"))
            })
            .max_by_key(|folder_name| folder_name.len())
            .unwrap_or("other");
        count_map.entry(folder_name).or_default()[test_report.test_outcome as usize] += 1;
    }
    let mut table_text = String::from(
        "| Folder | Tests | PHP passes | nphp passes | Differs | Refused | Left out |\n|---|---:|---:|---:|---:|---:|---:|\n",
    );
    let mut total_counts = [0; 4];
    let mut write_row = |folder_name: &str, outcome_counts: [usize; 4]| {
        let [pass_count, differ_count, refuse_count, leave_count] = outcome_counts;
        table_text.push_str(&format!(
            "| {folder_name} | {} | {} | {pass_count} | {differ_count} | {refuse_count} | {leave_count} |\n",
            pass_count + differ_count + refuse_count + leave_count,
            pass_count + differ_count + refuse_count,
        ));
    };
    for folder_name in folder_items.iter().map(String::as_str).chain(["other"]) {
        if let Some(&outcome_counts) = count_map.get(folder_name) {
            write_row(&format!("`{folder_name}`"), outcome_counts);
            for (total_count, outcome_count) in total_counts.iter_mut().zip(outcome_counts) {
                *total_count += outcome_count;
            }
        }
    }
    write_row("**All**", total_counts);
    table_text
}

/// That a folder holds only `kept_items`: a run left nothing of its own.
fn check_nothing_left(folder_path: &Path, kept_items: &[&str]) {
    let left_items: Vec<String> = std::fs::read_dir(folder_path)
        .expect("the folder")
        .map(|folder_entry| {
            folder_entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|file_name| !kept_items.contains(&file_name.as_str()))
        .collect();
    assert!(
        left_items.is_empty(),
        "left beside the tests: {left_items:?}"
    );
}
