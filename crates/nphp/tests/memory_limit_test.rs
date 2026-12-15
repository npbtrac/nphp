//! The memory limit (epic 16, #126, story 5), in both modes: `memory_limit`
//! from `-d` and `ini_set`, PHP's fatal error for a script that passes
//! it (strings that grow, calls without end, code from `eval`), the
//! functions for the end that run after it, the limits PHP refuses, and
//! `memory_get_usage`, `memory_get_peak_usage` and
//! `memory_reset_peak_usage`. Each answer is PHP 8.5.13's own, with the
//! test's folder as `ROOT`; the bytes a script asked for when it passed
//! the limit are nphp's own number (`N` here), as is how deep its calls
//! got. Hostile limits end with PHP's warning, never a crash.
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
    let test_folder = std::env::temp_dir().join(format!(
        "nphp-memory-limit-{}-{test_name}",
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

/// The run's answer, with the test's folder as `ROOT` and nphp's own
/// count of the bytes asked for as `N`.
fn describe_output(script_output: Output, folder_text: &str) -> RunAnswer {
    let hide_numbers = |output_bytes: &[u8]| {
        let output_text = String::from_utf8_lossy(output_bytes).replace(folder_text, "ROOT");
        let mut hidden_text = String::new();
        let mut rest_text = output_text.as_str();
        while let Some(start_offset) = rest_text.find("tried to allocate ") {
            let number_start = start_offset + "tried to allocate ".len();
            hidden_text.push_str(&rest_text[..number_start]);
            hidden_text.push('N');
            rest_text = rest_text[number_start..]
                .trim_start_matches(|text_char: char| text_char.is_ascii_digit());
        }
        hidden_text.push_str(rest_text);
        hidden_text
    };
    RunAnswer {
        exit_code: script_output.status.code(),
        output_text: hide_numbers(&script_output.stdout),
        error_text: hide_numbers(&script_output.stderr),
    }
}

/// Runs `main.php` in interpreter mode and as a compiled program, both
/// with the settings `setting_items` (`-n` first: no ini file), and
/// checks that both give `expected_answer`.
fn check_both_modes(
    test_name: &str,
    (script_text, setting_items): (&str, &[&str]),
    (exit_code, output_text, error_text): (i32, &str, &str),
) {
    let test_folder = create_test_folder(test_name);
    std::fs::write(test_folder.join("main.php"), script_text).expect("test file");
    let folder_text = test_folder.to_string_lossy().into_owned();
    let mut run_items = vec!["-n"];
    run_items.extend_from_slice(setting_items);
    run_items.push("main.php");
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &run_items), &folder_text);
    let mut compile_items = vec!["compile", "-n"];
    compile_items.extend_from_slice(setting_items);
    compile_items.extend_from_slice(&["main.php", "-o", "main"]);
    let compile_output = run_nphp_in(&test_folder, &compile_items);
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
    let expected_answer = RunAnswer {
        exit_code: Some(exit_code),
        output_text: output_text.to_string(),
        error_text: error_text.to_string(),
    };
    assert_eq!(
        interpreter_answer, expected_answer,
        "{test_name}: interpreter mode"
    );
    assert_eq!(program_answer, expected_answer, "{test_name}: compiled");
}

/// A script that passes its limit ends with PHP's error, exit status 255,
/// and its functions for the end run; the trace shows only the call that
/// ran.
#[test]
fn stop_at_the_memory_limit() {
    check_both_modes(
        "doubled-string",
        (
            "<?php\nfunction say_end() { echo \"end runs\\n\"; }\nregister_shutdown_function('say_end');\nini_set('memory_limit', '8M');\n$text = 'x';\nwhile (true) { $text = $text . $text; }\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Allowed memory size of 8388608 bytes exhausted (tried to allocate N bytes) in ROOT/main.php on line 6\nStack trace:\n#0 {main}\nend runs\n",
            "",
        ),
    );
    check_both_modes(
        "endless-calls",
        (
            "<?php\nfunction call_again() {\n    call_again();\n}\nfunction say_end() { echo \"end runs\\n\"; }\nregister_shutdown_function('say_end');\necho 'before';\ncall_again();\n",
            &["-d", "memory_limit=4M"],
        ),
        (
            FAILURE_EXIT_CODE,
            "before\nFatal error: Allowed memory size of 4194304 bytes exhausted (tried to allocate N bytes) in ROOT/main.php on line 3\nStack trace:\n#0 ROOT/main.php(3): call_again()\n#1 {main}\nend runs\n",
            "",
        ),
    );
    // PHP's built-in limit stops calls without end too.
    check_both_modes(
        "endless-calls-built-in",
        (
            "<?php\nfunction call_again() {\n    call_again();\n}\ncall_again();\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate N bytes) in ROOT/main.php on line 3\nStack trace:\n#0 ROOT/main.php(3): call_again()\n#1 {main}\n",
            "",
        ),
    );
    check_both_modes(
        "eval-calls",
        (
            "<?php\nfunction at_end() { $text = 'x'; for ($i = 0; $i < 10; $i++) { $text = $text . $text; } echo \"end runs\\n\"; }\nregister_shutdown_function('at_end');\nini_set('memory_limit', '8M');\neval('function call_again() { call_again(); }');\ncall_again();\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Allowed memory size of 8388608 bytes exhausted (tried to allocate N bytes) in ROOT/main.php(5) : eval()'d code on line 1\nStack trace:\n#0 ROOT/main.php(5) : eval()'d code(1): call_again()\n#1 {main}\nend runs\n",
            "",
        ),
    );
    check_both_modes(
        "eval-strings",
        (
            "<?php\nini_set('memory_limit', '8M');\neval('$text = \"a\"; for ($i = 0; $i < 30; $i++) { $text = $text . $text; }');\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Allowed memory size of 8388608 bytes exhausted (tried to allocate N bytes) in ROOT/main.php(3) : eval()'d code on line 1\nStack trace:\n#0 ROOT/main.php(3): eval()\n#1 {main}\n",
            "",
        ),
    );
    // In a function for the end: the others don't run. An error handler
    // doesn't take PHP's fatal error.
    check_both_modes(
        "in-function-for-the-end",
        (
            "<?php\nfunction grow_text() { $text = 'x'; while (true) { $text = $text . $text; } }\nfunction say_second() { echo \"second runs\\n\"; }\nfunction take_all($level, $message) { echo \"handler\\n\"; return true; }\nset_error_handler('take_all');\nregister_shutdown_function('grow_text');\nregister_shutdown_function('say_second');\nini_set('memory_limit', '4M');\necho \"script ends\\n\";\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "script ends\n\nFatal error: Allowed memory size of 4194304 bytes exhausted (tried to allocate N bytes) in ROOT/main.php on line 2\nStack trace:\n#0 [internal function]: grow_text()\n#1 {main}\n",
            "",
        ),
    );
}

/// A limit below the memory a script holds (at least 2 MiB) is refused
/// with PHP's warning and `false`, and the old one stays; values that
/// are not well written get PHP's warning about them first.
#[test]
fn refuse_limits_below_usage() {
    check_both_modes(
        "ini-set",
        (
            "<?php\nfunction try_limit($v) { $r = ini_set('memory_limit', $v); if ($r == false) { echo \"false\"; } else { echo $r; } echo ' -> ', ini_get('memory_limit'), \"\\n\"; }\ntry_limit('0');\ntry_limit('-5');\ntry_limit('9999999999999G');\ntry_limit('3m');\ntry_limit('');\ntry_limit('abc');\ntry_limit('2097151');\ntry_limit('2097152');\ntry_limit('-1');\ntry_limit('1k');\n",
            &[],
        ),
        (
            0,
            "\nWarning: Failed to set memory limit to 0 bytes (Current memory usage is 2097152 bytes) in ROOT/main.php on line 2\nfalse -> 128M\n\nWarning: Invalid \"memory_limit\" setting. Invalid quantity \"-5\": value is out of range, using overflow result for backwards compatibility in ROOT/main.php on line 2\n\nWarning: Failed to set memory limit to 5 bytes (Current memory usage is 2097152 bytes) in ROOT/main.php on line 2\nfalse -> 128M\n\nWarning: Invalid \"memory_limit\" setting. Invalid quantity \"9999999999999G\": value is out of range, using overflow result for backwards compatibility in ROOT/main.php on line 2\n128M -> 9999999999999G\n9999999999999G -> 3m\n\nWarning: Failed to set memory limit to 0 bytes (Current memory usage is 2097152 bytes) in ROOT/main.php on line 2\nfalse -> 3m\n\nWarning: Invalid \"memory_limit\" setting. Invalid quantity \"abc\": no valid leading digits, interpreting as \"0\" for backwards compatibility in ROOT/main.php on line 2\n\nWarning: Failed to set memory limit to 0 bytes (Current memory usage is 2097152 bytes) in ROOT/main.php on line 2\nfalse -> 3m\n\nWarning: Failed to set memory limit to 2097151 bytes (Current memory usage is 2097152 bytes) in ROOT/main.php on line 2\nfalse -> 3m\n3m -> 2097152\n2097152 -> -1\n\nWarning: Failed to set memory limit to 1024 bytes (Current memory usage is 2097152 bytes) in ROOT/main.php on line 2\nfalse -> -1\n",
            "",
        ),
    );
    // At the start: "in Unknown on line 0", and PHP's built-in limit
    // stays; `get_cfg_var` gives what was set.
    let start_script =
        "<?php\necho ini_get('memory_limit'), ' ', get_cfg_var('memory_limit'), \"\\n\";\n";
    check_both_modes(
        "start-below-usage",
        (start_script, &["-d", "memory_limit=1M"]),
        (
            0,
            "\nWarning: Failed to set memory limit to 1048576 bytes (Current memory usage is 2097152 bytes) in Unknown on line 0\n128M 1M\n",
            "",
        ),
    );
    check_both_modes(
        "start-not-well-written",
        (start_script, &["-d", "memory_limit=12x"]),
        (
            0,
            "\nWarning: Invalid \"memory_limit\" setting. Invalid quantity \"12x\": unknown multiplier \"x\", interpreting as \"12\" for backwards compatibility in Unknown on line 0\n\nWarning: Failed to set memory limit to 12 bytes (Current memory usage is 2097152 bytes) in Unknown on line 0\n128M 12x\n",
            "",
        ),
    );
    check_both_modes(
        "start-logged",
        (
            start_script,
            &["-d", "log_errors=1", "-d", "memory_limit=1M"],
        ),
        (
            0,
            "\nWarning: Failed to set memory limit to 1048576 bytes (Current memory usage is 2097152 bytes) in Unknown on line 0\n128M 1M\n",
            "PHP Warning:  Failed to set memory limit to 1048576 bytes (Current memory usage is 2097152 bytes) in Unknown on line 0\n",
        ),
    );
    check_both_modes(
        "start-no-limit",
        (start_script, &["-d", "memory_limit=-1"]),
        (0, "-1 -1\n", ""),
    );
}

/// `memory_get_usage` and `memory_get_peak_usage` give nphp's own numbers,
/// which a script can compare; with `true`, whole pieces of 2 MiB, as
/// PHP; `memory_reset_peak_usage` gives `null`. Wrong calls end with
/// PHP's errors.
#[test]
fn give_memory_numbers() {
    check_both_modes(
        "numbers",
        (
            "<?php\necho memory_get_usage(true), ' ', memory_get_peak_usage(true), \"\\n\";\nif (memory_get_usage() > 0) { echo \"usage counts\\n\"; }\nif (memory_get_usage(null) <= memory_get_peak_usage()) { echo \"peak holds\\n\"; }\n$text = 'x';\nfor ($i = 0; $i < 23; $i++) { $text = $text . $text; }\nif (memory_get_usage(true) > 4 * 1024 * 1024) { echo \"strings count\\n\"; }\n$text = '';\nif (memory_get_peak_usage(true) > memory_get_usage(true)) { echo \"peak stays\\n\"; }\nvar_null(memory_reset_peak_usage());\nif (memory_get_peak_usage(true) == memory_get_usage(true)) { echo \"peak starts again\\n\"; }\necho memory_get_usage(1, 2);\nfunction var_null($value) { if ($value === null) { echo \"null\\n\"; } }\n",
            &[],
        ),
        (
            FAILURE_EXIT_CODE,
            "2097152 2097152\nusage counts\n\nDeprecated: memory_get_usage(): Passing null to parameter #1 ($real_usage) of type bool is deprecated in ROOT/main.php on line 4\npeak holds\nstrings count\npeak stays\nnull\npeak starts again\n\nFatal error: Uncaught ArgumentCountError: memory_get_usage() expects at most 1 argument, 2 given in ROOT/main.php:12\nStack trace:\n#0 ROOT/main.php(12): memory_get_usage(1, 2)\n#1 {main}\n  thrown in ROOT/main.php on line 12\n",
            "",
        ),
    );
    check_both_modes(
        "reset-with-value",
        ("<?php\nmemory_reset_peak_usage(1);\n", &[]),
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: memory_reset_peak_usage() expects exactly 0 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): memory_reset_peak_usage(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
}
