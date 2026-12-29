//! References (`&`), epic 19 (#129), story 3, in both modes. What they give
//! is checked against PHP in `comparison/same_output/reference_variables.php`.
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
        std::env::temp_dir().join(format!("nphp-reference-{}-{test_name}", std::process::id()));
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

/// References beside code that arrives while the script runs, and in it.
/// More of it is checked against PHP in
/// `comparison/same_output/eval_references.php`.
#[test]
fn share_with_arriving_code() {
    for (test_name, script_line, output_text) in [
        (
            "name-eval",
            "$n = 'a'; $c = &$$n; eval('$c = 2;'); echo $a, $b, $c;",
            "222",
        ),
        (
            "global-eval",
            "function f() { $n = 'a'; global $$n; eval('$a = 2;'); } f(); echo $a, $b;",
            "22",
        ),
        ("eval", "eval('$a = 2;'); echo $a, $b;", "22"),
        (
            "eval-function",
            "function f() { $x = 1; $y = &$x; eval('$y = 2; $z = &$x;'); $z++; echo $x, $y; } f();",
            "33",
        ),
        ("path", "$p = 'part.php'; include $p; echo $a, $b;", "33"),
        (
            "eval-unset",
            "eval('unset($b);'); $a = 5; echo $a, isset($b) ? 1 : 0;",
            "50",
        ),
        (
            "eval-walk",
            "$l = [1, 2]; eval('foreach ($l as &$v) { $v *= 2; }'); $v = 9; echo $l[0], $l[1];",
            "29",
        ),
    ] {
        let script_text = format!("<?php $a = 1; $b = &$a; {script_line}\n");
        let run_answer = run_both_modes(
            test_name,
            &[
                ("main.php", &script_text),
                ("part.php", "<?php $b++; $c = &$a; $c++;"),
            ],
        );
        assert_eq!(
            run_answer.output_text, output_text,
            "{test_name}: {run_answer:?}"
        );
        assert_eq!(run_answer.exit_code, Some(0), "{test_name}");
    }
}

/// Values that are no variables, given to a parameter `&$name` of a
/// function other code declared: PHP's errors, when the call runs.
#[test]
fn refuse_values_across_eval() {
    let declaration_text = "function put(&$v, $k = 1) { $v = $k; } function rest(...$plain) {} function all(&...$given) {}";
    for (test_name, call_text, argument_text) in [
        ("number", "put(5);", "put(): Argument #1 ($v)"),
        ("sum", "$x = 1; put($x + 1);", "put(): Argument #1 ($v)"),
        ("name", "put(k: 2, v: 3);", "put(): Argument #1 ($v)"),
        ("found", "$n = 'put'; $n('a');", "put(): Argument #1 ($v)"),
        ("rest", "$x = 1; all($x, 3);", "all(): Argument #2"),
    ] {
        for (way_name, script_text) in [
            (
                "script",
                format!("<?php eval('{declaration_text}'); rest(1); echo 'ran'; {call_text}\n"),
            ),
            (
                "eval",
                format!(
                    "<?php {declaration_text} rest(1); echo 'ran'; eval('{}');\n",
                    call_text.replace('\'', "\\'")
                ),
            ),
        ] {
            let test_name = format!("across-{test_name}-{way_name}");
            let run_answer = run_both_modes(&test_name, &[("main.php", &script_text)]);
            assert_eq!(run_answer.exit_code, Some(255), "{test_name}");
            let error_text = format!(
                "ran\nFatal error: Uncaught Error: {argument_text} could not be passed by reference in "
            );
            assert!(
                run_answer.output_text.starts_with(&error_text),
                "{test_name}: {run_answer:?}"
            );
        }
    }
}

/// Functions with `&` that PHP itself would call with values, and those
/// other code can't be told of.
#[test]
fn refuse_shared_functions_called_by_php() {
    let called_text = "nphp can't call a function that calls another by a name worked out while the script runs, in a script with a parameter by reference (\"&\"), yet in ";
    let count_text = "nphp: not supported: a function of so many parameters with \"&\" beside eval, or a file whose name is worked out in ";
    let many_parameters: Vec<String> = (0..64).map(|number| format!("$p{number}")).collect();
    let many_text = format!(
        "function many(&{}) {{}} eval('');",
        many_parameters.join(", ")
    );
    for (test_name, script_line, refusal_text) in [
        (
            "handler",
            "eval('function f($l, &$m) {}'); set_error_handler('f'); echo $missing;",
            called_text,
        ),
        (
            "handler-in-eval",
            "function f($l, &$m) {} eval('set_error_handler(\"f\"); echo $missing;');",
            called_text,
        ),
        (
            "shutdown",
            "eval('function f(&$x) {}'); register_shutdown_function('f', 1);",
            called_text,
        ),
        (
            "user-call",
            "eval('function f(&$x) {}'); $n = 'call_' . 'user_func'; $n('f', 1);",
            called_text,
        ),
        ("many-parameters", &many_text, count_text),
    ] {
        let script_text = format!("<?php {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "", "{test_name}");
        assert!(
            run_answer.error_text.contains(refusal_text),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// What finds a variable by its name finds the value it shares.
#[test]
fn find_shared_names() {
    for (test_name, script_line, output_text) in [
        ("found-name", "$n = 'a'; $$n = 2; echo $a, $b;", "22"),
        (
            "found-globals",
            "function f() { $GLOBALS['a'] = 2; $GLOBALS['b']++; } f(); echo $a, $b;",
            "33",
        ),
        ("compact", "$l = compact('a'); $b = 5; echo $l['a'];", "1"),
        ("extract", "extract(['a' => 2]); echo $b;", "2"),
        (
            "variables",
            "$l = get_defined_vars(); $b = 5; echo $l['a'], $l['b'];",
            "55",
        ),
    ] {
        let script_text = format!("<?php $a = 1; $b = &$a; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(
            run_answer.output_text, output_text,
            "{test_name}: {run_answer:?}"
        );
        assert_eq!(run_answer.exit_code, Some(0), "{test_name}");
    }
}

/// `&` and `global` with a name worked out while the script runs. More of
/// it is checked against PHP in `comparison/same_output/found_*.php`.
#[test]
fn share_found_names() {
    for (test_name, script_line, output_text) in [
        ("share", "$n = 'a'; $c = &$$n; $c = 5; echo $a, $b;", "55"),
        (
            "share-target",
            "$n = 'c'; $$n = &$b; $c = 5; echo $a, $b;",
            "55",
        ),
        (
            "share-new",
            "$n = 'c'; $d = &$$n; echo $c === null ? 'null' : 'set';",
            "null",
        ),
        (
            "share-element",
            "$n = 'l'; $c = &$$n['k']; $c = 5; echo $l['k'];",
            "5",
        ),
        (
            "share-global",
            "$c = &$GLOBALS['a']; $c = 5; echo $a, $b;",
            "55",
        ),
        (
            "global-name",
            "function f($n) { global $$n; $$n = 7; } f('b'); f('made'); echo $a, $made;",
            "77",
        ),
        (
            "parameter",
            "function f(&$p) { $p++; } $n = 'a'; f($$n); f(${'c'}); echo $b, $c;",
            "21",
        ),
    ] {
        let script_text = format!("<?php $a = 1; $b = &$a; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(
            run_answer.output_text, output_text,
            "{test_name}: {run_answer:?}"
        );
        assert_eq!(run_answer.exit_code, Some(0), "{test_name}");
    }
}

/// `$this` can't be such a name, and a name with no value or of an array
/// warns once for each of the two variables `global` links.
#[test]
fn refuse_special_names() {
    for (test_name, script_line) in [
        ("this-global", "$n = 'this'; global $$n;"),
        ("this-share", "$n = 'this'; $c = &$$n;"),
        ("this-target", "$n = 'this'; $$n = &$c;"),
    ] {
        let script_text = format!("<?php function f() {{ {script_line} echo 'after'; }} f();");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert!(
            run_answer
                .output_text
                .contains("Uncaught Error: Cannot re-assign $this")
                && !run_answer.output_text.contains("after"),
            "{test_name}: {run_answer:?}"
        );
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
    }
    let run_answer = run_both_modes(
        "unset-name",
        &[(
            "main.php",
            "<?php function f() { global $$n; } f(); echo 'end';",
        )],
    );
    let warning_text = "\nWarning: Undefined variable $n in ROOT/main.php on line 1\n";
    assert_eq!(
        run_answer.output_text,
        format!("{warning_text}{warning_text}end")
    );
}

/// Once a call is over, only the array has the reference of the element it
/// was given: a copy of the array has its own value.
#[test]
fn end_shared_elements() {
    for (test_name, call_text) in [
        ("known-call", "bump($list[0]);"),
        ("found-call", "$n = $g; $n($list[0]);"),
        ("named-call", "$n = $g; $n(p: $list[0]);"),
        ("spread-call", "bump(...$list);"),
        ("found-spread", "$n = $g; $n(...$list);"),
    ] {
        let script_text = format!(
            "<?php function bump(&$p) {{ $p++; }}\n\
             function f($g) {{ $list = [1]; {call_text} $copy = $list; $list[0] = 'z'; echo $copy[0]; }}\n\
             f('bump'); f('bump');"
        );
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.output_text, "22", "{test_name}: {run_answer:?}");
    }
}

/// PHP names a global variable read through `$GLOBALS` so, whether the
/// script uses it with `&` or not.
#[test]
fn name_missing_globals() {
    for (test_name, script_line) in [("plain", ""), ("shared", "$b = &$a; unset($a, $b);")] {
        let script_text = format!("<?php {script_line} echo $GLOBALS['a'];");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(
            run_answer.output_text,
            "\nWarning: Undefined global variable $a in ROOT/main.php on line 1\n",
            "{test_name}"
        );
    }
}

/// A function with variables found by name doesn't stop `&` in another
/// scope, and a declared function's `&` works in code from `eval`.
#[test]
fn work_beside_other_scopes() {
    for (test_name, script_text, output_text) in [
        (
            "other-scope",
            "<?php function k() { $n = 'x'; $$n = 4; return $x; } $a = 1; $b = &$a; $b = 2; echo k(), $a;",
            "42",
        ),
        (
            "eval-body",
            "<?php eval('function h() { $a = 1; $b = &$a; $b = 5; return $a; }'); echo h();",
            "5",
        ),
        (
            "recursion",
            "<?php function r($n) { $m = &$n; if ($m > 0) { $m--; return r($n) + $m; } return 0; } echo r(5);",
            "10",
        ),
    ] {
        let run_answer = run_both_modes(test_name, &[("main.php", script_text)]);
        assert_eq!(
            run_answer.output_text, output_text,
            "{test_name}: {run_answer:?}"
        );
        assert_eq!(run_answer.exit_code, Some(0), "{test_name}");
    }
}

/// An error's stack trace shows the values the parameters have now, those
/// used with `&` too.
#[test]
fn show_values_in_traces() {
    let run_answer = run_both_modes(
        "traces",
        &[(
            "main.php",
            "<?php
function f($p, $q) { $r = &$p; $r = [1, 2]; $s = &$q; unset($q); return $p + 1; }
function g($n) { $m = &$n; $m = 1.5; return f($n, 'x'); }
echo g(7);
",
        )],
    );
    assert_eq!(
        run_answer.exit_code,
        Some(FAILURE_EXIT_CODE),
        "{run_answer:?}"
    );
    for shown_text in [
        "Uncaught TypeError: Unsupported operand types: array + int",
        "main.php(3): f(Array, NULL)\n",
        "main.php(4): g(1.5)\n",
    ] {
        assert!(
            run_answer.output_text.contains(shown_text),
            "{run_answer:?}"
        );
    }
}

/// What isn't built yet of parameters by reference is refused before the
/// script runs, not run in another way than PHP does.
#[test]
fn refuse_unbuilt_parameters() {
    for (test_name, script_line) in [
        ("direct-handler", "set_error_handler('f');"),
        ("direct-shutdown", "register_shutdown_function('f', $a);"),
        ("spread-call", "$l = ['f', $a]; call_user_func(...$l);"),
        ("direct-twice", "call_user_func('call_user_func', 'f', $a);"),
    ] {
        let script_text =
            format!("<?php echo 'ran'; function f(&$p) {{ return $p; }}\n$a = 1; {script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "", "{test_name}: {run_answer:?}");
        assert!(
            run_answer.error_text.starts_with("nphp: not supported: ")
                && ["reference", "\"&\""]
                    .iter()
                    .any(|named_part| run_answer.error_text.contains(named_part)),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// A function of PHP's that calls another, found by a name in a variable:
/// what it would call may take a parameter by reference, so it stops there.
#[test]
fn stop_found_callers() {
    for (test_name, script_line) in [
        ("user-call", "$n = 'call_user_func'; $n('f', $a);"),
        (
            "named-value",
            "$n = 'call_user_func'; $n(callback: 'f', p: $a);",
        ),
        ("array-call", "$n = 'Call_User_Func_Array'; $n('f', [$a]);"),
        ("handler", "$n = 'set_error_handler'; $n('f');"),
        (
            "shutdown",
            "$n = 'register_shutdown_function'; $n('f', $a);",
        ),
        (
            "call-twice",
            "$n = '\\call_user_func'; call_user_func($n, 'f', $a);",
        ),
        (
            "spread",
            "$n = 'call_user_func'; $l = ['f', $a]; $n(...$l);",
        ),
        (
            "array-twice",
            "$n = 'call_user_func'; call_user_func_array($n, ['f', $a]);",
        ),
    ] {
        let script_text = format!(
            "<?php function f(&$p) {{ $p = 9; }}\n$a = 1; $c = 'count'; echo $c([1]); {script_line}\n"
        );
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert_eq!(run_answer.output_text, "1", "{test_name}: {run_answer:?}");
        assert!(
            run_answer
                .error_text
                .starts_with("nphp: error: nphp can't call a function that calls another")
                && run_answer.error_text.ends_with(" in main.php on line 2\n"),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// A parameter by reference of the wrong type, and a call with too few
/// values, whose stack traces show the variables' values.
#[test]
fn stop_wrong_arguments() {
    for (test_name, script_lines, shown_items) in [
        (
            "wrong-type",
            "function f(array &$n, $q) {}\n$v = 1; f($v);\n",
            [
                "TypeError: f(): Argument #1 ($n) must be of type array, int given, called in ",
                "main.php(3): f(1)\n",
            ],
        ),
        (
            "too-few",
            "function f(array &$n, int &$k, $q, $z = 1) { return func_num_args(); }\n\
             $v = [1]; $w = '2'; f($v, $w);\n",
            [
                "ArgumentCountError: Too few arguments to function f(), 2 passed in ",
                "main.php(3): f(Array, 2)\n",
            ],
        ),
        (
            "unset-variable",
            "function f(int &$n) {}\nf($none);\n",
            [
                "TypeError: f(): Argument #1 ($n) must be of type int, null given, called in ",
                "main.php(3): f(NULL)\n",
            ],
        ),
    ] {
        let script_text = format!("<?php\n{script_lines}");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        for shown_text in shown_items {
            assert!(
                run_answer.output_text.contains(shown_text),
                "{test_name}: {run_answer:?}"
            );
        }
    }
}

/// A value that is no variable, given to a parameter by reference: it is
/// worked out, then the call stops, before the values after it.
#[test]
fn refuse_plain_values() {
    let function_text =
        "function f(&$first, &$second = 1) { return 1; }\nfunction g() { return 2; }\n";
    for (test_name, call_text, shown_text) in [
        (
            "written-value",
            "f(5, print 'never');",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
        (
            "worked-out-value",
            "f($a = 2);",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
        (
            "second-value",
            "f($a, $a . 'b');",
            "f(): Argument #2 ($second) could not be passed by reference in ",
        ),
        (
            "value-by-name",
            "f(second: 5, first: g());",
            "f(): Argument #2 ($second) could not be passed by reference in ",
        ),
        // PHP works these functions out with no call.
        (
            "own-function",
            "f(count([1]));",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
        (
            "pair-function",
            "f(min(1, 2));",
            "f(): Argument #1 ($first) could not be passed by reference in ",
        ),
    ] {
        let script_text = format!("<?php\n{function_text}{call_text}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert!(
            run_answer
                .output_text
                .starts_with(&format!("\nFatal error: Uncaught Error: {shown_text}"))
                && run_answer.output_text.contains("main.php:4\n"),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// A list read and changed through `&` in turns is not copied by each
/// change: a read kept it, and moving 20,000 values took 320 ms, where PHP
/// takes less than one; 200,000 would take over 30 s.
#[test]
fn change_read_lists_quickly() {
    let started_at = std::time::Instant::now();
    let run_answer = run_both_modes(
        "read-lists",
        &[(
            "main.php",
            "<?php\nfunction move_items(&$some_list, $n) {\n    while ($n > 0 && $some_list[$n - 1] >= 0) { $some_list[$n] = $some_list[$n - 1]; $n--; }\n}\n$item_list = [];\nfor ($i = 0; $i < 200000; $i++) { $item_list[] = $i; }\nmove_items($item_list, 199999);\n$linked_list = &$item_list;\nfor ($i = 0; $i < 199999; $i++) { $linked_list[$i] = $linked_list[$i + 1]; }\necho $item_list[0], ' ', $item_list[199998], ' ', $item_list[199999], \"\\n\";\n",
        )],
    );
    assert_eq!(run_answer.exit_code, Some(0), "{run_answer:?}");
    assert_eq!(run_answer.output_text, "0 199998 199998\n");
    let spent_time = started_at.elapsed();
    assert!(
        spent_time < std::time::Duration::from_secs(20),
        "took {spent_time:?}"
    );
}

/// A parameter linked to itself, or to another one, and a function after
/// one whose parameter is checked (what lets go of that one's value was in
/// the next function's code, too).
#[test]
fn link_given_parameters() {
    let run_answer = run_both_modes(
        "linked-parameters",
        &[(
            "main.php",
            "<?php\nfunction read_number(int &$given) { $copied = $given; }\nfunction give_nothing() { return; }\nfunction link_itself(&$given) { $given = &$given; return $given; }\nfunction link_given(&$first, &$second) { $first = &$second; $first = 9; return $first; }\neval('function read_there(int &$given) { $copied = $given; } function nothing_there() { return; }');\nforeach ([1, 2] as $number) {\n    $other = 5;\n    read_number($number);\n    read_there($number);\n    echo give_nothing($number, 1, 2), nothing_there($number), link_itself($number);\n    echo link_given($number, $other), $number, $other, ' ';\n}\n",
        )],
    );
    assert_eq!(run_answer.output_text, "1919 2929 ", "{run_answer:?}");
}
