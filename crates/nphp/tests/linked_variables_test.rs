//! `global $name;` and `static $name = <value>;` (epic 19, #129, story 4), in
//! both modes. What they give is checked against PHP in
//! `comparison/same_output/{global,static}_variables.php` and
//! `linked_in_files.php`.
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
        std::env::temp_dir().join(format!("nphp-linked-{}-{test_name}", std::process::id()));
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

const BESIDE_TEXT: &str = "\"&\", global or static beside eval, or a file whose name is worked out";

/// What nphp doesn't do yet stops the script before it runs, with its line.
#[test]
fn refuse_unbuilt_links() {
    for (test_name, script_line, refusal_text) in [
        (
            "worked-name",
            "function f($n) { global $$n; }",
            "global with a name that is worked out",
        ),
        (
            "globals-kept",
            "function f() { static $GLOBALS; }",
            "a static variable named $GLOBALS",
        ),
        (
            "eval-anywhere",
            "function f() { global $a; } eval('$a = 2;');",
            BESIDE_TEXT,
        ),
        (
            "eval-beside",
            "function f() { static $a; eval('$a = 2;'); }",
            BESIDE_TEXT,
        ),
        (
            "worked-path",
            "static $a; $p = 'none.php'; include $p;",
            BESIDE_TEXT,
        ),
    ] {
        let script_text = format!("<?php echo 'ran';\n{script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(
            run_answer,
            RunAnswer {
                exit_code: Some(FAILURE_EXIT_CODE),
                output_text: String::new(),
                error_text: format!("nphp: not supported: {refusal_text} in main.php on line 2\n"),
            },
            "{test_name}"
        );
    }
}

/// Code from `eval` can't have them yet: it stops there.
#[test]
fn refuse_links_in_eval() {
    for (test_name, eval_text) in [
        ("eval-global", "function g() { global $a; }"),
        ("eval-static", "function g() { static $a = 1; }"),
        ("eval-static-top", "static $a = 1;"),
    ] {
        let script_text = format!("<?php echo 'ran';\neval('{eval_text}'); echo 'on';\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.output_text, "ran", "{test_name}: {run_answer:?}");
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert!(
            run_answer.error_text.contains(BESIDE_TEXT),
            "{test_name}: {run_answer:?}"
        );
    }
}

/// A `static` variable of one function is of no matter to `eval` in
/// another.
#[test]
fn keep_beside_other_eval() {
    let run_answer = run_both_modes(
        "eval-elsewhere",
        &[(
            "main.php",
            "<?php function f() { static $a = 1; return $a++; }\nfunction g() { $a = 5; eval('$a = f() + f();'); return $a; } echo g(), f(), g();\n",
        )],
    );
    assert_eq!(run_answer.output_text, "339", "{run_answer:?}");
    assert_eq!(run_answer.exit_code, Some(0));
}

/// What PHP refuses when it reads the file.
#[test]
fn stop_wrong_links() {
    for (test_name, script_line, error_text) in [
        (
            "twice",
            "function f() { static $a; if (1) { static $a = 1; } }",
            "Duplicate declaration of static variable $a",
        ),
        (
            "twice-top",
            "static $a, $a;",
            "Duplicate declaration of static variable $a",
        ),
        (
            "this-static",
            "function f() { static $this; }",
            "Cannot use $this as static variable",
        ),
        (
            "this-global",
            "function f() { global $this; }",
            "Cannot use $this as global variable",
        ),
    ] {
        let script_text = format!("<?php echo 'ran';\n{script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE), "{test_name}");
        assert!(
            !run_answer.output_text.contains("ran")
                && (run_answer.output_text.clone() + &run_answer.error_text).contains(error_text),
            "{test_name}: {run_answer:?}"
        );
    }
    for (test_name, script_line, error_text) in [
        (
            "key",
            "global $a['x'];",
            "unexpected \"[\", expecting \",\" or \";\"",
        ),
        (
            "value",
            "global $a = 1;",
            "unexpected \"=\", expecting \",\" or \";\"",
        ),
        (
            "comma",
            "static $a, ;",
            "unexpected \";\", expecting a variable",
        ),
        (
            "nothing",
            "global;",
            "unexpected \";\", expecting a variable",
        ),
        (
            "found",
            "static $$a;",
            "unexpected \"$\", expecting a variable",
        ),
        (
            "open",
            "function f() { static $a }",
            "unexpected \"}\", expecting \",\" or \";\"",
        ),
    ] {
        let script_text = format!("<?php echo 'ran';\n{script_line}\n");
        let run_answer = run_both_modes(test_name, &[("main.php", &script_text)]);
        assert_eq!(
            run_answer.error_text,
            format!("nphp: syntax error: {error_text} in main.php on line 2\n"),
            "{test_name}"
        );
        assert_eq!(run_answer.output_text, "", "{test_name}");
    }
}

/// A deep recursion, and as many of them as a script can write.
#[test]
fn hold_many_links() {
    let mut script_text = String::from(
        "<?php function f($n) { static $c = 0; global $t; $c++; $t .= ''; return $n ? f($n - 1) : $c; } echo f(50000), ' ';\n",
    );
    for function_index in 0..2_000 {
        script_text.push_str(&format!(
            "function f{function_index}() {{ static $a = {function_index}, $b = [1]; global $g{function_index}, $sum; $g{function_index} = $a++; $b[] = 1; $sum += $a + count($b); }} f{function_index}();\n",
        ));
    }
    script_text.push_str("echo $sum, ' ', $g1999;");
    let run_answer = run_both_modes("many-links", &[("main.php", &script_text)]);
    assert_eq!(
        run_answer.output_text, "50001 2005000 1999",
        "{:?}",
        run_answer.error_text
    );
}
