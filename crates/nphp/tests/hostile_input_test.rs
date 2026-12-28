//! Hostile input to what epics 14 to 16 built (#154), in both modes:
//! every script, piece of code from `eval` and included file ends with
//! PHP's error, nphp's refusal or a result, never with a signal, a panic,
//! a hang or memory that grows without end. The ticket's cases one by
//! one, then scripts made at random from the comparison's own, from a
//! fixed seed.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

const FAILURE_EXIT_CODE: i32 = 255;

/// How long a case may run in one mode: every case stops by itself far
/// sooner (the time limits it sets are a second or two).
const CASE_TIME_LIMIT: Duration = Duration::from_secs(120);

/// How long a script made at random may run: its first line sets a
/// time limit of 2 seconds. A large script that includes itself is read 64
/// times first, 17 seconds in a build without optimization.
const RANDOM_TIME_LIMIT: Duration = Duration::from_secs(90);

/// The cases of the CI run, and the seed of both runs.
const RANDOM_CASE_COUNT: usize = 600;
const RANDOM_SEED: u64 = 154;

fn create_test_folder(test_name: &str) -> PathBuf {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-hostile-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

/// How one mode ended: its exit code (`None` for a signal), its output
/// and its error output; `None` when it ran past its time limit.
type ModeAnswer = Option<(Option<i32>, String, String)>;

fn describe_output(run_output: Option<Output>) -> ModeAnswer {
    run_output.map(|run_output| {
        (
            run_output.status.code(),
            String::from_utf8_lossy(&run_output.stdout).into_owned(),
            String::from_utf8_lossy(&run_output.stderr).into_owned(),
        )
    })
}

/// Runs `main.php` in `test_folder` in interpreter mode, then compiles it
/// and runs the program (or gives what compiling said): both answers.
fn run_both_modes(test_folder: &Path, run_limit: Duration) -> [(&'static str, ModeAnswer); 2] {
    let nphp_binary = env!("CARGO_BIN_EXE_nphp");
    let run_command = |command: &mut Command| {
        let run_output = common::output_before_limit(
            command
                .env_remove("PHPRC")
                .env_remove("PHP_INI_SCAN_DIR")
                .current_dir(test_folder),
            run_limit,
        )
        .expect("nphp starts");
        describe_output(run_output)
    };
    let interpreter_answer = run_command(Command::new(nphp_binary).args(["-n", "main.php"]));
    let compile_answer =
        run_command(Command::new(nphp_binary).args(["compile", "-n", "main.php", "-o", "main"]));
    let program_answer = match &compile_answer {
        Some((Some(0), _, _)) => run_command(&mut Command::new(test_folder.join("main"))),
        _ => compile_answer,
    };
    [
        ("interpreter mode", interpreter_answer),
        ("compiler mode", program_answer),
    ]
}

/// Why a mode's answer is not a proper end: a signal, a panic, a hang,
/// or an exit code other than PHP's (0, or 255 for an error), unless the
/// script may give its own (`may_exit`).
fn find_crash(mode_answer: &ModeAnswer, may_exit: bool) -> Option<String> {
    let Some((exit_code, output_text, error_text)) = mode_answer else {
        return Some(String::from("it ran past its time limit"));
    };
    if exit_code.is_none() {
        return Some(String::from("a signal ended it"));
    }
    if error_text.contains("panicked") || output_text.contains("panicked") {
        return Some(format!("it panicked: {error_text}"));
    }
    if !may_exit && !matches!(exit_code, Some(0 | FAILURE_EXIT_CODE)) {
        return Some(format!("it exited with {exit_code:?}: {error_text}"));
    }
    None
}

/// One of the ticket's cases: its script and other files, the exit code
/// it ends with and a text its output or error output holds, in both
/// modes.
struct HostileCase {
    case_name: &'static str,
    script_text: String,
    other_files: &'static [(&'static str, &'static str)],
    exit_code: i32,
    shown_text: &'static str,
}

fn check_hostile_cases(case_items: Vec<HostileCase>) {
    for hostile_case in case_items {
        let test_folder = create_test_folder(hostile_case.case_name);
        std::fs::write(test_folder.join("main.php"), &hostile_case.script_text).expect("test file");
        for (file_name, file_text) in hostile_case.other_files {
            std::fs::write(test_folder.join(file_name), file_text).expect("test file");
        }
        for (mode_name, mode_answer) in run_both_modes(&test_folder, CASE_TIME_LIMIT) {
            let case_name = hostile_case.case_name;
            if let Some(crash_reason) = find_crash(&mode_answer, false) {
                panic!("{case_name}, {mode_name}: {crash_reason}");
            }
            let (exit_code, output_text, error_text) = mode_answer.expect("an answer");
            assert_eq!(
                exit_code,
                Some(hostile_case.exit_code),
                "{case_name}, {mode_name}: {output_text} {error_text}"
            );
            assert!(
                output_text.contains(hostile_case.shown_text)
                    || error_text.contains(hostile_case.shown_text),
                "{case_name}, {mode_name}: {} {}",
                output_text.chars().take(600).collect::<String>(),
                error_text.chars().take(600).collect::<String>()
            );
        }
        let _ = std::fs::remove_dir_all(&test_folder);
    }
}

fn create_case(
    case_name: &'static str,
    script_text: &str,
    (exit_code, shown_text): (i32, &'static str),
) -> HostileCase {
    HostileCase {
        case_name,
        script_text: script_text.to_string(),
        other_files: &[],
        exit_code,
        shown_text,
    }
}

const MEMORY_TEXT: &str = "Fatal error: Allowed memory size of 134217728 bytes exhausted";
const SMALL_MEMORY_TEXT: &str = "Fatal error: Allowed memory size of 2097152 bytes exhausted";
const TIME_TEXT: &str = "Fatal error: Maximum execution time of 1 second exceeded";
const NESTING_TEXT: &str = "nphp: not supported: nesting deeper than 1000 levels";
const EVAL_DEPTH_TEXT: &str = "nphp: error: eval and include, with calls between their code and the script, nest more than 64 deep";

/// Code for `eval` that is broken, huge, deeply nested or not UTF-8, and
/// names that are huge or empty.
#[test]
fn survive_hostile_code() {
    check_hostile_cases(vec![
        create_case(
            "deep-parentheses-eval",
            "<?php\n$o = ''; $c = '';\nfor ($i = 0; $i < 100000; $i++) { $o = $o . '('; $c = $c . ')'; }\necho eval('return ' . $o . '1' . $c . ';');\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-blocks-eval",
            "<?php\n$o = ''; $c = '';\nfor ($i = 0; $i < 100000; $i++) { $o = $o . 'if (1) { '; $c = $c . ' }'; }\neval($o . 'echo 1;' . $c);\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-parentheses-file",
            &format!("<?php\necho {}1{};\n", "(".repeat(1001), ")".repeat(1001)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "nesting-at-limit",
            &format!("<?php\necho {}1{};\n", "(".repeat(990), ")".repeat(990)),
            (0, "1"),
        ),
        create_case(
            "bytes-before-tag",
            "<?php\n$code = 'echo 1;';\neval(chr(255) . chr(254) . '<?php ' . $code);\n",
            (FAILURE_EXIT_CODE, ""),
        ),
        create_case(
            "million-statements",
            "<?php\n$code = '$a = 1;';\nfor ($i = 0; $i < 20; $i++) { $code = $code . $code; }\neval($code);\necho $a;\n",
            (0, "1"),
        ),
        create_case(
            "huge-name",
            "<?php\n$name = 'x';\nfor ($i = 0; $i < 23; $i++) { $name = $name . $name; }\n$$name = 1;\necho eval('return $' . 'x;');\necho 'end';\n",
            (0, "end"),
        ),
        create_case(
            "empty-name",
            "<?php\n$n = '';\n$$n = 1;\necho $$n, eval('return 1;');\n",
            (0, "11"),
        ),
        create_case(
            "huge-names-everywhere",
            "<?php\n$n = 'K';\nfor ($i = 0; $i < 24; $i++) { $n = $n . $n; }\ndefine($n, 1);\necho constant($n), defined($n), function_exists($n), is_callable($n), \"\\n\";\ntrigger_error($n);\nerror_log('x');\n$n();\n",
            (
                FAILURE_EXIT_CODE,
                "Uncaught Error: Call to undefined function KKKK",
            ),
        ),
        // 0 bytes in a message: a compiled program read the bytes after
        // them as the address of a place (a crash), and PHP cuts a
        // function's name at the first.
        create_case(
            "zero-bytes-in-called-name",
            "<?php\n$f = 'a\0b\0AAAAAAAAAA'; $f();\n",
            (
                FAILURE_EXIT_CODE,
                "Uncaught Error: Call to undefined function a() in ",
            ),
        ),
        create_case(
            "zero-bytes-in-error",
            "<?php\nfunction h() { trigger_error('a\0b\0AAAAAAAAAA', E_USER_ERROR); }\nh();\n",
            (FAILURE_EXIT_CODE, "Fatal error: a\0b\0AAAAAAAAAA in "),
        ),
        // A compiled function that can't start, called from eval: the
        // script went on as if it gave null.
        create_case(
            "eval-calls-with-too-few",
            "<?php\nfunction f($a) { return $a; }\necho 'a'; eval('echo f();'); echo 'b';\n",
            (
                FAILURE_EXIT_CODE,
                "Uncaught ArgumentCountError: Too few arguments to function f(), 0 passed in ",
            ),
        ),
        create_case(
            "many-pieces-of-code",
            "<?php\n$t = 0;\nfor ($i = 0; $i < 1000000; $i++) { $t = $t + eval('return ' . $i . ';'); }\necho $t, ' ', memory_get_peak_usage() < 8000000;\n",
            (0, "499999500000 1"),
        ),
        create_case(
            "many-arguments",
            "<?php\nfunction f() { return func_num_args(); }\n$code = 'return f(1';\nfor ($i = 0; $i < 200000; $i++) { $code = $code . ',1'; }\necho eval($code . ');');\n",
            (0, "200001"),
        ),
        // Epic 17, story 2: `**` groups from the right, and a sign or `~`
        // before a value nests too.
        create_case(
            "deep-power-eval",
            "<?php\n$code = 'return 1';\nfor ($i = 0; $i < 100000; $i++) { $code = $code . ' ** 1'; }\necho eval($code . ';');\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-signs-file",
            &format!("<?php\necho {}1;\n", "~-+".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "long-numbers",
            &format!(
                "<?php\necho 0x{0}, ' ', 0b{1}, ' ', 0{2}, ' ', 0o{2}, ' ', 1{3}, ' ', 0x1{4}, ' ', 0b1{5}, ' ', 01{6};\n",
                "F".repeat(100_000),
                "1".repeat(100_000),
                "7".repeat(100_000),
                "_0".repeat(100_000),
                "_0".repeat(100_000),
                "_0".repeat(100_000),
                "_0".repeat(100_000),
            ),
            (0, "INF INF INF INF INF INF INF INF"),
        ),
        // Epic 17, story 3: giving a value nests too, and a string that
        // grows in place stops at the limits.
        create_case(
            "deep-assignments-eval",
            "<?php\n$code = '';\nfor ($i = 0; $i < 100000; $i++) { $code .= '$a += '; }\necho eval($code . '1;');\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-fills-file",
            &format!("<?php\n{}1;\n", "$a ??= ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "assignments-at-limit",
            &format!("<?php\n$a = 0; {}1; echo $a;\n", "$a += ".repeat(400)),
            (0, "1"),
        ),
        // Epic 17, story 4: choosing and the words nest too.
        create_case(
            "deep-fallbacks-eval",
            "<?php\n$code = 'return ';\nfor ($i = 0; $i < 100000; $i++) { $code .= '$a ?? '; }\necho eval($code . '1;');\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-choices-file",
            &format!("<?php\necho {}1;\n", "1 ? 2 : (".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-choices-inside-file",
            &format!("<?php\necho {}1;\n", "1 ? ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "many-short-choices-file",
            &format!("<?php\necho {}1;\n", "0 ?: ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "many-words-file",
            &format!("<?php\n{}1;\n", "1 and 0 xor 1 or ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "choices-at-limit",
            &format!("<?php\necho {}7;\n", "$a ?? ".repeat(900)),
            (0, "7"),
        ),
        create_case(
            "short-choices-at-limit",
            &format!("<?php\necho {}7;\n", "0 ?: ".repeat(900)),
            (0, "7"),
        ),
        create_case(
            "compare-long-numbers",
            "<?php\n$a = '9'; for ($i = 0; $i < 20; $i++) { $a .= $a; }\n$b = $a . '1';\necho $a <=> $b, ' ', $a <> $b ? 'yes' : 'no', ' ', '0.' . $a <=> '0.' . $b;\n",
            (0, "-1 yes 0"),
        ),
        create_case(
            "growing-string-past-memory-limit",
            "<?php\n$s = '';\nwhile (true) { $s .= 'abcdefghijklmnop'; }\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "growing-string-eval-past-memory-limit",
            "<?php\neval('$s = \"\"; while (true) { $s .= \"abcdefghijklmnop\"; }');\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "doubling-string-by-name",
            "<?php\nini_set('memory_limit', '2M');\n$n = 's'; $s = 'ab';\nwhile (true) { $$n .= $s; }\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "string-bits-past-memory-limit",
            "<?php\nini_set('memory_limit', '2M');\n$s = 'abcdefgh';\nfor ($i = 0; $i < 17; $i++) { $s = $s . $s; }\n$t = ~$s;\n$u = $s | $t;\n$v = $s ^ $u;\n$w = $t & $v;\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
    ]);
}

/// The other statements (epic 17, story 7): nested without end, with a
/// hundred thousand cases, arms, labels and jumps, and loops of `goto`,
/// `continue` and `for (;;)` that only the time limit ends.
#[test]
fn survive_hostile_statements() {
    let many_numbers = 0..100_000;
    check_hostile_cases(vec![
        create_case(
            "deep-blocks",
            &format!(
                "<?php\n{}echo 1;{}\n",
                "{".repeat(100_000),
                "}".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-print",
            &format!("<?php\necho {}1;\n", "print ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "print-at-limit",
            &format!("<?php\necho {}7;\n", "print ".repeat(900)),
            (0, "7111"),
        ),
        create_case(
            "deep-match",
            &format!(
                "<?php\necho {}1{};\n",
                "match (1) { 1 => ".repeat(100_000),
                "}".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "match-at-limit",
            &format!(
                "<?php\necho {}'end'{};\n",
                "match (1) { 1 => ".repeat(450),
                "}".repeat(450)
            ),
            (0, "end"),
        ),
        create_case(
            "deep-switch",
            &format!(
                "<?php\n{}{}\n",
                "switch (1) { case 1: ".repeat(100_000),
                "}".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-do",
            &format!(
                "<?php\n{}echo 'end';{}\n",
                "do ".repeat(900),
                " while (0);".repeat(900)
            ),
            (0, "end"),
        ),
        create_case(
            "deep-if-no-braces",
            &format!("<?php\n{}echo 1;\n", "if (1) ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-switch-eval",
            "<?php\n$code = '';\nfor ($i = 0; $i < 20000; $i++) { $code .= 'switch (1) { default: '; }\neval($code);\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "many-else-ifs",
            &format!(
                "<?php\nif (0): {}else: echo 'end'; endif;\n",
                "elseif (0): ".repeat(100_000)
            ),
            (0, "end"),
        ),
        create_case(
            "many-cases",
            &format!(
                "<?php\n$a = 99999;\nswitch ($a) {{ {} }}\n",
                many_numbers
                    .clone()
                    .map(|case_number| format!(
                        "case {case_number}: echo 'n{case_number}'; break;\n"
                    ))
                    .collect::<String>()
            ),
            (0, "n99999"),
        ),
        create_case(
            "many-arms",
            &format!(
                "<?php\n$a = 99999;\necho match ($a) {{ {} }};\n",
                many_numbers
                    .clone()
                    .map(|case_number| format!("{case_number} => 'n{case_number}',\n"))
                    .collect::<String>()
            ),
            (0, "n99999"),
        ),
        create_case(
            "many-labels",
            &format!(
                "<?php\n{}echo 'end';\n",
                many_numbers
                    .map(|case_number| format!("goto l{case_number}; l{case_number}:\n"))
                    .collect::<String>()
            ),
            (0, "end"),
        ),
        create_case(
            "goto-without-end",
            "<?php\nset_time_limit(1);\nagain: goto again;\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "for-without-end",
            "<?php\nset_time_limit(1);\nfor (;;);\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "do-without-end",
            "<?php\nset_time_limit(1);\n$i = 1;\ndo { if ($i) continue; } while (true);\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "switch-without-end",
            "<?php\nset_time_limit(1);\neval('for (;;) { switch (1) { case 1: continue 2; } }');\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "exit-in-every-shutdown-function",
            "<?php\nfunction s() { register_shutdown_function('s'); exit('end'); }\nregister_shutdown_function('s');\nexit('first ');\n",
            (0, "first end"),
        ),
        create_case(
            "exit-in-deep-calls",
            "<?php\nfunction down($n) { if ($n > 100000) { exit('end'); } down($n + 1); }\ndown(0);\n",
            (0, "end"),
        ),
        create_case(
            "exit-with-long-text",
            "<?php\n$s = 'end';\nfor ($i = 0; $i < 24; $i++) { $s .= $s; }\nexit($s);\n",
            (0, "endend"),
        ),
    ]);
}

/// Casts, `isset`, `empty` and `unset` (epic 17, story 6): nested without
/// end, of thousands of variables, of offsets of offsets, and a value
/// taken away and made again in every turn.
#[test]
fn survive_hostile_checks() {
    check_hostile_cases(vec![
        create_case(
            "deep-casts-file",
            &format!("<?php\necho {}1;\n", "(int) (string) ".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-casts-eval",
            "<?php\n$code = 'return ';\nfor ($i = 0; $i < 100000; $i++) { $code .= '(float)'; }\necho eval($code . '$i;');\n",
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "casts-at-limit",
            &format!(
                "<?php\n$a = '7'; echo {}$a;\n",
                "(int) (string) ".repeat(450)
            ),
            (0, "7"),
        ),
        create_case(
            "deep-empty-file",
            &format!(
                "<?php\necho {}1{};\n",
                "empty(".repeat(100_000),
                ")".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "empty-at-limit",
            &format!(
                "<?php\n$a = 0; echo {}$a{};\n",
                "empty(".repeat(901),
                ")".repeat(901)
            ),
            (0, "1"),
        ),
        create_case(
            "deep-offsets-file",
            &format!("<?php\necho isset($a{});\n", "[0]".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "deep-unset-offsets-file",
            &format!("<?php\nunset($a{});\n", "[0]".repeat(100_000)),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "offsets-at-limit",
            &format!(
                "<?php\n$a = 'a'; $n = null; echo isset($a{0}) ? 1 : 2, $u{0} ?? 3; unset($n{0}); echo 4;\n",
                "[0]".repeat(900)
            ),
            (0, "134"),
        ),
        create_case(
            "many-checked-variables",
            &format!(
                "<?php\n{0} echo isset({1}$v0) ? 1 : 2; unset({1}$v0); echo isset({1}$v0) ? 1 : 2, $v1 ?? 'gone', $v19999 ?? 'gone';\n",
                (0..20_000)
                    .map(|item_number| format!("$v{item_number} = 1;"))
                    .collect::<String>(),
                (0..20_000)
                    .map(|item_number| format!("$v{item_number}, "))
                    .collect::<String>(),
            ),
            (0, "12gonegone"),
        ),
        create_case(
            "many-unset-in-branches",
            &format!(
                "<?php\n$q = 1; {} echo $v0 ?? 'gone', $v1999;\n",
                (0..2_000)
                    .map(|item_number| format!(
                        "$v{item_number} = 5; if ($q) {{ unset($v{}); }} ",
                        item_number / 2
                    ))
                    .collect::<String>(),
            ),
            (0, "gone5"),
        ),
        create_case(
            "text-taken-away-in-loop",
            "<?php\nini_set('memory_limit', '4M');\n$t = 'abcdefgh'; for ($i = 0; $i < 16; $i++) { $t .= $t; }\nfor ($i = 0; $i < 2000; $i++) { $a = $t . $i; $n = 'made' . $i % 3; $$n = $a; unset($a, $$n); eval('$b = $t . 1; unset($b);'); }\necho isset($a, $b, $$n) ? 1 : 2;\n",
            (0, "2"),
        ),
        create_case(
            "cast-past-memory-limit",
            "<?php\nini_set('memory_limit', '2M');\n$s = '1'; while (true) { $s .= (string) $s . (string) (int) $s; }\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "cast-of-long-number",
            "<?php\n$s = '9'; for ($i = 0; $i < 20; $i++) { $s .= $s; }\necho (int) $s, ' ', (float) $s, ' ', (int) ('0.' . $s), ' ', (int) ($s . 'e-1048570'), ' ', isset($s[$s]) ? 1 : 2;\n",
            (0, "0 INF 1 0 2"),
        ),
        create_case(
            "unset-shared-by-handler",
            "<?php\nfunction h($l, $m) { global_free($m); return true; }\nfunction global_free($m) { unset($m); echo isset($m) ? 1 : 2; }\nset_error_handler('h');\nfor ($i = 0; $i < 3; $i++) { echo $u; unset($u); $u = 'x'; unset($u); }\n",
            (0, "222"),
        ),
        // Improvement 16.1: PHP's settings found by halves, on names of
        // every length and byte; a timer kept running when the limit is
        // taken back still stops the script; handlers swapped many times.
        create_case(
            "setting-names-of-every-length",
            "<?php\n$n = 'S'; for ($i = 0; $i < 20; $i++) { $n .= $n; }\necho ini_get($n) === false ? 1 : 2, ini_get('SMTP' . $n) === false ? 1 : 2, ini_get(\"SMTP\\0\") === false ? 1 : 2, ini_get(\"\\0\") === false ? 1 : 2, ini_get(\"\\xff\") === false ? 1 : 2, ini_get('zlib.output_handler' . \"\\0\") === false ? 1 : 2;\n",
            (0, "111111"),
        ),
        create_case(
            "time-limit-taken-back-in-loop",
            "<?php\nfor ($i = 0; $i < 100000; $i++) { set_time_limit(1); ini_restore('max_execution_time'); ini_alter('max_execution_time', '1'); set_time_limit(0); }\nset_time_limit(1);\nwhile (true) { $i++; }\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "handlers-swapped-in-loop",
            "<?php\nfunction h($l, $m) { return true; }\n$n = 'h';\nfor ($i = 0; $i < 100000; $i++) { set_error_handler($n); set_error_handler(get_error_handler()); restore_error_handler(); $n = $n . ''; }\nfor ($i = 0; $i < 100001; $i++) { restore_error_handler(); }\ntrigger_error('end');\necho get_error_handler() === null ? 'none' : 'one';\n",
            (0, "none"),
        ),
    ]);
}

/// Strings in every written form (epic 17, story 5): nested without end,
/// never closed, with thousands of variables, with huge offsets, and a
/// chain of written values that can't be worked out before it runs.
#[test]
fn survive_hostile_strings() {
    let deep_text = |nesting_depth: usize| {
        format!(
            "<?php\n$a = 'x';\necho {}$a{};\n",
            "\"{${".repeat(nesting_depth),
            "}}\"".repeat(nesting_depth)
        )
    };
    let many_variables = format!(
        "<?php\n$a = 'x';\necho \"{}\", 'end';\n",
        "$a-{$a}\\x41".repeat(20_000)
    );
    check_hostile_cases(vec![
        create_case(
            "deep-strings",
            &deep_text(100_000),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "open-strings",
            &format!("<?php\necho {};\n", "\"{$a[".repeat(50_000)),
            (FAILURE_EXIT_CODE, "nphp: "),
        ),
        create_case(
            "open-heredocs",
            &format!("<?php\necho {}", "<<<A\n{$a[".repeat(50_000)),
            (FAILURE_EXIT_CODE, "nphp: "),
        ),
        create_case("many-variables", &many_variables, (0, "x-xAend")),
        create_case(
            "many-undefined-variables",
            &format!("<?php\necho @\"{}\", 'end';\n", "$u".repeat(5_000)),
            (0, "end"),
        ),
        create_case(
            "many-heredoc-lines",
            &format!(
                "<?php\n$a = 1;\necho <<<T\n{}  T, 'end';\n",
                "  a$a\n".repeat(50_000)
            ),
            (0, "a1end"),
        ),
        create_case(
            "broken-escapes-eval",
            "<?php\n$c = 'echo \"';\nfor ($i = 0; $i < 18; $i++) { $c .= $c . '\\\\x\\\\8\\\\u'; }\neval($c);\n",
            (FAILURE_EXIT_CODE, ""),
        ),
        create_case(
            "huge-offset",
            "<?php\n$t = 'a';\n$t[9000000000000000000] = 'b';\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "largest-offset",
            "<?php\n$t = 'a';\n$t[PHP_INT_MAX] = 'b';\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "lowest-offset",
            "<?php\n$t = 'a';\n$t[PHP_INT_MIN] = 'b';\necho $t[PHP_INT_MIN], $t[1e300], $t, 'end';\n",
            (0, "end"),
        ),
        create_case(
            "grow-by-offsets",
            "<?php\nini_set('memory_limit', '2M');\n$t = '';\nfor ($i = 0; $i < 9000000; $i++) { $t[$i] = 'x'; }\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "double-in-string",
            "<?php\n$t = 'x';\nwhile (true) { $t = \"$t$t$t\"; }\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "long-failing-chain",
            &format!("<?php\necho '0x1A' {}, 'end';\n", "-1".repeat(900)),
            (0, "end"),
        ),
    ]);
}

/// Arrays that are huge, deeply nested, made without end or changed while
/// something walks them, and the functions that work on a scope's
/// variables with names and flags that are none.
#[test]
fn survive_hostile_arrays() {
    check_hostile_cases(vec![
        create_case(
            "deep-literal",
            &format!(
                "<?php\n$a = {}{};\n",
                "[".repeat(100_000),
                "]".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "open-literals",
            &format!("<?php\n$a = {}", "['k' => [".repeat(50_000)),
            (FAILURE_EXIT_CODE, "nphp: "),
        ),
        create_case(
            "deep-pattern",
            &format!(
                "<?php\n{}$a{} = [];\n",
                "[".repeat(100_000),
                "]".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "many-elements",
            &format!(
                "<?php\n$a = [{}];\necho count($a), 'end';\n",
                "1,".repeat(200_000)
            ),
            (0, "200000end"),
        ),
        create_case(
            "largest-key",
            "<?php\n$a = [PHP_INT_MAX => 1];\n$a[] = 2;\n",
            (
                FAILURE_EXIT_CODE,
                "Cannot add element to the array as the next element is already occupied",
            ),
        ),
        create_case(
            "lowest-key",
            "<?php\n$a = [PHP_INT_MIN => 1, PHP_INT_MAX - 1 => 2];\n$a[] = 3;\necho count($a), 'end';\n",
            (0, "3end"),
        ),
        create_case(
            "list-without-end",
            "<?php\n$a = [];\nwhile (true) { $a[] = $a; }\n",
            (FAILURE_EXIT_CODE, "Fatal error: "),
        ),
        create_case(
            "table-without-end",
            "<?php\nini_set('memory_limit', '2M');\n$a = [];\n$i = 0;\nwhile (true) { $a[\"k$i\"] = $i++; }\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "spread-without-end",
            "<?php\n$a = [1, 2];\nwhile (true) { $a = [...$a, ...$a]; }\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "deep-without-end",
            "<?php\n$a = [];\nwhile (true) { $a = [$a]; }\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "changed-in-a-walk",
            "<?php\n$a = [1, 2, 3];\nforeach ($a as $k => $v) { unset($a[$k]); $a[] = $v; $a = [$a]; }\necho count($a), 'end';\n",
            (0, "1end"),
        ),
        create_case(
            "extract-over-itself",
            "<?php\n$a = ['a' => ['b' => 1], 'b' => 2, 'this ' => 1, '' => 1, \"\\0\" => 1, 5 => 1];\necho extract($a), extract($a), 'end';\n",
            (0, "21end"),
        ),
        create_case(
            "extract-this",
            "<?php\nfunction f() { extract(['this' => 1]); }\nf();\necho 'end';\n",
            (FAILURE_EXIT_CODE, "Error: Cannot re-assign $this"),
        ),
        create_case(
            "extract-flags",
            "<?php\nextract(['a' => 1], 99);\n",
            (
                FAILURE_EXIT_CODE,
                "extract(): Argument #2 ($flags) must be a valid extract type",
            ),
        ),
        create_case(
            "extract-prefix",
            "<?php\nextract(['a' => 1], EXTR_PREFIX_ALL, '1 2');\n",
            (
                FAILURE_EXIT_CODE,
                "extract(): Argument #3 ($prefix) must be a valid identifier",
            ),
        ),
        create_case(
            "extract-many",
            "<?php\n$a = [];\nfor ($i = 0; $i < 300000; $i++) { $a[\"v$i\"] = $i; }\necho extract($a), 'end';\n",
            (0, "300000end"),
        ),
        create_case(
            "compact-deep",
            "<?php\n$x = 1;\n$a = ['x'];\nfor ($i = 0; $i < 200000; $i++) { $a = [$a]; }\necho count(compact($a)), 'end';\n",
            (0, "1end"),
        ),
        create_case(
            "globals-in-globals",
            "<?php\n$a = 1;\nfor ($i = 0; $i < 5; $i++) { $GLOBALS['a'] = $GLOBALS; }\necho count($a['a']['a']) > 1, 'end';\n",
            (0, "1end"),
        ),
        create_case(
            "globals-without-end",
            "<?php\n$i = 0;\nwhile (true) { $GLOBALS['g' . $i] = 'x'; $i++; }\n",
            (FAILURE_EXIT_CODE, ""),
        ),
        create_case(
            "list-of-itself-by-name",
            "<?php\n$n = 'n';\n$$n = [$n, $GLOBALS['n']];\necho count($n), 'end';\n",
            (0, "2end"),
        ),
    ]);
}

/// The functions that look into an array (epic 21, story 1): ranges past
/// every limit, sums past 64 bits, and a list too large to be kept twice.
#[test]
fn survive_array_functions() {
    check_hostile_cases(vec![
        create_case(
            "range-past-memory-limit",
            "<?php\n$a = range(1, 100000000);\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "float-range-past-memory-limit",
            "<?php\n$a = range(0, 1e8, 0.5);\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "widest-range",
            "<?php\n$a = range(PHP_INT_MIN, PHP_INT_MAX);\n",
            (
                FAILURE_EXIT_CODE,
                "ValueError: The supplied range exceeds the maximum array size",
            ),
        ),
        create_case(
            "widest-steps",
            "<?php\n$n = PHP_INT_MAX;\necho count(range(PHP_INT_MIN, $n, $n)), array_sum(range(PHP_INT_MIN, $n, $n)), count(range($n, $n - 2)), 'end';\n",
            (0, "303end"),
        ),
        create_case(
            "keys-past-memory-limit",
            "<?php\nini_set('memory_limit', '2M');\n$a = range(1, 60000);\n$k = array_keys($a);\n$m = array_keys($a);\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "counts-past-memory-limit",
            "<?php\nini_set('memory_limit', '2M');\n$a = range(60000, 1);\n$c = array_count_values($a);\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "sums-past-64-bits",
            "<?php\n$a = range(1, 40);\n$b = [PHP_INT_MAX, PHP_INT_MAX, PHP_INT_MIN];\necho array_product($a), ' ', array_sum($b), ' ', max($b), ' ', min($b), 'end';\n",
            (
                0,
                "8.159152832479E+47 9.2233720368548E+18 9223372036854775807 -9223372036854775808end",
            ),
        ),
        create_case(
            "array-in-itself-many-times",
            "<?php\n$a = [1];\nfor ($i = 0; $i < 300; $i++) { $a = array_values([$a]); }\necho in_array([2], $a) ? 'in' : 'out', array_sum(array_keys($a)), 'end';\n",
            (0, "out0end"),
        ),
    ]);
}

/// Functions on numbers (epic 20, story 6) with digits without end, sizes
/// past the memory, modes, bases and types there are none of, hundreds of
/// values, and calls inside calls.
#[test]
fn survive_hostile_numbers() {
    let long_digits = "$d = 'f7';\nfor ($i = 0; $i < 20; $i++) { $d .= $d; }\n";
    let many_values = "7, ".repeat(20_000);
    check_hostile_cases(vec![
        create_case(
            "long-hex-digits",
            &format!("<?php\n{long_digits}echo hexdec($d), 'end';\n"),
            (0, "INFend"),
        ),
        create_case(
            "long-wrong-digits",
            &format!("<?php\n{long_digits}echo @bindec($d), 'end';\n"),
            (0, "0end"),
        ),
        create_case(
            "long-digits-to-base",
            &format!("<?php\n{long_digits}echo base_convert($d, 16, 2), 'end';\n"),
            (
                FAILURE_EXIT_CODE,
                "An infinite value cannot be converted to base 2",
            ),
        ),
        create_case(
            "long-number-text",
            "<?php\n$d = '9';\nfor ($i = 0; $i < 20; $i++) { $d .= $d; }\necho abs($d), round($d), max($d, 1) === $d, 'end';\n",
            (0, "INFINF1end"),
        ),
        create_case(
            "largest-bytes",
            "<?php\n$b = random_bytes(PHP_INT_MAX);\n",
            (FAILURE_EXIT_CODE, "Fatal error: "),
        ),
        create_case(
            "bytes-past-limit",
            "<?php\nini_set('memory_limit', '2M');\n$b = random_bytes(3000000);\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "endless-bytes",
            "<?php\nini_set('memory_limit', '2M');\n$b = '';\nwhile (true) { $b .= random_bytes(1000); }\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "no-bytes",
            "<?php\necho random_bytes(0);\n",
            (
                FAILURE_EXIT_CODE,
                "random_bytes(): Argument #1 ($length) must be greater than 0",
            ),
        ),
        create_case(
            "round-places",
            "<?php\necho round(1.5, PHP_INT_MAX), round(1.5, PHP_INT_MIN), round(1e300, -400), round(1e-300, 400), 'end';\n",
            (0, "end"),
        ),
        create_case(
            "wrong-round-mode",
            "<?php\necho round(1.5, 0, PHP_INT_MIN);\n",
            (
                FAILURE_EXIT_CODE,
                "round(): Argument #3 ($mode) must be a valid rounding mode",
            ),
        ),
        create_case(
            "wrong-base",
            "<?php\necho base_convert('1', PHP_INT_MIN, PHP_INT_MAX);\n",
            (
                FAILURE_EXIT_CODE,
                "base_convert(): Argument #2 ($from_base) must be between 2 and 36 (inclusive)",
            ),
        ),
        create_case(
            "lowest-division",
            "<?php\necho intdiv(PHP_INT_MIN, -1);\n",
            (
                FAILURE_EXIT_CODE,
                "Uncaught ArithmeticError: Division of PHP_INT_MIN by -1 is not an integer",
            ),
        ),
        create_case(
            "lowest-numbers",
            "<?php\necho abs(PHP_INT_MIN), decbin(PHP_INT_MIN), fmod(1e308, 4.9e-324), hypot(1e308, 1e308), pow(PHP_INT_MIN, 9), 'end';\n",
            (0, "end"),
        ),
        create_case(
            "widest-seeded-range",
            "<?php\nmt_srand(PHP_INT_MIN);\nfor ($i = 0; $i < 2000; $i++) { $n = mt_rand(PHP_INT_MIN, PHP_INT_MAX) ^ random_int(PHP_INT_MIN, PHP_INT_MAX); }\necho 'end';\n",
            (0, "end"),
        ),
        create_case(
            "many-values",
            &format!("<?php\necho max({many_values}9), min({many_values}3), 'end';\n"),
            (0, "93end"),
        ),
        create_case(
            "deep-number-calls",
            &format!(
                "<?php\necho {}1{};\n",
                "abs(".repeat(100_000),
                ")".repeat(100_000)
            ),
            (FAILURE_EXIT_CODE, NESTING_TEXT),
        ),
        create_case(
            "seeds-in-eval",
            "<?php\nfor ($i = 0; $i < 3000; $i++) { eval('mt_srand($i); $n = mt_rand();'); }\necho 'end';\n",
            (0, "end"),
        ),
    ]);
}

/// Code that calls itself without end: through `eval`, an include, a
/// function (directly, by name, by `call_user_func`) or an error handler
/// that sets itself again.
#[test]
fn stop_endless_calls() {
    check_hostile_cases(vec![
        create_case(
            "eval-calls-itself",
            "<?php\nfunction again() { return eval('return again();'); }\nagain();\n",
            (FAILURE_EXIT_CODE, EVAL_DEPTH_TEXT),
        ),
        HostileCase {
            other_files: &[("me.php", "<?php\ninclude 'me.php';\n")],
            ..create_case(
                "include-itself",
                "<?php\ninclude 'me.php';\n",
                (FAILURE_EXIT_CODE, EVAL_DEPTH_TEXT),
            )
        },
        create_case(
            "function-calls-itself",
            "<?php\nfunction again($n) { return again($n + 1); }\nagain(0);\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "call-by-name-calls-itself",
            "<?php\nfunction again($n) { $f = 'again'; return $f($n + 1); }\nagain(0);\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "call-user-func-calls-itself",
            "<?php\nfunction again($n) { return call_user_func('again', $n + 1); }\nagain(0);\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        // PHP's own error for its C stack, after the same number of calls
        // in both modes (MAX_HANDLER_DEPTH), also with no memory limit.
        create_case(
            "handler-sets-itself",
            "<?php\nfunction h($l, $m) { set_error_handler('h'); trigger_error('again'); return true; }\nset_error_handler('h');\ntrigger_error('first');\necho 'end';\n",
            (
                FAILURE_EXIT_CODE,
                "Fatal error: Uncaught Error: Maximum call stack size of 8339456 bytes (zend.max_allowed_stack_size - zend.reserved_stack_size) reached. Infinite recursion? in ",
            ),
        ),
        create_case(
            "handler-sets-itself-no-limit",
            "<?php\nini_set('memory_limit', '-1');\nfunction h($l, $m) { set_error_handler('h'); trigger_error('again'); return true; }\nset_error_handler('h');\ntrigger_error('first');\n",
            (
                FAILURE_EXIT_CODE,
                "Maximum call stack size of 8339456 bytes",
            ),
        ),
        create_case(
            "handler-under-depth",
            "<?php\nfunction h($l, $m) { if ($m < 9990) { set_error_handler('h'); trigger_error($m + 1); } return true; }\nset_error_handler('h');\ntrigger_error(0);\necho 'end';\n",
            (0, "end"),
        ),
        create_case(
            "handler-errors-inside",
            "<?php\nfunction h($l, $m) { echo $missing; trigger_error('again'); return true; }\nset_error_handler('h');\necho $x;\necho 'end';\n",
            (0, "end"),
        ),
        create_case(
            "eval-inside-handler",
            "<?php\nfunction h($l, $m) { eval('trigger_error(\"in\");'); return true; }\nset_error_handler('h');\ntrigger_error('go');\necho 'end';\n",
            (0, "end"),
        ),
    ]);
}

/// Functions for the end, constants and functions from `eval` without
/// end: the memory limit or nphp's own limit stops them.
#[test]
fn stop_endless_lists() {
    check_hostile_cases(vec![
        create_case(
            "shutdown-sets-itself",
            "<?php\nfunction s() { register_shutdown_function('s'); }\nregister_shutdown_function('s');\necho 'end';\n",
            (FAILURE_EXIT_CODE, MEMORY_TEXT),
        ),
        create_case(
            "many-shutdown-functions",
            "<?php\nfunction s() {}\nfor ($i = 0; $i < 10000000; $i++) { register_shutdown_function('s'); }\necho 'end';\n",
            (
                FAILURE_EXIT_CODE,
                "register_shutdown_function('s')\n#1 {main}",
            ),
        ),
        create_case(
            "shutdown-functions-under-limit",
            "<?php\nfunction s() {}\nfor ($i = 0; $i < 100000; $i++) { register_shutdown_function('s'); }\necho 'end';\n",
            (0, "end"),
        ),
        create_case(
            "many-constants",
            "<?php\nfor ($i = 0; $i < 1100000; $i++) { define('C' . $i, $i); }\necho 'end';\n",
            (
                FAILURE_EXIT_CODE,
                "nphp: error: more than 1048576 constants made by define()",
            ),
        ),
        // Each handler set aside for restore_error_handler counts, as in
        // PHP: the list grew without end, past the limit.
        create_case(
            "handlers-without-end",
            "<?php\nini_set('memory_limit', '4M');\nfor ($i = 0; $i < 30000000; $i++) { set_error_handler(null, 5); }\n",
            (
                FAILURE_EXIT_CODE,
                "Fatal error: Allowed memory size of 4194304 bytes exhausted",
            ),
        ),
        create_case(
            "named-handlers-without-end",
            "<?php\nini_set('memory_limit', '4M');\nfunction h() {}\nfor ($i = 0; $i < 30000000; $i++) { set_error_handler('h'); }\n",
            (FAILURE_EXIT_CODE, "set_error_handler('h')\n#1 {main}"),
        ),
        create_case(
            "handlers-set-and-restored",
            "<?php\nini_set('memory_limit', '4M');\nfunction h() {}\nfor ($i = 0; $i < 1000000; $i++) { set_error_handler('h'); restore_error_handler(); }\necho 'end';\n",
            (0, "end"),
        ),
        create_case(
            "many-functions-from-eval",
            "<?php\nfor ($i = 0; $i < 300000; $i++) { eval('function g' . $i . '() {}'); }\necho 'end';\n",
            (0, "end"),
        ),
    ]);
}

/// The memory limit and the time limit reached inside `eval`, an
/// included file, an error handler and a function for the end; loops
/// whose body has no step of its own.
#[test]
fn stop_at_limits_anywhere() {
    check_hostile_cases(vec![
        create_case(
            "memory-in-eval",
            "<?php\nini_set('memory_limit', '2M');\neval('$s = \"x\"; for ($i = 0; $i < 30; $i++) { $s = $s . $s; }');\necho 'end';\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "memory-in-handler",
            "<?php\nini_set('memory_limit', '2M');\nfunction h($l, $m) { $s = 'x'; for ($i = 0; $i < 30; $i++) { $s = $s . $s; } return true; }\nset_error_handler('h');\ntrigger_error('go');\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        create_case(
            "memory-in-shutdown",
            "<?php\nini_set('memory_limit', '2M');\nfunction s() { $q = 'x'; for ($i = 0; $i < 30; $i++) { $q = $q . $q; } }\nregister_shutdown_function('s');\necho 'end';\n",
            (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
        ),
        HostileCase {
            other_files: &[(
                "grow.php",
                "<?php\n$s = 'x';\nfor ($i = 0; $i < 30; $i++) { $s = $s . $s; }\n",
            )],
            ..create_case(
                "memory-in-include",
                "<?php\nini_set('memory_limit', '2M');\ninclude 'grow.php';\n",
                (FAILURE_EXIT_CODE, SMALL_MEMORY_TEXT),
            )
        },
        create_case(
            "time-in-eval",
            "<?php\nset_time_limit(1);\neval('while (true) {}');\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "time-in-handler",
            "<?php\nset_time_limit(1);\nfunction h($l, $m) { while (true) {} }\nset_error_handler('h');\ntrigger_error('go');\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "time-in-shutdown",
            "<?php\nset_time_limit(1);\nfunction s() { while (true) {} }\nregister_shutdown_function('s');\necho 'end';\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        HostileCase {
            other_files: &[("loop.php", "<?php\nwhile (true) {}\n")],
            ..create_case(
                "time-in-include",
                "<?php\nset_time_limit(1);\ninclude 'loop.php';\n",
                (FAILURE_EXIT_CODE, TIME_TEXT),
            )
        },
        // A loop's test that jumps back to itself, and a body of no step
        // with a line of its own: the interpreter waited for a step that
        // never came.
        create_case(
            "time-empty-loop",
            "<?php\nset_time_limit(1);\n$i = 0; while ($i < 50) {}\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "time-loop-of-copies",
            "<?php\nset_time_limit(1);\n$i = 0;\nwhile ($i < 50) {\n  $j = 1;\n}\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "time-empty-loop-in-function",
            "<?php\nset_time_limit(1);\nfunction f() { $s = 'a'; while ($s) {} }\nf();\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
        create_case(
            "time-empty-loop-in-eval",
            "<?php\nset_time_limit(1);\n$i = 0;\neval('while ($i == 0) {}');\n",
            (FAILURE_EXIT_CODE, TIME_TEXT),
        ),
    ]);
}

/// Each of nphp's limits at its value (the script runs) and one past it
/// (nphp's refusal, or PHP's error), in both modes.
#[test]
fn hold_each_limit_exactly() {
    let nested_script = |paren_count: usize| {
        format!(
            "<?php\necho {}1{};\n",
            "(".repeat(paren_count),
            ")".repeat(paren_count)
        )
    };
    let eval_script = |eval_depth: u32| {
        format!(
            "<?php\nfunction d($n) {{ if ($n > 0) {{ return eval('return d($n - 1);'); }} return 'ok'; }}\necho d({eval_depth});\n"
        )
    };
    let handler_script = |handler_depth: u32| {
        format!(
            "<?php\nfunction h($l, $m) {{ if ($m < {handler_depth}) {{ set_error_handler('h'); trigger_error($m + 1); }} return true; }}\nset_error_handler('h');\ntrigger_error(1);\necho 'end';\n"
        )
    };
    let constant_script = |constant_count: u32| {
        format!(
            "<?php\nfor ($i = 0; $i < {constant_count}; $i++) {{ define('C' . $i, 1); }}\necho 'end';\n"
        )
    };
    let variable_script = |variable_count: u32| {
        format!(
            "<?php\nfor ($i = 0; $i < {variable_count}; $i++) {{ $n = 'v' . $i; $$n = 1; }}\necho 'end';\n"
        )
    };
    // The statement and `echo` are 2 of the 1000 levels.
    let mut case_items = vec![
        HostileCase {
            script_text: nested_script(998),
            ..create_case("nesting-at-limit-exactly", "", (0, "1"))
        },
        HostileCase {
            script_text: nested_script(999),
            ..create_case("nesting-past-limit", "", (FAILURE_EXIT_CODE, NESTING_TEXT))
        },
        HostileCase {
            script_text: eval_script(64),
            ..create_case("eval-depth-at-limit", "", (0, "ok"))
        },
        HostileCase {
            script_text: eval_script(65),
            ..create_case(
                "eval-depth-past-limit",
                "",
                (FAILURE_EXIT_CODE, EVAL_DEPTH_TEXT),
            )
        },
        HostileCase {
            script_text: handler_script(10_000),
            ..create_case("handler-depth-at-limit", "", (0, "end"))
        },
        HostileCase {
            script_text: handler_script(10_001),
            ..create_case(
                "handler-depth-past-limit",
                "",
                (
                    FAILURE_EXIT_CODE,
                    "Maximum call stack size of 8339456 bytes",
                ),
            )
        },
        HostileCase {
            script_text: constant_script(1 << 20),
            ..create_case("constants-at-limit", "", (0, "end"))
        },
        HostileCase {
            script_text: constant_script((1 << 20) + 1),
            ..create_case(
                "constants-past-limit",
                "",
                (
                    FAILURE_EXIT_CODE,
                    "nphp: error: more than 1048576 constants made by define()",
                ),
            )
        },
        HostileCase {
            script_text: variable_script(1 << 20),
            ..create_case("named-variables-at-limit", "", (0, "end"))
        },
        HostileCase {
            script_text: variable_script((1 << 20) + 1),
            ..create_case(
                "named-variables-past-limit",
                "",
                (
                    FAILURE_EXIT_CODE,
                    "nphp: error: more than 1048576 variables made by name in one scope",
                ),
            )
        },
    ];
    // A script of exactly 64 MiB is read; one byte more is refused
    // (include_path_test has an included file past it).
    let script_start = "<?php echo 'read'; /*";
    let script_end = "*/\n";
    let filler_length = (64 << 20) - script_start.len() - script_end.len();
    for (case_name, extra_length, case_answer) in [
        ("file-at-size-limit", 0, (0, "read")),
        (
            "file-past-size-limit",
            1,
            (FAILURE_EXIT_CODE, "the file is larger than 64 MiB"),
        ),
    ] {
        case_items.push(HostileCase {
            script_text: format!(
                "{script_start}{}{script_end}",
                "x".repeat(filler_length + extra_length)
            ),
            ..create_case(case_name, "", case_answer)
        });
    }
    check_hostile_cases(case_items);
}

/// A small random source (SplitMix64): the same seed makes the same
/// scripts on every machine.
struct RandomPicker(u64);

impl RandomPicker {
    fn pick_number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed_number = self.0;
        mixed_number = (mixed_number ^ (mixed_number >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed_number = (mixed_number ^ (mixed_number >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed_number ^ (mixed_number >> 31)
    }

    /// A number from 0 to `bound` - 1 (0 for a bound of 0).
    fn pick_below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.pick_number() % bound as u64) as usize
    }

    fn pick_item<'item, Item>(&mut self, item_list: &'item [Item]) -> &'item Item {
        &item_list[self.pick_below(item_list.len())]
    }
}

/// What a random script is made of: the comparison's scripts (with their
/// long loops shortened) and the files they include.
struct RandomSources {
    script_items: Vec<Vec<u8>>,
    include_items: Vec<(String, Vec<u8>)>,
}

fn read_random_sources() -> RandomSources {
    let comparison_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison");
    let mut script_items = Vec::new();
    let mut include_items = Vec::new();
    for folder_name in ["same_output", "parts-epic-12-include", "."] {
        let mut entry_paths: Vec<PathBuf> = std::fs::read_dir(comparison_folder.join(folder_name))
            .expect("the comparison's scripts")
            .map(|folder_entry| folder_entry.expect("a file").path())
            .filter(|entry_path| entry_path.is_file())
            .collect();
        entry_paths.sort();
        for entry_path in entry_paths {
            let file_name = entry_path
                .file_name()
                .and_then(|file_name| file_name.to_str())
                .unwrap_or_default()
                .to_string();
            let file_bytes = std::fs::read(&entry_path).expect("a script");
            if file_name.ends_with(".inc") || folder_name.starts_with("parts-") {
                include_items.push((file_name, file_bytes));
            } else if file_name.ends_with(".php") && file_name != "time_limit.php" {
                // The time limits a script sets would let it run long.
                script_items.push(shorten_loops(&file_bytes));
            }
        }
    }
    RandomSources {
        script_items,
        include_items,
    }
}

/// The script with its long loops (a million turns and more) made 50
/// turns long.
fn shorten_loops(script_bytes: &[u8]) -> Vec<u8> {
    let mut script_text = String::from_utf8_lossy(script_bytes).into_owned();
    for long_count in ["25000000", "10000000", "1000000", "100000", "99999"] {
        script_text = script_text.replace(long_count, "50");
    }
    script_text.into_bytes()
}

/// The first line of every random script: limits it can't pass.
const RANDOM_HEADER: &str = "<?php set_time_limit(2); ini_set('memory_limit', '64M'); ?>";

/// Pieces a byte of a script is replaced by or joined with.
const RANDOM_TOKENS: &[&str] = &[
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "$",
    "$$",
    "${",
    "eval(",
    "eval('",
    "include ",
    "require_once ",
    "'",
    "\"",
    ";",
    "?>",
    "<?php ",
    "function f(",
    "return ",
    "9223372036854775807",
    "-9223372036854775808",
    "1e308",
    "-1",
    "%",
    "/",
    "**",
    "<<",
    ">>",
    "~",
    "&",
    "|",
    "^",
    "+",
    "+=",
    "-=",
    "**=",
    "<<=",
    ".=",
    "^=",
    "??=",
    "$i .= $i;",
    "$i ??=",
    "++$",
    "0x",
    "0b",
    "0o",
    "0",
    "_",
    "e",
    "PHP_INT_MAX",
    "PHP_INT_MIN",
    "INF",
    "NAN",
    "1e999",
    ".",
    "@",
    "\u{ff}",
    "\0",
    "\\",
    "__FILE__",
    "__DIR__",
    "__LINE__",
    "set_error_handler(",
    "register_shutdown_function(",
    "trigger_error(",
    "define(",
    "constant(",
    "call_user_func(",
    "func_get_arg(",
    "ini_set(",
    "'memory_limit'",
    "$i",
    "++",
    "--",
    "=",
    "==",
    "===",
    "?",
    ":",
    "?:",
    "??",
    "<=>",
    "<>",
    " and ",
    " or ",
    " xor ",
    "$i ? 1 : 2",
    "$u ?? ",
    ",",
    "\n",
    "/*",
    "*/",
    "//",
    "#",
    "&&",
    "||",
    "!",
    "true",
    "null",
    "$x = $x . $x;",
    "eval($c);",
    "$c = 'eval($c);';",
    "if (1) {",
    "else",
    "elseif",
    "break",
    "break 2;",
    "continue",
    "continue 2;",
    "do {",
    "} while ($i);",
    "switch ($i) {",
    "case 1:",
    "case $s:",
    "default:",
    "match ($i) {",
    "=>",
    "default =>",
    "here:",
    "goto here;",
    "for (;;) {",
    "while (1):",
    "if ($i):",
    "endif;",
    "endwhile;",
    "endfor;",
    "endswitch;",
    "print ",
    "exit",
    "die(",
    "const C =",
    "declare(strict_types=1);",
    "__FUNCTION__",
    "<?=",
    "echo ",
    "global ",
    "static ",
    "unset(",
    "isset(",
    "empty(",
    "unset($i);",
    "unset($$n);",
    "(int) ",
    "(float)",
    "(string) ",
    "(bool)",
    "(void) ",
    "( integer )",
    "<<<EOT\n",
    "\nEOT;\n",
];

/// Whole lines put into a script: each a hostile thing nphp understands.
const RANDOM_LINES: &[&str] = &[
    "$q = 'x'; for ($k = 0; $k < 40; $k++) { $q = $q . $q; }",
    "function deep_call($n) { return deep_call($n + 1); } deep_call(0);",
    "function self_handler($a, $b) { set_error_handler('self_handler'); trigger_error('x'); return true; } set_error_handler('self_handler'); trigger_error('y');",
    "function self_shutdown() { register_shutdown_function('self_shutdown'); } register_shutdown_function('self_shutdown');",
    "$c = 'eval($c);'; eval($c);",
    "eval('function twice_made() {} function twice_made() {}');",
    "$n = ''; $$n = 1; echo $$n;",
    "$n = 'v' . 1; $$n = 'a'; $$n = $$n . $$n;",
    "echo 9223372036854775807 + 1, -9223372036854775807 - 2, 7 % -1, 1 / 3, 2 ** 64, 2 ** -1;",
    "echo (-9223372036854775807 - 1) % -1;",
    "echo 1 % 0;",
    "echo 1 << -1;",
    "$s = 'x'; for ($k = 0; $k < 40; ++$k) { $s .= $s; }",
    "$s = 'x'; while (true) { $s .= 'abcdefghijklmnopqrstuvwxyz'; }",
    "$n = 'n'; $$n .= $n; $$n ??= $$n; ++$$n; echo $$n--, $n;",
    "$a = $b = $c ??= $d .= $a += 1; echo $a, $b, $c, $d;",
    "echo $u ?? $$u ?? 1 ? $i ?: 'a' : ($c <=> $i), NAN ?: 1, $i xor $c;",
    "$i = $i ? $i ?? 1 : $i ?: 2; $i <=> $c and $c = $i or $i = $c;",
    "$m = PHP_INT_MIN; echo $m %= -1, --$m, $m **= -1, $m <<= 64, $m /= 0;",
    "echo ~null;",
    "unset($i); echo isset($i, $c) ? (int) $i : (string) $c, empty($i);",
    "if ($i) { unset($s, $c); } echo (int) $s, (float) $c ?? 1; $s = (string) $i;",
    "$n = 'i'; unset($$n, $n); echo isset($$n), $i ?? 'gone';",
    "eval('unset($i, $s); $s = (int) $c;'); echo $i ?? $s;",
    "function drop_value($p) { unset($p); return isset($p) ? $p : func_get_arg(0); } echo drop_value($i);",
    "echo isset($s[$i][0]), empty($s[$c]), $s['x'][1] ?? 2; unset($u[0], $u[$i][1]);",
    "echo (int) NAN, (int) 1e300, (int) '1e1000', (float) '-0', (bool) NAN, (string) -0.0;",
    "echo PHP_INT_MIN ** 3, 2 ** 1e300, (-8) ** (1 / 3), 0 ** -1, -INF ** 0.5, NAN ** 0, 1 ** NAN;",
    "echo PHP_INT_MIN >> 63, PHP_INT_MAX << 1, 1 << 64, -1 >> 64, 7 ^ PHP_INT_MIN, INF | NAN, ~1e300;",
    "$s = 'xy'; for ($k = 0; $k < 20; $k++) { $s = $s . ~$s; } echo ($s | 'a') === 'x';",
    "echo 1 / 0;",
    "trigger_error('e', E_USER_ERROR);",
    "trigger_error('w', 12345);",
    "set_error_handler('missing_function_name');",
    "register_shutdown_function('missing_function_name');",
    "restore_error_handler(); restore_error_handler(); restore_error_handler();",
    "ini_set('memory_limit', '1'); $z = 'ab' . 'cd';",
    "ini_set('memory_limit', '-1'); ini_set('memory_limit', '0'); ini_set('memory_limit', 'abc');",
    "ini_set('display_errors', 'stderr'); error_reporting(0); error_reporting(-1);",
    "define('A' . 1, 1); define('A1', 2); echo constant('A1'), constant('NOPE');",
    "echo func_get_arg(0);",
    "function many_values() { return func_get_arg(5) . func_num_args(); } echo many_values(1);",
    "call_user_func('call_user_func', 'call_user_func', 'trigger_error', 'z');",
    "include 'nofile.php';",
    "include '';",
    "include __FILE__;",
    "eval('include __FILE__;');",
    "echo @$undefined_name, @$$undefined_name;",
    "echo memory_get_usage(1, 2, 3);",
    "echo ini_get(''), ini_get('nope'), get_cfg_var('x');",
    "eval('?>' . '<?php ' . 'echo 1;');",
    "function eval_down($n) { if ($n > 0) { eval('eval_down($n - 1);'); } } eval_down(70);",
    "function user_down($n) { return $n > 0 ? call_user_func('user_down', $n - 1) : 0; } echo user_down(100000);",
    "for ($t = 0; $t < 20000; $t++) { eval('function made_f' . $t . '() {}'); }",
    "for ($t = 0; $t < 2000; $t++) { define('K' . $t, $t); } echo K1999;",
    "while (true) {}",
    "for (;;);",
    "do { if ($i) continue; } while (true);",
    "here: $i++; if ($i < 9) goto here; echo $i;",
    "goto there; unset($s); there: echo $s; goto there;",
    "switch ($i) { case 1: echo 1; case $c: unset($i); continue; default: echo $i; case 'x': break; }",
    "for ($k = 0, $m = 9; $k < $m; $k++, $m--) { switch ($k) { case 2: continue 2; case 3: break 2; } echo $k; }",
    "echo match ($i) { 1, 2 => 'a', 'x' => $c, null => $s };",
    "echo match (true) { $i > 5 => unset_one(), default => print $i } . 'x';",
    "$s = match ($s) { $s => $s . $s, default => 1 }; echo $s;",
    "if ($i): echo 1; elseif ($c): echo 2; else: echo 3; endif;",
    "function leave_now($v) { exit($v); } register_shutdown_function('leave_now', $i);",
    "echo 1, exit('text'), 2;",
    "exit(1.5);",
    "const LATE_ONE = 'a' . 1, LATE_TWO = LATE_ONE . LATE_ONE; echo LATE_TWO;",
    "$f = 'exit'; $f(null);",
    "eval('exit(5 % 0);');",
    "$i = 0; while ($i < 5) {}",
    "echo 1e308 * 10, -1e308 * 10, 0.1 + 0.2, (int) 1e30, (string) 1e30;",
    "echo '1e1000' + 0, '9223372036854775808' + 0, ' 1' + 1, '1 ' + 1, 'x' + 1;",
    "$i = [$i, 'k' => [1, $i]]; $GLOBALS['i'][] = $i; echo count($GLOBALS);",
    "foreach ($i as $k => $v) { $GLOBALS[$k] = $v; unset($GLOBALS['i'], $i[$k]); }",
    "extract($GLOBALS); extract(['i' => 5, '5' => 1], EXTR_PREFIX_ALL, 'v'); echo $v_i;",
    "function take_all($a, ...$b) { extract($b, EXTR_SKIP); return compact('a', ['b', 'c']) + get_defined_vars(); } $i = take_all($i, 1, [2]);",
    "[$i, [, $k]] = [[$i], $i] + [1, 2]; [$i, $k] = [$k, $i];",
    "$n = 'i'; $$n[] = $GLOBALS[$n]; eval('$GLOBALS[\"n\"] = compact(\"i\", \"n\");');",
    "echo count(get_included_files()), count(get_defined_constants(true)), count(get_defined_functions()['user']);",
];

/// Values a number or a string of a line becomes.
const EDGE_VALUES: &[&str] = &[
    "0",
    "-1",
    "1",
    "9223372036854775807",
    "-9223372036854775808",
    "0.0",
    "-0.0",
    "1e308",
    "NAN",
    "INF",
    "''",
    "'0'",
    "'x'",
    "null",
    "true",
    "false",
    "'9223372036854775808'",
    "' 1'",
    "2147483648",
    "4294967296",
    "64",
    "100000",
];

/// The bytes from `start` that make a number, or a string in single
/// quotes; `None` when none starts there.
fn find_value_end(line_bytes: &[u8], value_start: usize) -> Option<usize> {
    let first_byte = *line_bytes.get(value_start)?;
    if first_byte.is_ascii_digit() {
        let digit_count = line_bytes[value_start..]
            .iter()
            .take_while(|line_byte| line_byte.is_ascii_digit() || **line_byte == b'.')
            .count();
        return Some(value_start + digit_count);
    }
    if first_byte == b'\'' {
        let closing_offset = line_bytes[value_start + 1..]
            .iter()
            .position(|line_byte| *line_byte == b'\'' || *line_byte == b'\\')?;
        if line_bytes[value_start + 1 + closing_offset] == b'\'' {
            return Some(value_start + closing_offset + 2);
        }
    }
    None
}

/// A script changed line by line: lines put in, repeated, taken out or
/// swapped, and a number or a string made an edge value. Most stay
/// valid, so they run.
fn change_lines(random_picker: &mut RandomPicker, script_bytes: &[u8]) -> Vec<u8> {
    let mut line_items: Vec<Vec<u8>> = script_bytes
        .split(|byte| *byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    for _ in 0..1 + random_picker.pick_below(5) {
        if line_items.len() < 2 {
            break;
        }
        let line_index = 1 + random_picker.pick_below(line_items.len() - 1);
        match random_picker.pick_below(5) {
            0 => line_items.insert(
                line_index,
                random_picker.pick_item(RANDOM_LINES).as_bytes().to_vec(),
            ),
            1 => {
                let copied_line =
                    line_items[1 + random_picker.pick_below(line_items.len() - 1)].clone();
                line_items.insert(line_index, copied_line);
            }
            2 => {
                line_items.remove(line_index);
            }
            3 => {
                let other_index = 1 + random_picker.pick_below(line_items.len() - 1);
                line_items.swap(line_index, other_index);
            }
            _ => {
                let line_bytes = &line_items[line_index];
                if let Some((value_start, value_end)) =
                    (0..line_bytes.len()).find_map(|value_start| {
                        Some((value_start, find_value_end(line_bytes, value_start)?))
                    })
                {
                    let mut changed_line = line_bytes[..value_start].to_vec();
                    changed_line.extend_from_slice(random_picker.pick_item(EDGE_VALUES).as_bytes());
                    changed_line.extend_from_slice(&line_bytes[value_end..]);
                    line_items[line_index] = changed_line;
                }
            }
        }
    }
    line_items.join(&b'\n')
}

/// A script changed byte by byte: pieces cut, repeated, taken from
/// another script, or tokens put in (some many times). Most don't read,
/// which tests the reader.
fn change_bytes(random_picker: &mut RandomPicker, sources: &RandomSources) -> Vec<u8> {
    let mut script_bytes = random_picker.pick_item(&sources.script_items).clone();
    for _ in 0..1 + random_picker.pick_below(6) {
        let piece_start = random_picker.pick_below(script_bytes.len() + 1);
        let piece_end = (piece_start + random_picker.pick_below(41)).min(script_bytes.len());
        let piece_bytes = script_bytes[piece_start..piece_end].to_vec();
        let put_bytes = match random_picker.pick_below(5) {
            0 => {
                script_bytes.drain(piece_start..piece_end);
                continue;
            }
            1 => piece_bytes.repeat(1 + random_picker.pick_below(3)),
            2 => random_picker.pick_item(RANDOM_TOKENS).as_bytes().to_vec(),
            3 => {
                let other_bytes = random_picker.pick_item(&sources.script_items);
                let other_start = random_picker.pick_below(other_bytes.len() + 1);
                let other_end =
                    (other_start + 1 + random_picker.pick_below(200)).min(other_bytes.len());
                other_bytes[other_start..other_end].to_vec()
            }
            _ => {
                let token_bytes = random_picker.pick_item(RANDOM_TOKENS).as_bytes();
                token_bytes.repeat(2 + random_picker.pick_below(3000))
            }
        };
        script_bytes.splice(piece_start..piece_start, put_bytes);
    }
    script_bytes
}

/// The script of case `case_number` of the run from `seed`.
fn make_random_script(sources: &RandomSources, seed: u64, case_number: usize) -> Vec<u8> {
    let mut random_picker = RandomPicker(
        seed.wrapping_mul(1_000_003)
            .wrapping_add(case_number as u64),
    );
    let body_bytes = if random_picker.pick_below(10) < 6 {
        let script_bytes = random_picker.pick_item(&sources.script_items).clone();
        change_lines(&mut random_picker, &script_bytes)
    } else {
        change_bytes(&mut random_picker, sources)
    };
    let mut script_bytes = RANDOM_HEADER.as_bytes().to_vec();
    script_bytes.extend_from_slice(&body_bytes);
    script_bytes
}

/// Whether a script changes its time limit after the first line (it may
/// then run as long as it likes, in PHP too).
fn changes_time_limit(script_bytes: &[u8]) -> bool {
    let body_text = String::from_utf8_lossy(&script_bytes[RANDOM_HEADER.len()..]);
    body_text.contains("set_time_limit") || body_text.contains("max_execution_time")
}

/// Runs `case_count` random scripts from `seed` in both modes, on every
/// processor: those that crash are kept in a folder and named.
/// Whether a script says `exit` or `die`, which give any exit code.
fn calls_exit(script_bytes: &[u8]) -> bool {
    let lower_bytes = script_bytes.to_ascii_lowercase();
    lower_bytes
        .windows(4)
        .any(|name_bytes| name_bytes == b"exit" || name_bytes.starts_with(b"die"))
}

fn run_random_scripts(seed: u64, case_count: usize) {
    let sources = read_random_sources();
    let thread_count = std::thread::available_parallelism().map_or(4, |count| count.get());
    let next_case = std::sync::atomic::AtomicUsize::new(0);
    let failure_items = std::sync::Mutex::new(Vec::new());
    let kept_folder = create_test_folder(&format!("random-failures-{seed}"));
    std::thread::scope(|thread_scope| {
        for _ in 0..thread_count {
            thread_scope.spawn(|| {
                loop {
                    let case_number =
                        next_case.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if case_number >= case_count {
                        break;
                    }
                    let script_bytes = make_random_script(&sources, seed, case_number);
                    let test_folder = create_test_folder(&format!("random-{seed}-{case_number}"));
                    std::fs::write(test_folder.join("main.php"), &script_bytes).expect("test file");
                    for (file_name, file_bytes) in &sources.include_items {
                        std::fs::write(test_folder.join(file_name), file_bytes).expect("test file");
                    }
                    for (mode_name, mode_answer) in run_both_modes(&test_folder, RANDOM_TIME_LIMIT) {
                        let crash_reason = match find_crash(&mode_answer, calls_exit(&script_bytes)) {
                            Some(_) if mode_answer.is_none() && changes_time_limit(&script_bytes) => None,
                            crash_reason => crash_reason,
                        };
                        if let Some(crash_reason) = crash_reason {
                            let kept_path = kept_folder.join(format!("case-{case_number}.php"));
                            std::fs::write(&kept_path, &script_bytes).expect("kept script");
                            failure_items.lock().expect("the list").push(format!(
                                "case {case_number} of seed {seed}, {mode_name}: {crash_reason} ({})",
                                kept_path.display()
                            ));
                        }
                    }
                    let _ = std::fs::remove_dir_all(&test_folder);
                }
            });
        }
    });
    let failure_items = failure_items.into_inner().expect("the list");
    if failure_items.is_empty() {
        let _ = std::fs::remove_dir_all(&kept_folder);
    }
    assert!(failure_items.is_empty(), "{}", failure_items.join("\n"));
}

/// Scripts made at random, in CI: a few hundred from a fixed seed.
#[test]
fn survive_random_scripts() {
    run_random_scripts(RANDOM_SEED, RANDOM_CASE_COUNT);
}

/// The long run, for a machine of one's own: `NPHP_RANDOM_CASES` scripts
/// (100,000 when not set) from `NPHP_RANDOM_SEED` (the CI run's seed when
/// not set). Run with `--ignored`.
#[test]
#[ignore = "long: run with --ignored, NPHP_RANDOM_CASES and NPHP_RANDOM_SEED"]
fn survive_many_random_scripts() {
    let read_number = |variable_name: &str, default_number: u64| {
        std::env::var(variable_name)
            .ok()
            .and_then(|number_text| number_text.parse().ok())
            .unwrap_or(default_number)
    };
    run_random_scripts(
        read_number("NPHP_RANDOM_SEED", RANDOM_SEED),
        read_number("NPHP_RANDOM_CASES", 100_000) as usize,
    );
}
