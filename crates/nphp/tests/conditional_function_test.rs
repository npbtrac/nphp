//! Functions that are declared only in some runs (epic 19, #129, story
//! 6), in both modes: inside `if`, loops, `switch` and other functions,
//! in files included only in some runs and in code from `eval`: where a
//! script stops as PHP 8.5.13 stops, with file and line, what nphp
//! refuses, compiled programs that move, and hostile scripts. What PHP
//! prints for a script that uses them all is checked in
//! `comparison/same_output/conditional_functions.php`, and, with default
//! values and arguments given by name, in `conditional_defaults.php`, and
//! in loops of calls in `chosen_functions.php`.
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
        "nphp-conditional-function-{}-{test_name}",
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

/// A call before the line of the declaration ran is PHP's error at the
/// call, which names the function as the call writes it, and works out no
/// values; the last PHP answer of each kind of call.
#[test]
fn stop_calls_before_declaration() {
    check_answer(
        "direct-call",
        &[(
            "main.php",
            "<?php\necho 'a';\nfunction show($v) { echo 'shown'; return $v; }\nif (rand(1, 1) == 2) { function add_one($n) { return $n + 1; } }\necho Add_One(show(1));\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "a\nFatal error: Uncaught Error: Call to undefined function Add_One() in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "call-above",
        &[(
            "main.php",
            "<?php\nfunction run_it() {\n    return add_one(1);\n}\nif (true) { echo run_it(); function add_one($n) { return $n + 1; } }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function add_one() in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(5): run_it()\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "variable-call",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) { function add_one($n) { return $n + 1; } }\n$f = 'ADD_one';\necho $f(1);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function ADD_one() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "user-call",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) { function add_one($n) { return $n + 1; } }\necho call_user_func('ADD_one', 1);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught TypeError: call_user_func(): Argument #1 ($callback) must be a valid callback, function \"ADD_one\" not found or invalid function name in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "several-bodies",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) { function add_one($n) { return $n + 1; } }\nelseif (rand(1, 1) == 3) { function Add_One($n) { return $n + 2; } }\necho 'x';\necho add_ONE(1);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Uncaught Error: Call to undefined function add_ONE() in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "eval-call",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) { function add_one($n) { return $n + 1; } }\neval('echo \"in\";\n echo add_one(1);');\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "in\nFatal error: Uncaught Error: Call to undefined function add_one() in ROOT/main.php(3) : eval()'d code:2\nStack trace:\n#0 ROOT/main.php(3): eval()\n#1 {main}\n  thrown in ROOT/main.php(3) : eval()'d code on line 2\n",
            "",
        ),
    );
    check_answer(
        "included-call",
        &[
            (
                "main.php",
                "<?php\nif (rand(1, 1) == 2) { include 'part.php'; }\necho 'x';\necho add_one(1);\n",
            ),
            (
                "part.php",
                "<?php\nfunction add_one($n) { return $n + 1; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Uncaught Error: Call to undefined function add_one() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "inner-call",
        &[(
            "main.php",
            "<?php\nfunction make_it() { function add_one($n) { return $n + 1; } }\nif (rand(1, 1) == 2) { make_it(); }\necho add_one(1);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function add_one() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "too-few-values",
        &[(
            "main.php",
            "<?php\nif (true) {\n    function add_two($a, $b) { return $a + $b; }\n}\necho add_two(1);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function add_two(), 1 passed in ROOT/main.php on line 5 and exactly 2 expected in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(5): add_two(1)\n#1 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
}

/// A declaration that runs for a name that is taken stops the script,
/// with where the first is, at the line of the word `function`.
#[test]
fn stop_taken_names() {
    check_answer(
        "outer-twice",
        &[(
            "main.php",
            "<?php\nfunction outer($n) {\n    echo $n;\n    function inner() {}\n}\nouter(1);\nouter(2);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "12\nFatal error: Cannot redeclare function inner() (previously declared in ROOT/main.php:4) in ROOT/main.php on line 4\nStack trace:\n#0 ROOT/main.php(7): outer(2)\n#1 {main}\n",
            "",
        ),
    );
    check_answer(
        "loop-twice",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 3; $i++) {\n    echo $i;\n    function\n        again() {}\n}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "01\nFatal error: Cannot redeclare function again() (previously declared in ROOT/main.php:4) in ROOT/main.php on line 4\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "two-bodies",
        &[(
            "main.php",
            "<?php\nif (true) { function twice() {} }\necho 'x';\nif (true) { function TWICE() {} }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Cannot redeclare function TWICE() (previously declared in ROOT/main.php:2) in ROOT/main.php on line 4\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "top-level-below",
        &[(
            "main.php",
            "<?php\necho 'x';\nif (true) { function twice() {} }\nfunction twice() {}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Cannot redeclare function twice() (previously declared in ROOT/main.php:4) in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "own-name",
        &[(
            "main.php",
            "<?php\nfunction outer() { function outer() {} }\necho 'x';\nouter();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Cannot redeclare function outer() (previously declared in ROOT/main.php:2) in ROOT/main.php on line 2\nStack trace:\n#0 ROOT/main.php(4): outer()\n#1 {main}\n",
            "",
        ),
    );
    check_answer(
        "php-name",
        &[(
            "main.php",
            "<?php\necho 'x';\nif (true) { function StrLen($text) { return 1; } }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Cannot redeclare function StrLen() in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "eval-first",
        &[(
            "main.php",
            "<?php\neval('\nif (true) { function twice() {} }');\nif (true) { function Twice() {} }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Cannot redeclare function Twice() (previously declared in ROOT/main.php(2) : eval()'d code:2) in ROOT/main.php on line 4\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "eval-second",
        &[(
            "main.php",
            "<?php\nif (true) { function twice() {} }\nfunction run_it() {\n    eval('if (true) { function twice() {} }');\n}\nrun_it();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Cannot redeclare function twice() (previously declared in ROOT/main.php:2) in ROOT/main.php(4) : eval()'d code on line 1\nStack trace:\n#0 ROOT/main.php(4): eval()\n#1 ROOT/main.php(6): run_it()\n#2 {main}\n",
            "",
        ),
    );
    check_answer(
        "files-first",
        &[
            (
                "main.php",
                "<?php\ninclude 'one.php';\necho name_it();\nfunction load_it() { include 'two.php'; }\nload_it();\n",
            ),
            ("one.php", "<?php\nfunction name_it() { return 'one'; }\n"),
            (
                "two.php",
                "<?php\necho 'never';\n\nfunction name_it() { return 'two'; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "one\nFatal error: Cannot redeclare function name_it() (previously declared in ROOT/one.php:2) in ROOT/two.php on line 4\nStack trace:\n#0 ROOT/main.php(5): load_it()\n#1 {main}\n",
            "",
        ),
    );
    check_answer(
        "worked-out-file",
        &[
            (
                "main.php",
                "<?php\nif (true) { function name_it() { return 'main'; } }\n$f = __DIR__ . '/two.php';\necho 'x';\ninclude $f;\n",
            ),
            (
                "two.php",
                "<?php\necho 'never';\nfunction name_it() { return 'two'; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Cannot redeclare function name_it() (previously declared in ROOT/main.php:2) in ROOT/two.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "included-conditional",
        &[
            (
                "main.php",
                "<?php\nfunction name_it() { return 'main'; }\ninclude 'two.php';\n",
            ),
            (
                "two.php",
                "<?php\necho 'part';\nfunction run_it() {\n    if (true) { function name_it() { return 'two'; } }\n}\nrun_it();\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "part\nFatal error: Cannot redeclare function name_it() (previously declared in ROOT/main.php:2) in ROOT/two.php on line 4\nStack trace:\n#0 ROOT/two.php(6): run_it()\n#1 ROOT/main.php(3): include('/tmp/nphp-condi...')\n#2 {main}\n",
            "",
        ),
    );
    check_answer(
        "included-php-name",
        &[
            ("main.php", "<?php\necho 'x';\ninclude 'two.php';\n"),
            (
                "two.php",
                "<?php\necho 'never';\nfunction strlen($text) { return 1; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "x\nFatal error: Cannot redeclare function strlen() in ROOT/two.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
}

/// What nphp keeps for later still finds such functions: a function for
/// the script's end of an included file (which nphp once lost), and an
/// error in a function of a file with a worked-out name, which once
/// ended nphp.
#[test]
fn find_functions_later() {
    check_answer(
        "end-function",
        &[
            (
                "main.php",
                "<?php\ninclude 'part.php';\nregister_shutdown_function('show_end', 5);\necho 'main ';\n",
            ),
            (
                "part.php",
                "<?php\nfunction show_end($n) { echo 'end ', $n; }\n",
            ),
        ],
        (0, "main end 5", ""),
    );
    check_answer(
        "worked-out-error",
        &[
            (
                "main.php",
                "<?php\n$one = 1; $two = 2;\n$f = 'part.php';\ninclude $f;\n",
            ),
            (
                "part.php",
                "<?php\nif (true) {\n    function fail_it() { echo 'in'; missing_one(); }\n}\nfail_it();\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "in\nFatal error: Uncaught Error: Call to undefined function missing_one() in ROOT/part.php:3\nStack trace:\n#0 ROOT/part.php(5): fail_it()\n#1 ROOT/main.php(4): include('/tmp/nphp-condi...')\n#2 {main}\n  thrown in ROOT/part.php on line 3\n",
            "",
        ),
    );
}

/// What nphp refuses, or PHP refuses to compile, though the line never
/// runs. A name of PHP's stays PHP's: a script that asks is told it
/// exists, so its own version isn't declared, and a call to one nphp
/// can't run yet is refused before the start.
#[test]
fn refuse_before_running() {
    let list_note = "(only rand() and the functions the script declares are)";
    check_answer(
        "own-version",
        &[(
            "main.php",
            "<?php\nif (!function_exists('serialize')) { function serialize($text) { return $text; } }\necho 'x', serialize('abc');\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "",
            &format!(
                "nphp: not supported: the function \"serialize()\" {list_note} in main.php on line 3\n"
            ),
        ),
    );
    check_answer(
        "own-version-uncalled",
        &[(
            "main.php",
            "<?php\nif (!function_exists('serialize')) { function serialize($text) { return $text; } }\necho function_exists('serialize') ? 'y' : 'n';\n$f = 'serialize';\necho $f('abc');\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "y",
            "nphp: error: the function serialize() is not supported by nphp yet in main.php on line 5\n",
        ),
    );
    check_answer(
        "no-braces",
        &[(
            "main.php",
            "<?php\necho 'x';\nif (true) function add_one() {}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: syntax error: unexpected \"add_one\", expecting \"(\" in main.php on line 3\n",
        ),
    );
    check_answer(
        "own-assert",
        &[(
            "main.php",
            "<?php\necho 'x';\nif (false) { function assert($a) {} }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Defining a custom assert() function is not allowed, as the function has special semantics in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "own-autoload",
        &[(
            "main.php",
            "<?php\nfunction a() { function __autoload($a) {} }\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: __autoload() is no longer supported, use spl_autoload_register() instead in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "class-inside",
        &[("main.php", "<?php\nif (true) { class A {} }\n")],
        (
            FAILURE_EXIT_CODE,
            "",
            "nphp: not supported: the keyword \"class\" in main.php on line 2\n",
        ),
    );
}

/// A compiled program holds the bodies of all branches: it runs in
/// another folder with no PHP file next to it, and its messages name
/// the folder it is in.
#[test]
fn run_moved_program() {
    let test_folder = create_test_folder("moved-from");
    let moved_folder = create_test_folder("moved-to");
    for (file_name, file_text) in [
        (
            "main.php",
            "<?php\nif (rand(1, 1)) { include 'one.php'; } else { include 'two.php'; }\nif (true) { function show_name() { return name_it(); } }\necho show_name();\ninclude 'two.php';\n",
        ),
        (
            "one.php",
            "<?php\nif (true) { function name_it() { return 'one'; } }\n",
        ),
        (
            "two.php",
            "<?php\n\nif (true) { function name_it() { return 'two'; } }\n",
        ),
    ] {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let moved_path = moved_folder.join("main");
    // Not copied: Linux runs no file that is open for writing, and a program
    // another test starts meanwhile has the copy open for a moment.
    std::fs::rename(test_folder.join("main"), &moved_path).expect("moved program");
    let _ = std::fs::remove_dir_all(&test_folder);
    let program_answer = hide_test_folder(
        describe_output(
            Command::new(&moved_path)
                .current_dir("/")
                .output_within_limit()
                .expect("the program runs"),
        ),
        &moved_folder.to_string_lossy(),
    );
    let _ = std::fs::remove_dir_all(&moved_folder);
    assert_eq!(program_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert_eq!(program_answer.error_text, "");
    assert!(
        program_answer.output_text.starts_with(
            "one\nFatal error: Cannot redeclare function name_it() (previously declared in ROOT/one.php:2) in ROOT/two.php on line 3\n"
        ),
        "{program_answer:?}"
    );
}

/// Thousands of declarations of one name, thousands of names, functions
/// in functions as deep as nphp reads and deeper, and one that declares
/// itself again in a deep recursion: each ends as PHP does, or is
/// refused.
#[test]
fn survive_hostile_declarations() {
    const DECLARATION_COUNT: usize = 3000;
    let one_name: String = (0..DECLARATION_COUNT)
        .map(|body_number| {
            format!(
                "if ($k == {body_number}) {{ function one($a) {{ return $a + {body_number}; }} }}\n"
            )
        })
        .collect();
    check_answer(
        "one-name",
        &[(
            "main.php",
            &format!("<?php\n$k = rand(2900, 2900);\n{one_name}echo one(1);\n$k = 7;\n{one_name}"),
        )],
        (
            FAILURE_EXIT_CODE,
            "2901\nFatal error: Cannot redeclare function one() (previously declared in ROOT/main.php:2903) in ROOT/main.php on line 3012\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    let many_names: String = (0..DECLARATION_COUNT)
        .map(|name_number| {
            format!("if ($k) {{ function f{name_number}() {{ return {name_number}; }} }}\n")
        })
        .collect();
    check_answer(
        "many-names",
        &[(
            "main.php",
            &format!(
                "<?php\n$k = rand(1, 1);\n{many_names}$n = 'F2999';\necho f0(), f1500(), $n();\n"
            ),
        )],
        (0, "015002999", ""),
    );
    let write_nested = |nesting_depth: usize| {
        let opened_text: String = (0..nesting_depth)
            .map(|level_number| format!("function d{level_number}() {{ "))
            .collect();
        format!(
            "<?php\n{opened_text}{}\nd0(); d1();\necho function_exists('d2') ? 'y' : 'n', function_exists('d3') ? 'y' : 'n';\n",
            "}".repeat(nesting_depth)
        )
    };
    check_answer("nested", &[("main.php", &write_nested(200))], (0, "yn", ""));
    let deep_answer = run_both_modes("nested-deep", &[("main.php", &write_nested(50_000))]);
    assert_eq!(deep_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert_eq!(
        deep_answer.error_text,
        "nphp: not supported: nesting deeper than 1000 levels in main.php on line 2\n"
    );
    check_answer(
        "eval-declarations",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 2000; $i++) {\n    eval(\"if (true) { function e$i() { return $i; } }\");\n}\necho e0(), e1999(), function_exists('e2000') ? 'y' : 'n';\n",
        )],
        (0, "01999n", ""),
    );
}

/// The names nphp takes as PHP's own (`php_function_names.txt`) are
/// those of `php -n` 8.5.13's command line.
#[test]
#[ignore = "needs PHP 8.5; run with --ignored"]
fn list_php_names() {
    let php_binary = std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string());
    let php_output = Command::new(php_binary)
        .args([
            "-n",
            "-r",
            "$n = get_defined_functions()['internal']; sort($n, SORT_STRING); echo implode(\"\\n\", $n), \"\\n\";",
        ])
        .output_within_limit()
        .expect("PHP runs");
    assert_eq!(
        String::from_utf8_lossy(&php_output.stdout),
        include_str!("../src/php_function_names.txt")
    );
}

/// A call with names before the declaration ran, in the script, an
/// included file or `eval`, stops before its values, as any other does.
#[test]
fn stop_early_named_calls() {
    check_answer(
        "named-early-direct",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\necho 'a';\necho pick_one(width: show(1), name: show(2));\nif (rand(1, 1)) {\n    function pick_one($name, $width = 2) { return $name . $width; }\n}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "a\nFatal error: Uncaught Error: Call to undefined function pick_one() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "named-early-contested",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\necho 'a';\necho Pick_One(width: show(1), name: show(2));\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "a\nFatal error: Uncaught Error: Call to undefined function Pick_One() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "named-early-by-name",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\n$f = 'pick_one';\necho $f(width: show(1), name: show(2));\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function pick_one() in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "named-file-early",
        &[
            (
                "main.php",
                "<?php\nif (rand(1, 1) == 2) { include 'part_1.php'; }\necho take_part(tall: 3);\ninclude 'part_2.php';\n",
            ),
            (
                "part_1.php",
                "<?php\nfunction take_part($wide = 1, $tall = 2) { return $wide . $tall; }\n",
            ),
            (
                "part_2.php",
                "<?php\nfunction take_part($tall = 1, $deep = 2) { return $tall . $deep; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function take_part() in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "named-eval-early",
        &[(
            "main.php",
            "<?php\neval('if (rand(1, 1) == 2) { function take_part($tall = 1) { return $tall; } } echo take_part(tall: 5);');\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function take_part() in ROOT/main.php(2) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(2): eval()\n#1 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 1\n",
            "",
        ),
    );
}

/// The names are those of the body that runs, not of another of the same
/// name: the first line of each takes a name the other bodies don't have.
#[test]
fn take_names_of_running_body() {
    check_answer(
        "named-name-of-other-body",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\necho pick_one('n', width: 5), \"\\n\";\necho pick_one(\n    show('n'),\n    size: show(5),\n);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "n53\n<n><5>\nFatal error: Uncaught Error: Unknown named parameter $size in ROOT/main.php:11\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 11\n",
            "",
        ),
    );
    check_answer(
        "named-name-of-other-body-by-name",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\n$f = 'pick_one';\necho $f('n', width: 5), \"\\n\";\necho $f(name: show('n'), size: show(5), deep: show(6));\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "n53\n<n><5>\nFatal error: Uncaught Error: Unknown named parameter $size in ROOT/main.php:10\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 10\n",
            "",
        ),
    );
    check_answer(
        "named-name-of-other-body-user-call",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\necho call_user_func('pick_one', 'n', deep: 5), \"\\n\";\necho call_user_func('pick_one', show('n'), size: show(5));\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "n25\n<n><5>\nFatal error: Uncaught Error: Unknown named parameter $size in ROOT/main.php:9\nStack trace:\n#0 ROOT/main.php(9): call_user_func('pick_one', 'n', size: 5)\n#1 {main}\n  thrown in ROOT/main.php on line 9\n",
            "",
        ),
    );
    check_answer(
        "named-repeated-name",
        &[(
            "main.php",
            "<?php\nfunction show($v) { echo \"<$v>\"; return $v; }\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\necho pick_one(show(1), name: show(2), deep: show(3));\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "<1><2>\nFatal error: Uncaught Error: Named parameter $name overwrites previous argument in ROOT/main.php:8\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 8\n",
            "",
        ),
    );
    check_answer(
        "named-file-name-of-other",
        &[
            (
                "main.php",
                "<?php\nif (rand(1, 1) == 2) { include 'part_1.php'; } else { include 'part_2.php'; }\necho take_part(deep: 3), \"\\n\";\necho take_part(1, wide: 3), \"\\n\";\n",
            ),
            (
                "part_1.php",
                "<?php\nfunction take_part($wide = 1, $tall = 2) { return $wide . $tall; }\n",
            ),
            (
                "part_2.php",
                "<?php\nfunction take_part($tall = 1, $deep = 2) { return $tall . $deep; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "13\n\nFatal error: Uncaught Error: Unknown named parameter $wide in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "named-eval-name-of-other",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) { function take_part($wide = 1) { return $wide; } }\neval('function take_part($tall = 1, $deep = 2) { return $tall . $deep; }');\necho take_part(deep: 3), \"\\n\";\necho take_part(wide: 3);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "13\n\nFatal error: Uncaught Error: Unknown named parameter $wide in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "named-eval-calls-body",
        &[(
            "main.php",
            "<?php\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\neval('echo pick_one(\"n\", deep: 4), \"\\n\";');\neval('echo pick_one(\"n\", size: 4);');\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "n24\n\nFatal error: Uncaught Error: Unknown named parameter $size in ROOT/main.php(8) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(8): eval()\n#1 {main}\n  thrown in ROOT/main.php(8) : eval()'d code on line 1\n",
            "",
        ),
    );
    check_answer(
        "named-top-level-wins",
        &[(
            "main.php",
            "<?php\necho pick_one(size: 3, name: 'a'), pick_one('b'), \"\\n\";\n$f = 'pick_one';\necho $f(size: 4, name: 'c'), \"\\n\";\nfunction pick_one($name, $size = 1) { return $name . $size; }\nif (rand(1, 1) == 2) { function pick_one($size, $other) { return 'other'; } }\necho pick_one(other: 3, size: 1);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "a3b1\nc4\n\nFatal error: Uncaught Error: Unknown named parameter $other in ROOT/main.php:7\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 7\n",
            "",
        ),
    );
}

/// The values the body that runs needs, and the lines of its parameters.
#[test]
fn count_values_of_running_body() {
    check_answer(
        "named-few-values",
        &[(
            "main.php",
            "<?php\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\nfunction call_it() { return pick_one(); }\necho call_it();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function pick_one(), 0 passed in ROOT/main.php on line 7 and at least 1 expected in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(7): pick_one()\n#1 ROOT/main.php(8): call_it()\n#2 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "named-few-values-by-name",
        &[(
            "main.php",
            "<?php\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\n$f = 'PICK_one';\necho $f();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function pick_one(), 0 passed in ROOT/main.php on line 8 and at least 1 expected in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(8): pick_one()\n#1 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "named-left-out",
        &[(
            "main.php",
            "<?php\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\necho pick_one(deep: 7);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: pick_one(): Argument #1 ($name) not passed in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(7): pick_one(NULL, NULL, 7)\n#1 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "named-left-out-by-name",
        &[(
            "main.php",
            "<?php\nif (rand(2, 2) == 1) {\n    function pick_one($size, $name = 'one') { return \"$size$name\"; }\n} else {\n    function pick_one($name, $width = 2, $deep = 3) { return \"$name$width$deep\"; }\n}\n$f = 'pick_one';\necho $f(deep: 7, width: 8);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: pick_one(): Argument #1 ($name) not passed in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(8): pick_one(NULL, 8, 7)\n#1 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "named-left-out-one-body",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1)) { function pick_one($name, $width, $deep = 2) { return $name . $width; } }\necho pick_one(width: 7);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ArgumentCountError: pick_one(): Argument #1 ($name) not passed in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): pick_one(NULL, 7)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "named-file-few-values",
        &[
            (
                "main.php",
                "<?php\ninclude 'part_2.php';\necho take_part(5), take_part();\nif (rand(1, 1) == 2) { include 'part_1.php'; }\n",
            ),
            (
                "part_1.php",
                "<?php\nfunction take_part($wide = 1, $tall = 2) { return $wide . $tall; }\n",
            ),
            (
                "part_2.php",
                "<?php\n\nfunction take_part(\n    $tall,\n    $deep = 2) { return $tall . $deep; }\n",
            ),
        ],
        (
            FAILURE_EXIT_CODE,
            "52\nFatal error: Uncaught ArgumentCountError: Too few arguments to function take_part(), 0 passed in ROOT/main.php on line 3 and at least 1 expected in ROOT/part_2.php:4\nStack trace:\n#0 ROOT/main.php(3): take_part()\n#1 {main}\n  thrown in ROOT/part_2.php on line 4\n",
            "",
        ),
    );
}

/// Default values of functions declared in some runs: one that fails, a
/// declaration that runs twice, PHP's words on how they are written, and
/// calls of the function by itself.
#[test]
fn work_out_conditional_defaults() {
    check_answer(
        "named-failing-default",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) {\n    function pick_one($size = 1) { return $size; }\n} else {\n    function pick_one($name = 1,\n        $size = NO_SUCH) { return $name . $size; }\n}\necho pick_one(size: 2, name: 3), \"\\n\";\necho pick_one(name: 3);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "32\n\nFatal error: Uncaught Error: Undefined constant \"NO_SUCH\" in ROOT/main.php:6\nStack trace:\n#0 ROOT/main.php(9): pick_one(3)\n#1 {main}\n  thrown in ROOT/main.php on line 6\n",
            "",
        ),
    );
    check_answer(
        "named-declared-twice",
        &[(
            "main.php",
            "<?php\nfunction declare_it() {\n    function pick_one($name = 1, $size = [1, 2]) { return $name . $size[1]; }\n}\ndeclare_it();\necho pick_one(name: 3), pick_one(), \"\\n\";\ndeclare_it();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "3212\n\nFatal error: Cannot redeclare function pick_one() (previously declared in ROOT/main.php:3) in ROOT/main.php on line 3\nStack trace:\n#0 ROOT/main.php(7): declare_it()\n#1 {main}\n",
            "",
        ),
    );
    check_answer(
        "named-optional-first",
        &[(
            "main.php",
            "<?php\necho \"start\\n\";\nif (rand(1, 1) == 2) {\n    function pick_one($size = 1, $name) { return $size; }\n} else {\n    function pick_one($name = 2,\n        $size = 1, $wide) { return $name . $size . $wide; }\n}\necho pick_one(1, wide: 3, size: 2), \"\\n\";\necho pick_one(wide: 3, name: 2);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nDeprecated: pick_one(): Optional parameter $size declared before required parameter $name is implicitly treated as a required parameter in ROOT/main.php on line 4\n\nDeprecated: pick_one(): Optional parameter $name declared before required parameter $wide is implicitly treated as a required parameter in ROOT/main.php on line 6\n\nDeprecated: pick_one(): Optional parameter $size declared before required parameter $wide is implicitly treated as a required parameter in ROOT/main.php on line 7\nstart\n123\n\nFatal error: Uncaught ArgumentCountError: pick_one(): Argument #2 ($size) not passed in ROOT/main.php:7\nStack trace:\n#0 ROOT/main.php(10): pick_one(2, NULL, 3)\n#1 {main}\n  thrown in ROOT/main.php on line 7\n",
            "",
        ),
    );
    check_answer(
        "named-wrong-default",
        &[(
            "main.php",
            "<?php\necho \"start\\n\";\nif (rand(1, 1) == 2) {\n    function pick_one($size = rand(1, 2)) { return $size; }\n}\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Constant expression contains invalid operations in ROOT/main.php on line 4\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "named-calls-itself",
        &[(
            "main.php",
            "<?php\nif (rand(1, 1) == 2) {\n    function count_down($step, $from) { return 0; }\n} else {\n    function count_down($from = 5, $step = 1) {\n        return $from <= 0 ? \"end$from\" : count_down(step: $step, from: $from - $step);\n    }\n}\necho count_down(), count_down(step: 2), count_down(step: 3, from: 100000), \"\\n\";\nif (rand(1, 1)) {\n    function count_up($from = 0, $end = 3) { return $from >= $end ? $from : count_up(end: $end, from: $from + 1); }\n}\necho count_up(), count_up(end: 1000), count_up(to: 5);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "end0end-1end-2\n31000\nFatal error: Uncaught Error: Unknown named parameter $to in ROOT/main.php:13\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 13\n",
            "",
        ),
    );
}

/// Calls that look at the bodies of a name one by one, or whose body is
/// copied: no body is on, and what fails in the one that is.
#[test]
fn stop_looked_calls() {
    for (test_name, script_text, output_text) in [
        (
            "looked-one-body",
            r#"<?php
if (rand(1, 1) == 2) { function gone($a) { return $a; } }
function shows() { echo "arg\n"; return 1; }
for ($i = 0; $i < 3; $i++) { echo $i, "\n"; if ($i == 2) { echo gone(shows()); } }"#,
            r"0
1
2

Fatal error: Uncaught Error: Call to undefined function gone() in ROOT/main.php:4
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "looked-no-body-on",
            r"<?php
if (rand(1, 1) == 2) { function gone($a) { return $a; } } else if (rand(1, 1) == 3) { function gone($b) { return $b . 1; } }
$q = 4;
echo GONE($q + 1);",
            r"
Fatal error: Uncaught Error: Call to undefined function GONE() in ROOT/main.php:4
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 4
",
        ),
        (
            "looked-failing-body",
            r"<?php
if (rand(1, 1) == 1) { function fails($a) { return $a % 0; } } else { function fails($b) { return $b . 1; } }
function wraps($x) { return fails($x) + 1; }
echo wraps('7');",
            r"
Fatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2
Stack trace:
#0 ROOT/main.php(3): fails('7')
#1 ROOT/main.php(4): wraps('7')
#2 {main}
  thrown in ROOT/main.php on line 2
",
        ),
        (
            "looked-body-of-eval",
            r#"<?php
if (rand(1, 1) == 2) { function by_eval($a) { return "own $a"; } }
if (rand(1, 1) == 1) { eval('function by_eval($a, $b = 2) { return "eval $a $b"; }'); }
for ($i = 0; $i < 3; $i++) { echo by_eval($i), by_eval(a: 5), "\n"; }
eval('echo by_eval(3);');
if (rand(1, 1) == 1) { function by_eval($a) { return "again $a"; } }"#,
            r"eval 0 2eval 5 2
eval 1 2eval 5 2
eval 2 2eval 5 2
eval 3 2
Fatal error: Cannot redeclare function by_eval() (previously declared in ROOT/main.php(3) : eval()'d code:1) in ROOT/main.php on line 6
Stack trace:
#0 {main}
",
        ),
        (
            "looked-other-name",
            r#"<?php
$k = rand(1, 1);
if ($k) { function named($first, $second = 2, $third = 3) { return "$first $second $third"; } } else { function named($other, $second) { return 0; } }
echo named(second: 5, first: 1), named(1, third: 9), named(1), "\n";
echo named(1, other: 2);"#,
            r"1 5 31 2 91 2 3

Fatal error: Uncaught Error: Unknown named parameter $other in ROOT/main.php:5
Stack trace:
#0 {main}
  thrown in ROOT/main.php on line 5
",
        ),
        (
            "looked-few-values",
            r"<?php
$k = rand(1, 1);
if ($k) { function lack($first, $second) { return 1; } } else { function lack() { return 0; } }
function call_it() { return lack(3); }
echo call_it();",
            r"
Fatal error: Uncaught ArgumentCountError: Too few arguments to function lack(), 1 passed in ROOT/main.php on line 4 and exactly 2 expected in ROOT/main.php:3
Stack trace:
#0 ROOT/main.php(4): lack(3)
#1 ROOT/main.php(5): call_it()
#2 {main}
  thrown in ROOT/main.php on line 3
",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, output_text, ""),
        );
    }
}
