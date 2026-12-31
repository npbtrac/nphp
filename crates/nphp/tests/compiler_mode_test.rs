//! Compiler mode, `nphp compile <file.php> -o <program>`: the program it
//! writes must behave as interpreter mode does, on the
//! comparison's scripts and on every kind of script and error. The programs run on Linux on x86-64
//! only, so these tests do too.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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
        std::env::temp_dir().join(format!("nphp-compile-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

fn find_comparison_folder(script_folder: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../comparison")
        .join(script_folder)
}

/// What a run gave: exit code, output, error output.
type RunAnswer = (Option<i32>, Vec<u8>, String);

fn describe_output(script_output: Output) -> RunAnswer {
    (
        script_output.status.code(),
        script_output.stdout,
        String::from_utf8_lossy(&script_output.stderr).into_owned(),
    )
}

/// Writes the files, then runs `main.php` in interpreter mode and as a
/// compiled program; gives both answers.
fn run_both_modes(test_name: &str, file_items: &[(&str, &str)]) -> (RunAnswer, RunAnswer) {
    let test_folder = create_test_folder(test_name);
    for (file_name, file_text) in file_items {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &["main.php"]));
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert_eq!(
        compile_output.status.code(),
        Some(0),
        "{test_name}: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let program_output = Command::new(test_folder.join("main"))
        .current_dir(&test_folder)
        .output_within_limit()
        .expect("the program runs");
    let _ = std::fs::remove_dir_all(&test_folder);
    (
        hide_test_folder(interpreter_answer, &test_folder),
        hide_test_folder(describe_output(program_output), &test_folder),
    )
}

/// The test's folder, in a run's output, as `ROOT`: PHP's messages name
/// files by their full paths.
fn hide_test_folder(run_answer: RunAnswer, test_folder: &Path) -> RunAnswer {
    let folder_text = test_folder.to_string_lossy().into_owned();
    let output_text = String::from_utf8_lossy(&run_answer.1).replace(&folder_text, "ROOT");
    (
        run_answer.0,
        output_text.into_bytes(),
        run_answer.2.replace(&folder_text, "ROOT"),
    )
}

fn check_same_answer(test_name: &str, file_items: &[(&str, &str)]) -> RunAnswer {
    let (interpreter_answer, program_answer) = run_both_modes(test_name, file_items);
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
}

/// Adds a million random numbers from 1 to 10: about 5,500,000.
const RANDOM_SUM_SCRIPT: &str = "<?php\n$sum = 0;\nfor ($i = 0; $i < 1000000; $i++) {\n    $sum = $sum + rand(1, 10);\n}\necho $sum;\n";

#[test]
fn compile_random_sum() {
    let test_folder = create_test_folder("random-sum");
    std::fs::write(test_folder.join("loop_sum.php"), RANDOM_SUM_SCRIPT).expect("a script");
    let program_path = test_folder.join("loop_sum");
    let compile_output = run_nphp_in(
        &test_folder,
        &[
            "compile",
            "loop_sum.php",
            "-o",
            program_path.to_str().expect("utf-8"),
        ],
    );
    assert_eq!(compile_output.status.code(), Some(0));
    assert!(compile_output.stdout.is_empty() && compile_output.stderr.is_empty());
    let program_output = Command::new(&program_path)
        .output_within_limit()
        .expect("runs");
    let _ = std::fs::remove_dir_all(&test_folder);
    assert_eq!(program_output.status.code(), Some(0));
    let printed_sum: i64 = String::from_utf8_lossy(&program_output.stdout)
        .parse()
        .expect("a whole number");
    assert!(
        (5_468_000..=5_532_000).contains(&printed_sum),
        "{printed_sum}"
    );
}

/// The program reads view.php's text when it is compiled: it runs from
/// any folder, with no PHP files next to it.
#[test]
fn compile_web_script() {
    let test_folder = create_test_folder("web-script");
    let program_path = test_folder.join("index");
    let compile_output = run_nphp_in(
        &find_comparison_folder("."),
        &[
            "compile",
            "script-web.php",
            "-o",
            program_path.to_str().expect("utf-8"),
        ],
    );
    assert_eq!(compile_output.status.code(), Some(0));
    let program_output = Command::new(&program_path)
        .current_dir(std::env::temp_dir())
        .output_within_limit()
        .expect("runs");
    let _ = std::fs::remove_dir_all(&test_folder);
    let output_text = String::from_utf8_lossy(&program_output.stdout).into_owned();
    let value_text = output_text
        .strip_prefix("<strong> Value is ")
        .and_then(|rest_text| rest_text.strip_suffix('1'))
        .unwrap_or_else(|| panic!("{output_text:?}"));
    assert!(
        (2..=200).contains(&value_text.parse::<i64>().expect("a number")),
        "{output_text}"
    );
}

#[test]
fn run_like_interpreter_mode() {
    let (exit_code, output_bytes, _) = check_same_answer(
        "includes",
        &[
            (
                "main.php",
                "<?php\n$a = 1;\necho include('part.php');\necho include 'part.php';\necho $b;",
            ),
            ("part.php", "[<?php echo $a; $a++; $b = 40 + $a ?>]\n"),
        ],
    );
    assert_eq!(
        (exit_code, output_bytes.as_slice()),
        (Some(0), &b"[1]\n1[2]\n143"[..])
    );
    let (_, output_bytes, _) = check_same_answer(
        "order",
        &[(
            "main.php",
            "<?php $a = 1; echo $a + ($a = 5); ?> <?php $b = 1; echo ($b = 2) + $b; ?> <?php $c = 1; echo $c + $c++; ?> <?php $d = 1; echo $d++ + $d; ?> <?php for ($i = 0; $i < 3; $i++) { echo $i++; } echo $i;",
        )],
    );
    assert_eq!(output_bytes, b"10 4 3 3 024");
    let (_, output_bytes, _) = check_same_answer(
        "numbers",
        &[(
            "main.php",
            "<?php echo 9223372036854775807; ?> <?php echo 0; ?> <?php echo rand(5, 5) + rand(7, 7); ?> <?php $x = 4294967296 + 2147483648; echo $x; ?> <?php for ($i = 9223372036854775800; $i < 9223372036854775806; $i++) { echo $i; }",
        )],
    );
    assert_eq!(output_bytes, b"9223372036854775807 0 12 6442450944 922337203685477580092233720368547758019223372036854775802922337203685477580392233720368547758049223372036854775805");
}

#[test]
fn pick_numbers_in_range() {
    let (exit_code, output_bytes, _) = run_both_modes(
        "rand",
        &[("main.php", "<?php for ($i = 0; $i < 2000; $i++) { echo rand(10, 1); ?>,<?php echo rand(0, 9223372036854775807); ?>;<?php }")],
    )
    .1;
    assert_eq!(exit_code, Some(0));
    let output_text = String::from_utf8(output_bytes).expect("utf-8");
    let mut seen_small = std::collections::BTreeSet::new();
    for pair_text in output_text.split_terminator(';') {
        let (small_text, large_text) = pair_text.split_once(',').expect("a pair");
        let small_number: i64 = small_text.parse().expect("a number");
        assert!((1..=10).contains(&small_number));
        seen_small.insert(small_number);
        large_text
            .parse::<i64>()
            .expect("a 64-bit number, not negative");
    }
    assert_eq!(seen_small.len(), 10, "every number from 1 to 10 comes up");
}

/// Output larger than the program's 64 KiB buffer, in small pieces and
/// in one text larger than the buffer.
#[test]
fn write_large_output() {
    let (_, output_bytes, _) = check_same_answer(
        "many",
        &[(
            "main.php",
            "<?php for ($i = 0; $i < 100000; $i++) { echo $i; ?> <?php }",
        )],
    );
    assert_eq!(output_bytes.len(), 488_890 + 100_000);
    let large_text = "x".repeat(200_000);
    let (_, output_bytes, _) = check_same_answer(
        "text",
        &[(
            "main.php",
            &format!("a<?php echo 1 ?>{large_text}<?php echo 2;"),
        )],
    );
    assert_eq!(output_bytes.len(), 200_003);
}

/// Floats, `true`, `false`, `null` and arithmetic, in variables and
/// written in the script: what `php -n` 8.5.13 prints.
#[test]
fn compute_every_type_like_php() {
    let script_text = "<?php
$f = 1.5; $f++; echo $f; $f--; $f--; echo $f; echo 0;
$n = null; $n++; echo $n; echo 0;
$a = 7; $b = 2; $c = $a / $b; echo $c; echo 0; $d = $c * $b; echo $d; echo 0;
echo $a % $b; echo $a - $b * 3; echo -$a; echo 0;
$big = 9223372036854775807; $big++; echo $big; echo 0;
$m = -9223372036854775807 - 1; $q = $m / -1; echo $q; echo $m % -1; echo 0;
$t = true; $z = false; $u = null; echo $t; echo $z; echo $u; echo $t + $t; echo 0;
$x = 1e308; $y = $x * 10; echo $y; echo -$y; echo 0;
$h = 0.1; $g = $h + 0.2; echo $g; echo 0; $k = -0.0; echo $k; echo 0;
for ($i = 0.5; $i < 3; $i++) echo $i;
echo 0; $r = rand(2.0, $t + 1); echo $r; echo 0;
$s = $f; $f = 9; echo $s; echo 1e15; echo 0.00001;
";
    let (exit_code, output_bytes, error_text) =
        check_same_answer("types", &[("main.php", script_text)]);
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        String::from_utf8_lossy(&output_bytes),
        "2.50.5010".to_string()
            + "3.507011-70"
            + "9.2233720368548E+180"
            + "9.2233720368548E+1800"
            + "120"
            + "INF-INF0"
            + "0.30-00"
            + "0.51.52.5"
            + "020"
            + "0.51.0E+151.0E-5"
    );
}

/// Arithmetic on values in variables (overflow to a float for `*`, `-`
/// and `--`, `%` with negative sides, exact division), float printing,
/// `true`, `false` and `null` in any case, and which values are true
/// as conditions: what `php -n` 8.5.13 prints.
#[test]
fn compute_edge_cases_like_php() {
    let script_text = "<?php
$a = 10; $b = 5; echo $a / $b, ' ', $a / $b === 2, '|';
$c = -7; $d = 3; echo $c % $d, ' ', $c % -$d, ' ', 7 % -$d, '|';
$e = 4611686018427387904; echo $e * 4, '|';
$f = -9223372036854775807; echo $f - 2, '|';
$m = -9223372036854775807 - 1; $m--; echo $m, '|';
$g = 7.0; $h = 2; echo $g % $h, ' ', $g / $h, ' ', $g * 2 / 7, '|';
$p = 1e25; $q = 1.5e300; $r = 1e8; $s = 5e-324; echo $p, ' ', $q * $r, ' ', $s, ' ', .5, 5., '|';
echo True + TRUE, NULL . 'x', False . 'y', tRuE, '|';
$k = 0.0; if ($k) { echo 1; } $k = '0.0'; if ($k) { echo 2; } $k = ' '; if ($k) { echo 3; }
$k = -0.0; if ($k) { echo 4; } $k = '00'; if ($k) { echo 5; } $k = ''; if ($k) { echo 6; }
$k = null; if ($k) { echo 7; } $k = '0'; if ($k) { echo 8; } $k = 0.5; if ($k) { echo 9; }
";
    let (exit_code, output_bytes, error_text) =
        check_same_answer("edge-cases", &[("main.php", script_text)]);
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        String::from_utf8_lossy(&output_bytes),
        "2 1|-1 -1 1|1.844674407371E+19|-9.2233720368548E+18|-9.2233720368548E+18|".to_string()
            + "1 3.5 2|1.0E+25 1.5E+308 4.9406564584125E-324 0.55|2xy1|2359"
    );
}

/// `%` and `/` by powers of two (a mask and a shift for a left side from
/// 0 up, the general way below 0 or for another type), and every
/// comparison as an `if` or `while` condition, with whole numbers and
/// other types: what `php -n` 8.5.13 prints.
#[test]
fn divide_and_compare_like_php() {
    let script_text = r#"<?php
$a = 37; $b = -37; $c = 64; $d = 9223372036854775807; $e = 2147483648;
echo $a % 2, $a % 8, $b % 8, $c % 8, $d % 4, ' ', $e % 1024, $e % 2147483648, '|';
echo $a / 2, ' ', $c / 8, ' ', $b / 4, ' ', $d / 2, ' ', $e / 1024, ' ', $c / 2147483648, '|';
$f = 2.5; $s = '12'; $n = null;
echo $f / 2, ' ', $s % 8, ' ', $s / 4, ' ', $n / 2, '|';
$i = 0; $h = 3;
while ($i < 6) {
    if ($i == $h) { echo 'e'; } elseif ($i != 4 && $i <= 1) { echo 'l'; } elseif ($i > 4) { echo 'g'; } else { echo '-'; }
    if ($i >= 5) { echo 'G'; }
    if ($i === 2) { echo 'I'; }
    if ($i !== 2) { echo 'N'; }
    $i++;
}
echo '|';
if ($f > 2) { echo 'f'; } if ($s == 12) { echo 's'; } if ($n < 1) { echo 'n'; } if ($s === 12) { echo 'x'; }
if ('a' < 'b') { echo 'w'; } if ($f <= 2.5) { echo 'q'; }
$m = 3000000000; if ($m > 2999999999) { echo 'M'; } if ($m != -3000000000) { echo 'm'; }
"#;
    let (exit_code, output_bytes, error_text) =
        check_same_answer("powers", &[("main.php", script_text)]);
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        String::from_utf8_lossy(&output_bytes),
        "15-503 00|18.5 8 -9.25 4.6116860184274E+18 2097152 2.9802322387695E-8|".to_string()
            + "1.25 4 3 0|lNlN-IeN-NgGN|fsnwqMm"
    );
}

/// Strings and `.`: what `php -n` 8.5.13 prints, byte for byte.
#[test]
fn join_strings_like_php() {
    let script_text = r#"<?php
echo 'it\'s \\ \n'; echo "|"; echo "tab\tq\"\q\$x $ {} \\\r"; echo "|";
echo ' 5 ' + 1; echo "|"; echo '1e3' * 1; echo "|"; echo '.5' + 0; echo "|";
echo '9223372036854775808' + 0; echo "|"; echo '-5' - 1; echo "|"; echo 1 . 2; echo "|";
echo 1.0 . ''; echo "|"; echo true . null . false; echo "|"; echo 'a' . 1 + 2; echo "|";
$s = '5'; $s++; echo $s; echo "|"; $t = '2.5'; $t--; echo $t; echo "|";
echo rand('3', '3'); echo rand(' 4', 4); echo "|"; echo -'3'; echo "|";
$a = 'x'; $b = $a; $a = $a . 'y'; echo $a . $b; echo "|";
$n = ''; for ($i = 0; $i < 5; $i++) { $n = $n . $i; } echo $n; echo "|";
echo 0.1 + 0.2 . ''; echo "|"; echo 7 / 2 . 'x'; echo "|"; echo "\\0" . 'z'; echo "|";
$e = ''; echo $e; echo 'é' . "é"; echo "|"; echo '10' % '3'; echo "|"; echo '3' * '4';
$m = $a; $m = 1; echo $a; $k = $a . $a; $a = 2; echo $k;
"#;
    let (exit_code, output_bytes, error_text) =
        check_same_answer("strings", &[("main.php", script_text)]);
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    let mut php_bytes = b"it's \\ \\n|tab\tq\"\\q$x $ {} \\\r|".to_vec();
    php_bytes.extend_from_slice(
        "6|1000|0.5|9.2233720368548E+18|-6|12|1|1|a3|6|1.5|34|-3|xyx|01234|0.3|3.5x|\\0z|éé|1|12xyxyxy"
            .as_bytes(),
    );
    assert_eq!(output_bytes, php_bytes);
}

/// Comparisons, `!`, `&&` and `||` (which leave their right side alone
/// when the left decides) and `for` conditions: what `php -n` 8.5.13
/// prints.
#[test]
fn compare_and_decide_like_php() {
    let script_text = r#"<?php
$a = 1; $b = '1e0'; $c = 'abc'; $n = null; $f = 1.5; $z = 0;
echo $a == $b; echo '|'; echo $a === $b; echo '|'; echo $a != $c; echo '|'; echo $c < 'abd'; echo '|';
echo '10' < '9a'; echo '|'; echo '10' < '9'; echo '|'; echo $n == false; echo '|'; echo $n < -1; echo '|';
echo !$a; echo '|'; echo !$z; echo '|'; echo !!'0'; echo '|'; echo !''; echo '|';
echo $a && $c; echo '|'; echo $z && $undefined_never_read; echo '|'; echo $a || $undefined_too; echo '|';
echo $z || $n; echo '|'; echo $f > 1 && $f < 2; echo '|'; echo 1 + 2 == 3; echo '|'; echo 'a' . 1 == 'a1'; echo '|';
echo 1 < 2 == true; echo '|'; echo $f >= 1.5; echo '|'; echo $f <= 1.4; echo '|'; echo $a !== 1; echo '|';
$t = $a < 2; echo $t; echo '|'; $u = $c == 0; echo $u . 'x'; echo '|';
for ($i = 0; $i != 3 && $i <= 10; $i++) echo $i; echo '|';
for ($i = 10; $i > 7; $i--) echo $i; echo '|';
for ($i = 0; $i < 9 || $i == 20; $i++) { $i = $i + 2; echo $i; } echo '|';
for ($s = 'a'; $s != 'aaaa'; $s = $s . 'a') echo $s; echo '|';
for ($i = 0; !($i >= 3); $i++) echo $i; echo '|';
echo (1 < 2) + 1; echo '|'; echo -1 < 0; echo '|'; echo 0.1 + 0.2 == 0.3; echo '|';
echo true === true; echo '|'; echo null === null; echo '|'; echo 1.0 === 1; echo '|';
"#;
    let (exit_code, output_bytes, error_text) =
        check_same_answer("logic", &[("main.php", script_text)]);
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        String::from_utf8_lossy(&output_bytes),
        "1||1|1|1||1|1||1||1|1||1||1|1|1|1|1|||1|x|012|1098|258|aaaaaa|012|2|1||1|1||"
    );
}

/// `if`, `elseif`, `else if`, `else`, `while`, comments and `echo` with
/// several values: what `php -n` 8.5.13 prints.
#[test]
fn run_control_flow_like_php() {
    let script_text = r#"<?php
// Control flow: every form of if, while, comments and echo lists.
$n = 0; # a comment
while ($n < 12) { /* a comment
   over two lines */
    if ($n % 3 == 0) {
        echo 'f', $n;
    } elseif ($n % 3 == 1) {
        echo 'g';
    } else if ($n == 5) {
        echo 'five';
    } else {
        echo '-';
    }
    $n++;
}
echo "\n", 1, 2.5, true, null, 'x', "\n";
if (0) { echo 'no'; }
if ('0') { echo 'no'; } else { echo 'yes'; }
if ('a' && !null) { echo 'and'; }
if ($n > 100) { echo 'no'; } elseif ($n > 50) { echo 'no'; } elseif ($n == 12) { echo 'twelve'; }
while (false) { echo 'never'; }
$w = 3; while ($w--) { echo $w; }
$t = ''; while ($t != 'xxx') { $t = $t . 'x'; } echo $t; // end ?>
After <?php echo 'it'; # also ends at the tag ?>
<?php for ($i = 0; $i < 3; $i++) { if ($i == 1) { echo 'one'; } else { echo $i; } }
"#;
    let (exit_code, output_bytes, error_text) =
        check_same_answer("control", &[("main.php", script_text)]);
    assert_eq!((exit_code, error_text.as_str()), (Some(0), ""));
    assert_eq!(
        String::from_utf8_lossy(&output_bytes),
        "f0g-f3gfivef6g-f9g-\n12.51x\nyesandtwelve210xxxAfter it0one2"
    );
}

/// PHP's warnings, notices, deprecations and errors (epic 16, story 2),
/// and nphp's own limits, the same in both modes.
/// Loops that work with whole numbers until one grows too large, changes
/// type or loses its value: the copy of the loop without type checks is
/// left at the right place. The texts looked for are PHP's.
#[test]
fn leave_whole_number_loops_like_php() {
    let script_folder = find_comparison_folder("same_output");
    let read_script = |file_name: &str| {
        std::fs::read_to_string(script_folder.join(file_name)).expect("a script of the comparison")
    };
    let (_, output_bytes, _) = check_same_answer(
        "whole-loops",
        &[
            ("main.php", &read_script("whole_loops.php")),
            ("whole_loops_part.inc", &read_script("whole_loops_part.inc")),
        ],
    );
    let output_text = String::from_utf8_lossy(&output_bytes);
    for expected_text in [
        "9223372036854775807 -9223372036854775808 3.75E+20 9.2233720368548E+18\n9.2233720368548E+18 ",
        "0 1 3 1.5 5.5 10 16 23 31 none ",
        " 68:98 70:34 72 11 992\n2 6 1 8 24 58 \n6 9 10 5.5 14.5 \n",
        "\n5 1.5 az null\n",
        "Modulo by zero",
    ] {
        assert!(
            output_text.contains(expected_text),
            "{expected_text}: {output_text}"
        );
    }
}

#[test]
fn report_the_same_errors() {
    for (test_name, file_items, (expected_code, expected_output, expected_error)) in [
        (
            "division",
            vec![("main.php", "<?php\n$a = 7;\necho 1;\necho $a /\n 0;")],
            (
                FAILURE_EXIT_CODE,
                "1\nFatal error: Uncaught DivisionByZeroError: Division by zero in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\n",
                "",
            ),
        ),
        (
            "division-constant",
            vec![("main.php", "<?php\necho 2;\necho 5 % 0;")],
            (
                FAILURE_EXIT_CODE,
                "2\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "lossy",
            vec![("main.php", "<?php\n$a = 7.5;\necho $a % 2;")],
            (
                0,
                "\nDeprecated: Implicit conversion from float 7.5 to int loses precision in ROOT/main.php on line 3\n1",
                "",
            ),
        ),
        (
            "nan-condition",
            vec![(
                "main.php",
                "<?php\n$a = 1e308 * 10;\n$b = $a - $a;\necho 1;\nif ($b) { echo 2; }",
            )],
            (
                0,
                "1\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 5\n2",
                "",
            ),
        ),
        (
            "nan-not",
            vec![(
                "main.php",
                "<?php\n$a = 1e308 * 10;\n$b = $a - $a;\necho 1 && !$b;",
            )],
            (
                0,
                "\nWarning: unexpected NAN value was coerced to bool in ROOT/main.php on line 4\n",
                "",
            ),
        ),
        (
            "nan",
            vec![("main.php", "<?php\n$a = 1e308 * 10;\necho $a - $a;")],
            (
                0,
                "\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 3\nNAN",
                "",
            ),
        ),
        (
            "decrement-null",
            vec![("main.php", "<?php\n$a = null; echo 3;\n$a--;")],
            (
                0,
                "3\nWarning: Decrement on type null has no effect, this will change in the next major version of PHP in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "text-plus",
            vec![("main.php", "<?php\n$a = 'abc';\necho $a + 1;")],
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught TypeError: Unsupported operand types: string + int in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "text-leading",
            vec![("main.php", "<?php\necho 1;\n$a = '5 apples';\necho $a * 2;")],
            (
                0,
                "1\nWarning: A non-numeric value encountered in ROOT/main.php on line 4\n10",
                "",
            ),
        ),
        (
            "text-step",
            vec![("main.php", "<?php\n$s = 'a';\n$s++;")],
            (
                0,
                "\nDeprecated: Increment on non-numeric string is deprecated, use str_increment() instead in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "join-nan",
            vec![("main.php", "<?php\n$x = 1e308 * 10;\n$y = 'a' . ($x - $x);")],
            (
                0,
                "\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "float-division",
            vec![(
                "main.php",
                "<?php\n$a = 1.0; $z = 0.0;\necho 1;\necho $a / $z;",
            )],
            (
                FAILURE_EXIT_CODE,
                "1\nFatal error: Uncaught DivisionByZeroError: Division by zero in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
                "",
            ),
        ),
        (
            "modulo-variable",
            vec![("main.php", "<?php\n$z = 0;\necho 5 % $z;")],
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "text-step-leading",
            vec![("main.php", "<?php\n$s = '5a';\n$s++;")],
            (
                0,
                "\nDeprecated: Increment on non-numeric string is deprecated, use str_increment() instead in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "bool-step",
            vec![("main.php", "<?php\n$b = true;\n$b++;")],
            (
                0,
                "\nWarning: Increment on type bool has no effect, this will change in the next major version of PHP in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "rand-float",
            vec![("main.php", "<?php\n$a = 1.5;\necho rand($a, 1);")],
            (
                0,
                "\nDeprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 3\n1",
                "",
            ),
        ),
        (
            "rand-string",
            vec![("main.php", "<?php\n$a = 'abc';\necho rand($a, 3);")],
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Uncaught TypeError: rand(): Argument #1 ($min) must be of type int, string given in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(3): rand('abc', 3)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        // PHP's memory limit stops the strings first (epic 16, story 5).
        (
            "text-too-large",
            vec![(
                "main.php",
                "<?php\n$s = 'x';\nfor ($i = 0; $i < 31; $i++) { $s = $s . $s; }",
            )],
            (
                FAILURE_EXIT_CODE,
                "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 134217728 bytes) in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
                "",
            ),
        ),
        // With no limit, nphp's own.
        (
            "text-too-large-no-limit",
            vec![(
                "main.php",
                "<?php ini_set('memory_limit', '-1');\n$s = 'x';\nfor ($i = 0; $i < 31; $i++) { $s = $s . $s; }",
            )],
            (
                FAILURE_EXIT_CODE,
                "",
                "nphp: error: the strings would take more than 1 GiB of memory in main.php on line 3\n",
            ),
        ),
        (
            "rand-null",
            vec![("main.php", "<?php\n$a = null;\necho rand($a, 0);")],
            (
                0,
                "\nDeprecated: rand(): Passing null to parameter #1 ($min) of type int is deprecated in ROOT/main.php on line 3\n0",
                "",
            ),
        ),
        (
            "unset",
            vec![
                ("main.php", "<?php echo include('v.php');"),
                ("v.php", "x\n<?php echo $sum ?>"),
            ],
            (
                0,
                "x\n\nWarning: Undefined variable $sum in ROOT/v.php on line 2\n1",
                "",
            ),
        ),
        (
            "unset-increment",
            vec![("main.php", "<?php\n\n$n++;")],
            (
                0,
                "\nWarning: Undefined variable $n in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "unset-condition",
            vec![("main.php", "<?php\nfor ($i = 0;\n $i <\n $top; $i++) {}")],
            (
                0,
                "\nWarning: Undefined variable $top in ROOT/main.php on line 4\n",
                "",
            ),
        ),
    ] {
        let (exit_code, output_bytes, error_text) = check_same_answer(test_name, &file_items);
        assert_eq!(exit_code, Some(expected_code), "{test_name}");
        assert_eq!(
            String::from_utf8_lossy(&output_bytes),
            expected_output,
            "{test_name}"
        );
        assert_eq!(error_text, expected_error, "{test_name}");
    }
}

/// A reader that goes away (`program | head -c 5`) ends the program
/// quietly with 0, as in interpreter mode.
#[test]
fn stop_quietly_on_a_closed_pipe() {
    let test_folder = create_test_folder("pipe");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php for ($i = 0; $i < 100000000; $i++) { echo $i; }",
    )
    .expect("test file");
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert_eq!(compile_output.status.code(), Some(0));
    for command_items in [
        vec![test_folder.join("main")],
        vec![
            PathBuf::from(env!("CARGO_BIN_EXE_nphp")),
            test_folder.join("main.php"),
        ],
    ] {
        let mut running_program = Command::new(&command_items[0])
            .args(&command_items[1..])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("runs");
        let command_text = format!("{command_items:?}");
        let first_bytes = common::read_first_within(
            &mut running_program,
            5,
            common::RUN_TIME_LIMIT,
            &command_text,
        );
        let mut error_bytes = Vec::new();
        let mut error_pipe = running_program.stderr.take().expect("piped");
        let exit_status =
            common::wait_within(&mut running_program, common::RUN_TIME_LIMIT, &command_text);
        let _ = error_pipe.read_to_end(&mut error_bytes);
        assert_eq!(first_bytes, b"01234");
        assert_eq!(exit_status.code(), Some(0), "{command_items:?}");
        assert!(error_bytes.is_empty(), "{command_items:?}");
    }
    let _ = std::fs::remove_dir_all(&test_folder);
}

/// A refused script is refused by compile with interpreter mode's
/// message, and no program is written.
#[test]
fn refuse_like_interpreter_mode() {
    let test_folder = create_test_folder("refuse");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php\n$a = 1;\necho $a |= new B;",
    )
    .expect("test file");
    let interpreter_output = run_nphp_in(&test_folder, &["main.php"]);
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert_eq!(compile_output.status.code(), Some(FAILURE_EXIT_CODE));
    assert_eq!(compile_output.stderr, interpreter_output.stderr);
    assert_eq!(
        String::from_utf8_lossy(&compile_output.stderr),
        "nphp: not supported: the keyword \"new\" in main.php on line 3\n"
    );
    assert!(!test_folder.join("main").exists());
    // References to what a call gives, objects, classes, constants and the forms the list leaves out.
    for (script_text, refusal_text) in [
        (
            "<?php function f() { return [1]; } [&$a, $b] = f();",
            "a reference (\"&\") to an element of what a call gives",
        ),
        ("<?php $a = new Foo();", "the keyword \"new\""),
        ("<?php class A {}", "the keyword \"class\""),
        ("<?php $a = 1; echo $a->b;", "the operator \"->\""),
        ("<?php A::b();", "the name \"A\""),
        ("<?php echo PHP_VERSION;", "the constant PHP_VERSION"),
        (
            "<?php echo serialize(1);",
            "the function \"serialize()\" (only rand() and the functions the script declares are)",
        ),
        ("<?php try { } finally { }", "the keyword \"try\""),
        ("<?php #[A] echo 1;", "attributes (\"#[\")"),
        (
            "<?php $a = 'x'; echo \"$a->b\";",
            "an object's property inside a string (\"$name->property\")",
        ),
    ] {
        std::fs::write(test_folder.join("main.php"), script_text).expect("test file");
        let interpreter_output = run_nphp_in(&test_folder, &["main.php"]);
        let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
        assert_eq!(
            compile_output.status.code(),
            Some(FAILURE_EXIT_CODE),
            "{script_text}"
        );
        assert_eq!(
            compile_output.stderr, interpreter_output.stderr,
            "{script_text}"
        );
        assert_eq!(
            String::from_utf8_lossy(&compile_output.stderr),
            format!("nphp: not supported: {refusal_text} in main.php on line 1\n"),
            "{script_text}"
        );
        assert!(!test_folder.join("main").exists(), "{script_text}");
    }
    std::fs::write(test_folder.join("main.php"), "<?php echo 1;").expect("test file");
    let folder_output = run_nphp_in(
        &test_folder,
        &["compile", "main.php", "-o", "no-such-folder/main"],
    );
    assert_eq!(folder_output.status.code(), Some(FAILURE_EXIT_CODE));
    assert!(
        String::from_utf8_lossy(&folder_output.stderr)
            .starts_with("nphp: cannot write the program no-such-folder/main: ")
    );
    for wrong_items in [
        vec!["compile"],
        vec!["compile", "main.php"],
        vec!["compile", "main.php", "main"],
        vec!["compile", "main.php", "-x", "main"],
    ] {
        let wrong_output = run_nphp_in(&test_folder, &wrong_items);
        assert_eq!(wrong_output.status.code(), Some(2), "{wrong_items:?}");
        assert!(
            String::from_utf8_lossy(&wrong_output.stderr)
                .starts_with("nphp: compile takes a file, -o and the program's path")
        );
    }
    let _ = std::fs::remove_dir_all(&test_folder);
}

/// How many bytes of its file a program maps to run, and how many only to
/// read, by the program headers of its ELF file.
fn read_map_sizes(program_bytes: &[u8]) -> (u64, u64) {
    let read_number = |number_offset: usize, number_size: usize| {
        let mut number_bytes = [0; 8];
        number_bytes[..number_size]
            .copy_from_slice(&program_bytes[number_offset..number_offset + number_size]);
        u64::from_le_bytes(number_bytes)
    };
    let (mut run_size, mut read_size) = (0, 0);
    // e_phnum headers of 56 bytes, from e_phoff.
    for header_index in 0..read_number(56, 2) as usize {
        let header_offset = read_number(32, 8) as usize + 56 * header_index;
        let (segment_type, segment_flags) = (
            read_number(header_offset, 4),
            read_number(header_offset + 4, 4),
        );
        let file_length = read_number(header_offset + 32, 8);
        // PT_LOAD; the flags are 1 to run, 2 to write and 4 to read.
        match (segment_type, segment_flags) {
            (1, 5) => run_size += file_length,
            (1, 4) => read_size += file_length,
            _ => {}
        }
    }
    (run_size, read_size)
}

/// A compiled program with `eval` carries the piece of the runtime that
/// reads and runs code. It maps to run only the code, not the piece's
/// constant data. In CI that is memory too: GitHub's machines read all of
/// what a new program maps to run, just after it starts, and what they
/// read counts as held by the program (dev-docs/08-benchmarks.md, epic 19,
/// story 2). There the program of `script-epic-12-include.php`, which has
/// the code of 100 files too, is the nearest to its limit, 10% of PHP's
/// memory.
#[test]
fn keep_eval_program() {
    let test_folder = create_test_folder("eval-size");
    std::fs::write(
        test_folder.join("eval_sum.php"),
        "<?php\n$sum = rand(1, 10);\neval('$sum = $sum + 2;');\necho $sum > 2 ? 'ok' : 'no';\n",
    )
    .expect("a script");
    let program_path = test_folder.join("eval_sum");
    let compile_output = run_nphp_in(
        &test_folder,
        &[
            "compile",
            "eval_sum.php",
            "-o",
            program_path.to_str().expect("utf-8"),
        ],
    );
    assert_eq!(compile_output.status.code(), Some(0));
    let run_output = Command::new(&program_path)
        .current_dir(&test_folder)
        .output()
        .expect("the program runs");
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), "ok");
    let program_bytes = std::fs::read(&program_path).expect("the program");
    let _ = std::fs::remove_dir_all(&test_folder);
    let (run_size, read_size) = read_map_sizes(&program_bytes);
    println!("{run_size} bytes mapped to run, {read_size} only to read");
    assert!(
        run_size < 1_650 * 1024,
        "the program maps {run_size} bytes to run"
    );
    assert!(
        read_size > 200 * 1024,
        "the constant data of the pieces isn't apart: {read_size} bytes"
    );
}

/// The code of the program of `script-epic-12-include.php`, whose 50 files
/// with written names are compiled into it: in CI all of it is the
/// program's memory ([`keep_eval_program`]), which is 10% of PHP's at most,
/// about 2,478 KiB with some 690 KiB that isn't code.
#[test]
fn keep_include_program() {
    let test_folder = create_test_folder("include-size");
    let program_path = test_folder.join("include_files");
    let compile_output = run_nphp_in(
        &find_comparison_folder(""),
        &[
            "compile",
            "-n",
            "script-epic-12-include.php",
            "-o",
            program_path.to_str().expect("utf-8"),
        ],
    );
    assert_eq!(compile_output.status.code(), Some(0));
    let program_bytes = std::fs::read(&program_path).expect("the program");
    let _ = std::fs::remove_dir_all(&test_folder);
    let (run_size, read_size) = read_map_sizes(&program_bytes);
    println!("{run_size} bytes mapped to run, {read_size} only to read");
    assert!(
        run_size < 1_792 * 1024,
        "the program maps {run_size} bytes to run"
    );
}

/// A compiled loop of random numbers stays a small program that sets aside little
/// memory (epic 12, story 6: at most 25% of PHP's, about 4.2 MB): its
/// file and the memory its ELF headers ask for are checked here, so a
/// change can't quietly make it larger. Story 8's test measures the
/// running program against PHP.
#[test]
fn keep_small_program() {
    let test_folder = create_test_folder("small");
    std::fs::write(test_folder.join("loop_sum.php"), RANDOM_SUM_SCRIPT).expect("a script");
    let program_path = test_folder.join("loop_sum");
    let compile_output = run_nphp_in(
        &test_folder,
        &[
            "compile",
            "loop_sum.php",
            "-o",
            program_path.to_str().expect("utf-8"),
        ],
    );
    assert_eq!(compile_output.status.code(), Some(0));
    let program_bytes = std::fs::read(&program_path).expect("the program");
    let _ = std::fs::remove_dir_all(&test_folder);
    assert!(
        // Most of it is the runtime: PHP's printing of floats and reading
        // of numbers in strings above all. A program's memory holds only
        // the pages it runs.
        // Epic 16, story 2 adds PHP's reports of errors, with their
        // stack traces. Epic 17 adds a string's characters and parts, and
        // faster comparisons (14 KB); improvement 13.2 shorter ways for a
        // whole number against a string of digits or a float (1 KB);
        // improvement 13.4 a short way to print floats, joined strings
        // compared part by part and numbers in strings added at once
        // (4.5 KB). This script runs none of them, so its memory stays
        // at about 160 KB. Improvement 15.2 starts each function that
        // programs use on a 64-byte line, and the first on a page: 5 KB
        // of padding. Improvement 15.3 joins and compares short texts in
        // one pass, beside the longer way for the others (3.5 KB). The
        // end of epic 17 adds short ways for casts, for joins with a
        // number below 10,000 and for the parts of a string (6 KB).
        // Epic 18, story 2 adds arrays: making, reading, changing,
        // casting, comparing and letting go of them (50 KB, of which this
        // script runs none). Improvement 18.1's second round adds the
        // short ways for an array's first element and for a join with a
        // number that takes a new string (4 KB; 220.9 KB in all).
        // Improvement 18.2 counts blocks against the memory limit ahead,
        // out of every place that takes or gives one (3.6 KB less).
        // Improvement 18.2's eighth round adds routines that do in one
        // call what took several: a list filled or added up by a loop, a
        // table's whole-number key opened or removed in place, a key or
        // a string that is a text joined to a number found or compared
        // without making it, one-element tables kept (6.3 KB; 220.5 KB
        // in all). Its ninth round adds the ways with no call for a
        // string's key found where one like it was last found, for a
        // join with a number over the string it replaces and for a
        // table of a few whole-number keys, each beside the longer way
        // it had (2.9 KB; 223.4 KB in all). The rounds after it and
        // epic 18, story 3 bring it to 224.5 KB; the story's changed
        // copy written over the array a variable holds, and its lists
        // of whole numbers compared eight places at a time, add 2.8 KB
        // (227.3 KB in all), of which this script runs none. PHP's rules
        // for when an array is a list, by which `$list[] = ...` takes
        // PHP's key after elements were taken out, add 1.4 KB (228.7 KB
        // in all).
        // Epic 19 adds arguments by name to stack traces (4 KB), and gives
        // the reports one copy of the code that writes their bytes, which
        // takes 9 KB away. Epic 18, story 4 adds `foreach` and the array's
        // own pointer, with the loop over a list of whole numbers run in
        // one call and the pointer's quick way (4.8 KB; 230.2 KB in all),
        // of which this script runs none. Story 5 adds the elements of
        // one array in another and in a call (`...`), and what PHP says
        // of a list taken apart from a value that is no array (5 KB;
        // 235.2 KB in all), of which this script runs none either.
        // Improvement 18.3 adds a heap with four sizes of blocks for
        // each doubling that gives the pages of large blocks back, and
        // a table's own removal of a string key and search past its 32
        // recent places (0.5 KB; 235.7 KB in all), of which this
        // script runs none.
        // Story 6 adds `$GLOBALS` by key and the list of the included
        // files kept for the next call, and epic 19, story 2 the types'
        // messages (8 KB); each way to write a message no longer has a
        // copy of the code that gives it more memory, which takes 12 KB
        // away. With all of these and improvement 18.3 it is 225.9 KB.
        // Epic 19, story 3 adds references (20 KB; 245.9 KB in all):
        // sharing an element, `foreach` by reference and over an array
        // written meanwhile, arguments by reference, and a reference seen
        // through wherever a value of any type is read, compared, copied
        // or let go of. This script runs none of it; the pages it does
        // run hold 16 to 24 KB more.
        // Story 5 adds closures, a tenth kind of value: one more place in
        // the tables by which code goes on for a value's kind (3 KB, which
        // takes the constant data to one more page; 249.9 KB in all). The
        // code itself is 2 KB smaller.
        // Epic 33 puts the rare part of what programs call most in
        // functions of their own, so that the usual part saves no
        // registers, and gives short lists and tables shorter ways: about
        // 2 KB, which takes the code to one more page (253.9 KB in all).
        // This script itself runs in one page more (152 KiB).
        program_bytes.len() < 254 * 1024,
        "the file is {} bytes",
        program_bytes.len()
    );
    let read_number = |byte_offset: usize, byte_count: usize| {
        program_bytes[byte_offset..byte_offset + byte_count]
            .iter()
            .rev()
            .fold(0u64, |number_value, &number_byte| {
                number_value << 8 | u64::from(number_byte)
            })
    };
    let header_offset = read_number(32, 8) as usize;
    let header_count = read_number(56, 2) as usize;
    let header_size = read_number(54, 2) as usize;
    let mut memory_total = 0;
    for header_index in 0..header_count {
        let header_start = header_offset + header_index * header_size;
        // PT_LOAD segments only; p_memsz is at offset 40.
        if read_number(header_start, 4) == 1 {
            memory_total += read_number(header_start + 40, 8);
        }
    }
    assert!(
        // Epic 17, story 2 adds `**` on floats as glibc works it out
        // (`src/float_power.rs`: its code and its 5 KiB of tables, whose
        // pages are read only when `**` works on a float) and the rules
        // of `&`, `|`, `^`, `<<` and `>>`: 10 KiB. Stories 4 and 5 add
        // the code named above, and improvement 13.4 its 4.5 KB.
        // Improvement 15.2 adds the join of a text and a digit written
        // over the string it replaces (448 bytes) and the count that tells
        // when what places found by name is stale (64 bytes), and the
        // padding named above. Improvement 14.4 writes a whole number with
        // no branch on its length (384 bytes), and improvement 16.3 prints
        // a message its handler declined without asking it again (64).
        // Improvement 15.3 adds its one pass for short joins (3.5 KB).
        // The end of epic 17 adds its short ways, named above (6 KB).
        // Epic 18, story 2 adds the code of arrays named above (50 KB):
        // address space, whose pages this script never reads.
        // Improvement 18.2's eighth round adds its routines, named above
        // (6.3 KB), which this script never runs either; its ninth
        // round adds those named above too (2.9 KB; 370.6 KB in all).
        // Epic 18, story 3 adds its code named above (371.6 KB with
        // the rounds before it, then 2.8 KB; 374.4 KB in all): address
        // space again, of pages this script never reads. Epic 18, story
        // 4 adds its code named above (377.4 KB in all), the same way,
        // and so does story 5 (5 KB; 382.4 KB in all). Story 6 adds
        // its code named above and 416 bytes of the program's own
        // state, for the variables found by a name and the list of
        // the included files, and the copies it no longer has take
        // more away (376.6 KB in all). Epic 20, story 6 adds the calls
        // of its functions on numbers; the functions are in a piece of
        // their own, which this program doesn't carry.
        // Improvement 18.3 adds its code named above and, in the fixed
        // memory, the 32 recent places of large tables, the strings of
        // short keys and the last missed key (0.5 KB; 373.1 KB in all).
        // Epic 19, story 3 adds its code named above (393 KB in all),
        // and story 5 the page of its tables (396.4 KB in all). Epic 33
        // adds the page of code named above (401.4 KB in all).
        memory_total < 402 * 1024,
        "the program asks for {memory_total} bytes"
    );
}
