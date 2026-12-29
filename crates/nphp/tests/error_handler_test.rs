//! The functions a script sets for a warning and for the end (epic 16,
//! #126, story 3), in both modes: `set_error_handler` with its levels,
//! `restore_error_handler`, `get_error_handler` and
//! `register_shutdown_function`, as PHP 8.5.13 runs them (each answer
//! here is PHP's own, with the test's folder as `ROOT`): what the handler
//! gives, `@`, `E_USER_ERROR`, errors inside handlers and functions for
//! the end, stack traces through them, and handlers code from `eval`
//! declared. Broken and hostile scripts end with PHP's error (or nphp's
//! own limit), never a crash. `comparison/same_output/error_handlers.php`
//! checks the same against PHP itself.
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
        "nphp-error-handler-{}-{test_name}",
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

/// The run's answer, with the test's folder as `ROOT`, also where a stack
/// trace cuts it after 15 bytes (`'ROOT...'`).
fn describe_output(script_output: Output, folder_text: &str) -> RunAnswer {
    let cut_text = format!("'{}...'", &folder_text[..15]);
    let hide_folder = |output_bytes: &[u8]| {
        String::from_utf8_lossy(output_bytes)
            .replace(&cut_text, "'ROOT...'")
            .replace(folder_text, "ROOT")
    };
    RunAnswer {
        exit_code: script_output.status.code(),
        output_text: hide_folder(&script_output.stdout),
        error_text: hide_folder(&script_output.stderr),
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

/// The handler and its levels, what it gives, `@`, `E_USER_ERROR` taken
/// and not, a handler set inside a handler, wrong handlers, errors in
/// handlers and in functions for the end (with their stack traces), and
/// handlers code from `eval` declared.
#[test]
fn handle_as_php_does() {
    check_answers(&[
        (
            "handler-basics",
            &[(
                "main.php",
                "<?php\nfunction count_warning($error_number, $error_text, $error_file, $error_line) {\n    echo 'handler: ', $error_number, ' ', $error_text, ' ', $error_line, \"\\n\";\n    echo error_reporting(), \"\\n\";\n    return $error_number == 2;\n}\nif (set_error_handler('count_warning') === null) {\n    echo \"none\\n\";\n}\necho get_error_handler(), \"\\n\";\necho $missing;\necho @$missing2;\ntrigger_error('n');\ntrigger_error('stop', E_USER_ERROR);\necho \"after user error\\n\";\n",
            )],
            (
                255,
                "none\ncount_warning\nhandler: 2 Undefined variable $missing 11\n30719\nhandler: 2 Undefined variable $missing2 12\n4437\nhandler: 1024 n 13\n30719\n\nNotice: n in ROOT/main.php on line 13\nhandler: 8192 Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead 14\n30719\n\nDeprecated: Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead in ROOT/main.php on line 14\nhandler: 256 stop 14\n30719\n\nFatal error: stop in ROOT/main.php on line 14\nStack trace:\n#0 ROOT/main.php(14): trigger_error('stop', 256)\n#1 {main}\n",
                "",
            ),
        ),
        (
            "handler-levels",
            &[(
                "main.php",
                "<?php\nfunction keep_all($error_number, $error_text) {\n    echo 'kept: ', $error_number, ' ', $error_text, \"\\n\";\n}\nfunction say_end($first_text, $second_text) {\n    echo 'end runs: ', $first_text, ' ', $second_text, \"\\n\";\n    echo $missing_in_end;\n}\nfunction say_later() {\n    echo \"later\\n\";\n    register_shutdown_function('say_last');\n}\nfunction say_last() { echo \"last\\n\"; }\necho register_shutdown_function('say_end', 'a', 'b') === null, \"\\n\";\nregister_shutdown_function('say_later');\necho set_error_handler('keep_all'), \"|\\n\";\necho trigger_error('stop', E_USER_ERROR), \"|\\n\";\necho \"after user error\\n\";\necho set_error_handler('keep_all', E_USER_NOTICE), \"\\n\";\necho $missing3;\ntrigger_error('n2');\necho restore_error_handler(), \"\\n\";\necho get_error_handler(), \"|\\n\";\necho restore_error_handler(), \"\\n\";\necho get_error_handler() === null, \"\\n\";\necho restore_error_handler(), \"\\n\";\necho 1 % 0;\n",
            )],
            (
                255,
                "1\n|\nkept: 8192 Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead\nkept: 256 stop\n1|\nafter user error\nkeep_all\n\nWarning: Undefined variable $missing3 in ROOT/main.php on line 20\nkept: 1024 n2\n1\nkeep_all|\n1\n1\n1\n\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:27\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 27\nend runs: a b\n\nWarning: Undefined variable $missing_in_end in ROOT/main.php on line 7\nlater\nlast\n",
                "",
            ),
        ),
        (
            "handler-fails",
            &[(
                "main.php",
                "<?php\nfunction bad_handler($error_number, $error_text, $error_file, $error_line) {\n    echo \"in handler\\n\";\n    echo $also_missing;\n    return 1 % 0;\n}\nfunction end_one() { echo \"end one\\n\"; echo 1 % 0; }\nfunction end_two() { echo \"end two\\n\"; }\nregister_shutdown_function('end_one');\nregister_shutdown_function('end_two');\nset_error_handler('bad_handler');\nfunction read_it($given_value) { return $given_value . $missing; }\necho read_it('x');\n",
            )],
            (
                255,
                "in handler\n\nWarning: Undefined variable $also_missing in ROOT/main.php on line 4\n\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(12): bad_handler(2, 'Undefined varia...', 'ROOT...', 12)\n#1 ROOT/main.php(13): read_it('x')\n#2 {main}\n  thrown in ROOT/main.php on line 5\nend one\n\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:7\nStack trace:\n#0 [internal function]: end_one()\n#1 {main}\n  thrown in ROOT/main.php on line 7\n",
                "",
            ),
        ),
        (
            "missing-handler",
            &[(
                "main.php",
                "<?php\necho \"a\\n\";\nset_error_handler('no_such_function');\n",
            )],
            (
                255,
                "a\n\nFatal error: Uncaught TypeError: set_error_handler(): Argument #1 ($callback) must be a valid callback or null, function \"no_such_function\" not found or invalid function name in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(3): set_error_handler('no_such_functio...')\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
                "",
            ),
        ),
        (
            "missing-shutdown",
            &[("main.php", "<?php\nregister_shutdown_function(\"nope\");\n")],
            (
                255,
                "\nFatal error: Uncaught TypeError: register_shutdown_function(): Argument #1 ($callback) must be a valid callback, function \"nope\" not found or invalid function name in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): register_shutdown_function('nope')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "handler-values",
            &[(
                "main.php",
                "<?php\nfunction h() { echo \"h\\n\"; }\necho set_error_handler(null) === null, \"\\n\";\necho set_error_handler(\"h\") === null, \"\\n\";\necho set_error_handler(null), \"\\n\";\necho get_error_handler() === null, \"\\n\";\necho $m, \"|\\n\";\necho restore_error_handler(), \"\\n\";\necho $m2, \"|\\n\";\nset_error_handler(\"H\", 0);\necho $m3, \"|\\n\";\necho get_error_handler(), \"\\n\";\nset_error_handler(\"rand\");\necho $m4;\n",
            )],
            (
                255,
                "1\n1\nh\n1\n\nWarning: Undefined variable $m in ROOT/main.php on line 7\n|\n1\nh\n|\n\nWarning: Undefined variable $m3 in ROOT/main.php on line 11\n|\nH\n\nFatal error: Uncaught ArgumentCountError: rand() expects exactly 2 arguments, 4 given in ROOT/main.php:14\nStack trace:\n#0 ROOT/main.php(14): rand(2, 'Undefined varia...', 'ROOT...', 14)\n#1 {main}\n  thrown in ROOT/main.php on line 14\n",
                "",
            ),
        ),
        (
            "wrong-handler-call",
            &[(
                "main.php",
                "<?php\nfunction end_with($given_value) { echo 'end ', $given_value, \"\\n\"; }\nfunction stop_handler($error_number, $error_text, $error_file, $error_line, $extra_value) { echo \"never\\n\"; }\nregister_shutdown_function('end_with');\nregister_shutdown_function('trigger_error', 'from the end');\nset_error_handler('stop_handler');\necho $missing;\n",
            )],
            (
                255,
                "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function stop_handler(), 4 passed in ROOT/main.php on line 7 and exactly 5 expected in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(7): stop_handler(2, 'Undefined varia...', 'ROOT...', 7)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n\nFatal error: Uncaught ArgumentCountError: Too few arguments to function end_with(), 0 passed and exactly 1 expected in ROOT/main.php:2\nStack trace:\n#0 [internal function]: end_with()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "handler-and-eval",
            &[(
                "main.php",
                "<?php\nfunction handle_in_part($error_number, $error_text, $error_file, $error_line) {\n    echo 'part handler: ', $error_text, ' at ', $error_line, \"\\n\";\n    return false;\n}\nfunction warn_inside($given_value) {\n    return $given_value + $missing_value;\n}\nset_error_handler('handle_in_part', E_WARNING);\necho warn_inside(1), \"\\n\";\neval('echo $in_eval, \"eval\\n\";');\necho set_error_handler(5);\n",
            )],
            (
                255,
                "part handler: Undefined variable $missing_value at 7\n\nWarning: Undefined variable $missing_value in ROOT/main.php on line 7\n1\npart handler: Undefined variable $in_eval at 1\n\nWarning: Undefined variable $in_eval in ROOT/main.php(11) : eval()'d code on line 1\neval\n\nFatal error: Uncaught TypeError: set_error_handler(): Argument #1 ($callback) must be a valid callback or null, no array or string given in ROOT/main.php:12\nStack trace:\n#0 ROOT/main.php(12): set_error_handler(5)\n#1 {main}\n  thrown in ROOT/main.php on line 12\n",
                "",
            ),
        ),
        (
            "user-error-declined",
            &[(
                "main.php",
                "<?php\nfunction h($n, $s) { echo 'h ', $n, ' ', $s, \"\\n\"; return false; }\nfunction f() { trigger_error('stop', E_USER_ERROR); echo \"after\\n\"; }\nregister_shutdown_function('h', 0, 'end');\nset_error_handler('h');\nf();\necho \"end\\n\";\n",
            )],
            (
                255,
                "h 8192 Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead\n\nDeprecated: Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead in ROOT/main.php on line 3\nh 256 stop\n\nFatal error: stop in ROOT/main.php on line 3\nStack trace:\n#0 ROOT/main.php(3): trigger_error('stop', 256)\n#1 ROOT/main.php(6): f()\n#2 {main}\nh 0 end\n",
                "",
            ),
        ),
        (
            "user-error-taken",
            &[(
                "main.php",
                "<?php\nfunction take_all($n, $s, $file, $line) { echo 'take ', $n, ' ', $s, ' ', $line, \"\\n\"; return true; }\nfunction f($given) { $x = trigger_error('handled', E_USER_ERROR); echo 'after ', $x, \"\\n\"; return $given + $missing; }\nfunction end_one() { echo \"end one\\n\"; echo 1 % 0; }\nfunction end_two() { echo \"end two\\n\"; }\nregister_shutdown_function('end_one');\nregister_shutdown_function('end_two');\nset_error_handler('take_all');\necho f(2), \"\\n\";\nfunction inner_fail($a, $b, $c, $d) { echo $a % 0; }\nset_error_handler('inner_fail');\nfunction warn_here($value) { return $value . $nothing; }\necho warn_here('v');\n",
            )],
            (
                255,
                "take 8192 Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead 3\ntake 256 handled 3\nafter 1\ntake 2 Undefined variable $missing 3\n2\n\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:10\nStack trace:\n#0 ROOT/main.php(12): inner_fail(2, 'Undefined varia...', 'ROOT...', 12)\n#1 ROOT/main.php(13): warn_here('v')\n#2 {main}\n  thrown in ROOT/main.php on line 10\nend one\n\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:4\nStack trace:\n#0 [internal function]: end_one()\n#1 {main}\n  thrown in ROOT/main.php on line 4\n",
                "",
            ),
        ),
        (
            "handler-of-a-copy",
            &[(
                "main.php",
                "<?php\nfunction inner_fail($n, $s, $f, $l) { return 1 % 0; }\nset_error_handler('inner_fail');\n$kept_value = 5;\n\n$kept_value = $missing;\n",
            )],
            (
                255,
                "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(6): inner_fail(2, 'Undefined varia...', 'ROOT...', 6)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "handler-inside-handler",
            &[(
                "main.php",
                "<?php\nfunction first_handler($n, $s) {\n    echo 'first: ', $s, \"\\n\";\n    echo $inside_first;\n    set_error_handler('second_handler');\n    return true;\n}\nfunction second_handler($n, $s) { echo 'second: ', $s, \"\\n\"; restore_error_handler(); restore_error_handler(); return null; }\nset_error_handler('first_handler');\necho $a1;\necho $a2;\necho $a3;\nif (get_error_handler() === null) { echo \"none\\n\"; } else { echo get_error_handler(), \"\\n\"; }\neval('function from_eval($n, $s) { echo \"eval handler: \", $s, \"\\n\"; }');\nif (call_user_func(\"set_error_handler\", \"from_eval\") === null) { echo \"was none\\n\"; } else { echo \"was set\\n\"; }\necho $a4;\neval('echo $in_eval; set_error_handler(\"first_handler\"); echo get_error_handler(), \"\\n\";');\necho $a5;\nset_error_handler('second_handler', E_NOTICE);\necho $a6;\nset_error_handler('first_handler', 'E_ALL');\n",
            )],
            (
                255,
                "first: Undefined variable $a1\n\nWarning: Undefined variable $inside_first in ROOT/main.php on line 4\nsecond: Undefined variable $a2\n\nWarning: Undefined variable $a3 in ROOT/main.php on line 12\nsecond_handler\nwas set\neval handler: Undefined variable $a4\neval handler: Undefined variable $in_eval\nfirst_handler\nfirst: Undefined variable $a5\n\nWarning: Undefined variable $inside_first in ROOT/main.php on line 4\n\nWarning: Undefined variable $a6 in ROOT/main.php on line 20\n\nFatal error: Uncaught TypeError: set_error_handler(): Argument #2 ($error_levels) must be of type int, string given in ROOT/main.php:21\nStack trace:\n#0 ROOT/main.php(21): set_error_handler('first_handler', 'E_ALL')\n#1 {main}\n  thrown in ROOT/main.php on line 21\n",
                "",
            ),
        ),
        (
            "handler-masks",
            &[(
                "main.php",
                "<?php\nfunction mask_one($n, $s) { echo 'one: ', $s, \"\\n\"; restore_error_handler(); return true; }\nfunction mask_two($n, $s) { echo 'two: ', $s, \"\\n\"; return true; }\nset_error_handler('mask_two', E_USER_NOTICE);\nset_error_handler('mask_one', E_USER_WARNING);\ntrigger_error('w1', E_USER_WARNING);\ntrigger_error('n1', E_USER_NOTICE);\ntrigger_error('w2', E_USER_WARNING);\nrestore_error_handler();\nrestore_error_handler();\nset_error_handler(null);\nrestore_error_handler();\necho get_error_handler(), \"|\\n\";\nset_error_handler('mask_two');\nset_error_handler(null);\ntrigger_error('n2', E_USER_NOTICE);\nrestore_error_handler();\ntrigger_error('n3', E_USER_NOTICE);\n",
            )],
            (
                0,
                "one: w1\ntwo: n1\n\nWarning: w2 in ROOT/main.php on line 8\n|\n\nNotice: n2 in ROOT/main.php on line 16\ntwo: n3\n",
                "",
            ),
        ),
        (
            "eval-handlers",
            &[(
                "main.php",
                "<?php\neval('function eval_handler($n, $s) { echo \"eval handler: \", $s, \"\\n\"; }');\neval('set_error_handler(\"eval_handler\"); echo $from_eval;');\necho $from_script;\neval('register_shutdown_function(\"eval_handler\", 7, \"end from eval\");');\nregister_shutdown_function('eval_handler', 8, 'end from script');\neval('restore_error_handler();');\necho $after_restore;\n",
            )],
            (
                0,
                "eval handler: Undefined variable $from_eval\neval handler: Undefined variable $from_script\n\nWarning: Undefined variable $after_restore in ROOT/main.php on line 8\neval handler: end from eval\neval handler: end from script\n",
                "",
            ),
        ),
    ]);
}

/// Broken and hostile uses: 20,000 handlers and functions for the end,
/// a chain of 10,000 functions for the end that each set the next,
/// `E_USER_ERROR` inside a handler, levels of every type, wrong counts
/// of values, and nphp's own functions as functions for the end.
#[test]
fn survive_hostile_handlers() {
    check_answers(&[
        (
            "many-handlers",
            &[(
                "main.php",
                "<?php\nfunction count_it($first_value) { return true; }\n$loop_index = 0;\nwhile ($loop_index < 20000) {\n    set_error_handler('count_it');\n    register_shutdown_function('count_it', $loop_index);\n    $loop_index++;\n}\nwhile ($loop_index > 0) {\n    restore_error_handler();\n    $loop_index--;\n}\necho restore_error_handler(), restore_error_handler(), \"\\n\";\nif (get_error_handler() === null) {\n    echo \"none\\n\";\n}\necho $missing_value;\n",
            )],
            (
                0,
                "11\nnone\n\nWarning: Undefined variable $missing_value in ROOT/main.php on line 17\n",
                "",
            ),
        ),
        (
            "end-chain",
            &[(
                "main.php",
                "<?php\nfunction chain_end($left_count) {\n    if ($left_count > 0) {\n        register_shutdown_function('chain_end', $left_count - 1);\n    } else {\n        echo \"chain done\\n\";\n        echo $missing_at_end;\n    }\n}\nregister_shutdown_function('chain_end', 10000);\necho \"script done\\n\";\n",
            )],
            (
                0,
                "script done\nchain done\n\nWarning: Undefined variable $missing_at_end in ROOT/main.php on line 7\n",
                "",
            ),
        ),
        (
            "stop-inside-handler",
            &[(
                "main.php",
                "<?php\nfunction stop_inside($level_value, $message_text, $file_text, $line_number) {\n    echo 'inside: ', $message_text, \"\\n\";\n    trigger_error('from the handler', E_USER_ERROR);\n}\nfunction warn_now($given_value) { return $given_value . $missing_value; }\nset_error_handler('stop_inside');\necho warn_now('a');\n",
            )],
            (
                255,
                "inside: Undefined variable $missing_value\n\nDeprecated: Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an exception or call exit with a string message instead in ROOT/main.php on line 4\n\nFatal error: from the handler in ROOT/main.php on line 4\nStack trace:\n#0 ROOT/main.php(4): trigger_error('from the handle...', 256)\n#1 ROOT/main.php(6): stop_inside(2, 'Undefined varia...', 'ROOT...', 6)\n#2 ROOT/main.php(8): warn_now('a')\n#3 {main}\n",
                "",
            ),
        ),
        (
            "odd-masks",
            &[(
                "main.php",
                "<?php\nfunction show_level($level_value, $message_text) { echo 'got ', $level_value, \"\\n\"; return true; }\nset_error_handler('show_level', 1.5);\ntrigger_error('a');\nset_error_handler('show_level', '1024');\ntrigger_error('b');\nset_error_handler('show_level', true);\ntrigger_error('c');\nset_error_handler('show_level', 1099511628800);\ntrigger_error('d');\nset_error_handler('show_level', -1);\ntrigger_error('e');\nset_error_handler('show_level', E_ALL, 3);\n",
            )],
            (
                255,
                "\nDeprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 3\n\nNotice: a in ROOT/main.php on line 4\ngot 1024\n\nNotice: c in ROOT/main.php on line 8\ngot 1024\ngot 1024\n\nFatal error: Uncaught ArgumentCountError: set_error_handler() expects at most 2 arguments, 3 given in ROOT/main.php:13\nStack trace:\n#0 ROOT/main.php(13): set_error_handler('show_level', 30719, 3)\n#1 {main}\n  thrown in ROOT/main.php on line 13\n",
                "",
            ),
        ),
        (
            "wrong-get-count",
            &[("main.php", "<?php\necho get_error_handler(1);\n")],
            (
                255,
                "\nFatal error: Uncaught ArgumentCountError: get_error_handler() expects exactly 0 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_error_handler(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "wrong-register-count",
            &[("main.php", "<?php\nregister_shutdown_function();\n")],
            (
                255,
                "\nFatal error: Uncaught ArgumentCountError: register_shutdown_function() expects at least 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): register_shutdown_function()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
                "",
            ),
        ),
        (
            "end-values",
            &[(
                "main.php",
                "<?php\nfunction end_with_values($first_value, $second_value) {\n    echo 'end: ', $first_value, ' ', $second_value, \"\\n\";\n}\n$changed_value = 'before';\nregister_shutdown_function('end_with_values', $changed_value, 2.5);\n$changed_value = 'after';\nregister_shutdown_function('END_WITH_VALUES', null, true);\nregister_shutdown_function('\\end_with_values', 'x', 'y', 'extra');\nregister_shutdown_function('trigger_error', 'a notice at the end');\nregister_shutdown_function('error_reporting', 0);\nregister_shutdown_function('trigger_error', 'a quiet notice');\necho \"script done\\n\";\n",
            )],
            (
                0,
                "script done\nend: before 2.5\nend:  1\nend: x y\n\nNotice: a notice at the end in Unknown on line 0\n",
                "",
            ),
        ),
    ]);
}

/// A handler's name of 1 MiB that names no function: PHP's error, with
/// the whole name in its message and 15 bytes of it in the trace.
#[test]
fn refuse_huge_names() {
    let run_answer = run_both_modes(
        "huge-name",
        &[(
            "main.php",
            "<?php\n$long_name = 'm';\nfor ($step_index = 0; $step_index < 20; $step_index++) {\n    $long_name = $long_name . $long_name;\n}\nset_error_handler($long_name);\n",
        )],
    );
    let long_name = "m".repeat(1 << 20);
    assert_eq!(
        run_answer,
        RunAnswer {
            exit_code: Some(255),
            output_text: format!(
                "\nFatal error: Uncaught TypeError: set_error_handler(): Argument #1 ($callback) must be a valid callback or null, function \"{long_name}\" not found or invalid function name in ROOT/main.php:6\nStack trace:\n#0 ROOT/main.php(6): set_error_handler('mmmmmmmmmmmmmmm...')\n#1 {{main}}\n  thrown in ROOT/main.php on line 6\n"
            ),
            error_text: String::new(),
        }
    );
}

/// A handler code from `eval` declared, called for a warning of a
/// function for the end: each runs in an interpreter of its own, which
/// finds the handler by its name (a regression: the number the script's
/// interpreter kept panicked there).
#[test]
fn call_eval_handlers_at_the_end() {
    check_answers(&[(
        "eval-handler-at-end",
        &[(
            "main.php",
            "<?php\neval('function eval_handler($level_value, $message_text) { echo \"eval handler: \", $message_text, \"\\n\"; }');\nfunction warn_at_end($given_text) {\n    echo $given_text, \"\\n\";\n    echo $missing_at_end;\n}\nset_error_handler('eval_handler');\necho $missing_now;\nregister_shutdown_function('warn_at_end', 'at the end');\neval('register_shutdown_function(\"warn_at_end\", \"from eval\");');\necho \"script done\\n\";\n",
        )],
        (
            0,
            "eval handler: Undefined variable $missing_now\nscript done\nat the end\neval handler: Undefined variable $missing_at_end\nfrom eval\neval handler: Undefined variable $missing_at_end\n",
            "",
        ),
    )]);
}

/// A handler that calls itself without end runs out of memory, as in
/// PHP, in both modes.
#[test]
fn stop_endless_handlers() {
    check_answers(&[(
        "endless-handler",
        &[(
            "main.php",
            "<?php\nfunction deep_handler($level_value, $message_text) { return deep_handler($level_value, $message_text); }\nset_error_handler('deep_handler');\necho $missing_value;\n",
        )],
        (
            255,
            "\nFatal error: Allowed memory size of 134217728 bytes exhausted (tried to allocate 80 bytes) in ROOT/main.php on line 2\nStack trace:\n#0 ROOT/main.php(2): deep_handler(2, 'Undefined varia...')\n#1 {main}\n",
            "",
        ),
    )]);
}

/// Many functions for the end, and many `eval`s that call a function by
/// its name, take about as long as PHP takes: each used to build a table
/// of PHP's 700 function names first (33 s for 200,000 functions for the
/// end in interpreter mode, where PHP takes 0.03 s).
#[test]
fn run_many_calls_by_name_quickly() {
    let started_at = std::time::Instant::now();
    check_answers(&[(
        "many-calls-by-name",
        &[(
            "main.php",
            "<?php\nfunction count_one() { return 1; }\nfunction end_one() { }\n$turn = 0;\n$total = 0;\nwhile ($turn < 100000) {\n    register_shutdown_function('end_one');\n    if ($turn % 5 == 0) { $total = $total + eval('return count_one();'); }\n    $turn++;\n}\necho $total, \"\\n\";\n",
        )],
        (0, "20000\n", ""),
    )]);
    let spent_time = started_at.elapsed();
    assert!(
        spent_time < std::time::Duration::from_secs(20),
        "took {spent_time:?}"
    );
}

/// An array written in the script goes to its variable whole, at the end:
/// a handler of a warning one of its elements gives, or a function for
/// the end after an error half way, sees the array the variable held.
/// `comparison/same_output/warned_arrays.php` checks more of these
/// against PHP itself.
#[test]
fn show_old_array_while_new_one_is_made() {
    check_answers(&[
        (
            "old-array-unset-value",
            &[(
                "main.php",
                "<?php\nset_error_handler(function ($level_value, $message_text) { global $kept_array; echo 'E', count($kept_array), ' '; return true; });\n$kept_array = [];\nfor ($turn = 0; $turn < 3; $turn++) { $kept_array = [$turn, $never_set, 1]; echo count($kept_array), ' '; }\nfor ($turn = 0; $turn < 2; $turn++) { $kept_array = ['one' => $turn, 'two' => $never_set]; echo count($kept_array), ' '; }\n",
            )],
            (0, "E0 3 E3 3 E3 3 E3 2 E2 2 ", ""),
        ),
        (
            "old-array-float-key",
            &[(
                "main.php",
                "<?php\nset_error_handler(function ($level_value, $message_text) { global $kept_array; echo 'E', count($kept_array), ' '; return true; });\n$kept_array = [];\nfor ($turn = 0; $turn < 3; $turn++) { $kept_array = ['one' => $turn, 1.5 => $turn]; echo count($kept_array), ' '; }\nfor ($turn = 0; $turn < 2; $turn++) { $kept_array = ['one' => $turn, null => $turn, 'two' => 1]; echo count($kept_array), ' '; }\n",
            )],
            (0, "E0 2 E2 2 E2 2 E2 3 E3 3 ", ""),
        ),
        (
            "old-array-last-number-key",
            &[(
                "main.php",
                "<?php\nregister_shutdown_function(function () { echo $GLOBALS['kept_array']['one']; });\n$last_key = PHP_INT_MAX - 2;\nfor ($turn = 0; $turn < 3; $turn++) { $last_key++; $kept_array = ['one' => $turn, $last_key => 2, 3]; echo count($kept_array), ' '; }\n",
            )],
            (
                255,
                "3 \nFatal error: Uncaught Error: Cannot add element to the array as the next element is already occupied in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n0",
                "",
            ),
        ),
        (
            "old-array-last-text-key",
            &[(
                "main.php",
                "<?php\nregister_shutdown_function(function () { echo $GLOBALS['kept_array']['one']; });\nfor ($turn = 5; $turn < 8; $turn++) { $last_key = '922337203685477580' . $turn; $kept_array = ['one' => $turn, $last_key => 2, 3]; echo count($kept_array), ' '; }\n",
            )],
            (
                255,
                "3 3 \nFatal error: Uncaught Error: Cannot add element to the array as the next element is already occupied in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n6",
                "",
            ),
        ),
        (
            "old-array-last-written-key",
            &[(
                "main.php",
                "<?php\nregister_shutdown_function(function () { echo $GLOBALS['kept_array']['one']; });\n$kept_array = ['one' => 'old', 'two' => 1, 'three' => 2];\n$made_key = 'two';\n$kept_array = ['one' => 'new', $made_key => 1, 9223372036854775807 => 2, 3];\n",
            )],
            (
                255,
                "\nFatal error: Uncaught Error: Cannot add element to the array as the next element is already occupied in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\nold",
                "",
            ),
        ),
    ]);
}
