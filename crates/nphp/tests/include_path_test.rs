//! `include`, `include_once`, `require` and `require_once` of a path
//! worked out while the script runs, epic 15 (#107), story 6, in both
//! modes: what a script prints, where nphp stops as PHP stops, a compiled
//! program run alone, and hostile paths. What PHP prints for the same
//! scripts is checked in `comparison/same_output/include_path.php`.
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
        std::env::temp_dir().join(format!("nphp-include-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

fn write_files(test_folder: &Path, file_items: &[(&str, &str)]) {
    for (file_name, file_text) in file_items {
        let file_path = test_folder.join(file_name);
        std::fs::create_dir_all(file_path.parent().expect("a folder")).expect("folder");
        std::fs::write(file_path, file_text).expect("test file");
    }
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

/// Runs `main.php` among `file_items` in interpreter mode and as a
/// compiled program, and checks that both give the same answer; gives it.
fn run_both_modes(test_name: &str, file_items: &[(&str, &str)]) -> RunAnswer {
    let test_folder = create_test_folder(test_name);
    write_files(&test_folder, file_items);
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

#[test]
fn include_worked_out_paths() {
    check_answer(
        "paths",
        &[
            (
                "main.php",
                "<?php\n$name = 'tax';\n$rate = include 'lib/' . $name . '.php';\necho $rate, ' ', $tax_total, \"\\n\";\nfunction load_in($file) { $local = 'L'; $got = require $file; echo $got, $local, $inner, \"\\n\"; }\nload_in('lib/inner.php');\necho include 'lib/plain.php', ' ', fixed_helper(2), \"\\n\";\n$total = 0;\nfor ($i = 0; $i < 300; $i++) { $total = $total + include \"lib/\" . 'one.php'; }\necho $total;\n",
            ),
            ("lib/tax.php", "<?php\n$tax_total = 21;\nreturn 8;\n"),
            (
                "lib/inner.php",
                "<?php\n$inner = 'I' . $local;\n$local = 'changed';\nreturn 'got';\n",
            ),
            (
                "lib/plain.php",
                "<?php\nfunction fixed_helper($v) { return $v + 1; }\necho 'plain';\n",
            ),
            ("lib/one.php", "<?php return 1;"),
        ],
        (0, "8 21\ngotchangedIL\nplain1 3\n300", ""),
    );
    // A path outside the folder, and an include in a subfolder, which
    // looks next to itself.
    check_answer(
        "folders",
        &[
            ("main.php", "<?php echo include 'sub/a.php';"),
            ("sub/a.php", "<?php return include '../top/b.php';"),
            ("top/b.php", "<?php echo 'b'; return 'B';"),
        ],
        (0, "bB", ""),
    );
}

#[test]
fn include_files_once() {
    check_answer(
        "once",
        &[
            (
                "main.php",
                "<?php\necho include_once 'lib/tax.php', ' ', include_once 'lib/../lib/' . 'tax.php', \"\\n\";\n$one = 'lib/once.php';\necho include_once $one, include_once $one, require_once 'lib/once.php', \"\\n\";\necho helper_twice(3), \"\\n\";\necho include_once 'main.php', require_once 'm' . 'ain.php';\n",
            ),
            ("lib/tax.php", "<?php return 8;"),
            (
                "lib/once.php",
                "<?php\necho 'once!';\nfunction helper_twice($v) { return $v * 2; }\n",
            ),
        ],
        (0, "8 1\nonce!111\n6\n11", ""),
    );
    // A file that includes itself stops at the nesting limit, as PHP runs
    // out of memory; `include_once` of itself runs once.
    let self_answer = run_both_modes(
        "self",
        &[(
            "main.php",
            "<?php\necho 's';\n$me = 'main.php';\ninclude $me;",
        )],
    );
    assert_eq!(self_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert_eq!(self_answer.output_text, "s".repeat(65));
    assert!(
        self_answer
            .error_text
            .starts_with("nphp: error: eval and include, with calls between their code and the script, nest more than 64 deep in main.php on line 4"),
        "{}",
        self_answer.error_text
    );
    check_answer(
        "self-once",
        &[(
            "main.php",
            "<?php\necho 's1';\ninclude_once 'main.php';\necho 's2';",
        )],
        (0, "s1s2", ""),
    );
}

#[test]
fn return_from_files() {
    // The value of `return` is a copy: the variable keeps its value.
    check_answer(
        "copy",
        &[
            (
                "main.php",
                "<?php\n$a = 5;\n$r = eval('return $a;');\necho $a, $r;\n$part = 'part.php';\n$s = include $part;\necho $b, $s, include 'part.php';",
            ),
            ("part.php", "<?php\n$b = 'B';\nreturn $b;\necho 'never';"),
        ],
        (0, "55BBB", ""),
    );
    check_answer(
        "script",
        &[("main.php", "<?php\necho 1;\nreturn;\necho 2;")],
        (0, "1", ""),
    );
}

#[test]
fn stop_where_php_stops() {
    check_answer(
        "missing",
        &[(
            "main.php",
            "<?php\n$x = 'lib/none.php';\necho 'before';\ninclude $x;",
        )],
        (
            0,
            "before\nWarning: include(lib/none.php): Failed to open stream: No such file or directory in ROOT/main.php on line 4\n\nWarning: include(): Failed opening 'lib/none.php' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "empty",
        &[("main.php", "<?php\n$p = '';\nrequire $p;")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught ValueError: Path must not be empty in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "folder",
        &[
            ("main.php", "<?php\n$p = 'sub';\nrequire_once $p;"),
            ("sub/x.php", ""),
        ],
        (
            FAILURE_EXIT_CODE,
            "\nWarning: require_once(ROOT/sub): Failed to open stream: Inappropriate ioctl for device in ROOT/main.php on line 3\n\nFatal error: Uncaught Error: Failed opening required 'sub' (include_path='.:/usr/share/php') in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "syntax",
        &[
            ("main.php", "<?php\n$p = 'bad.php';\necho 'x';\nrequire $p;"),
            ("bad.php", "<?php\necho 1 +;"),
        ],
        (
            FAILURE_EXIT_CODE,
            "x",
            "nphp: syntax error: unexpected \";\", expecting a value in bad.php on line 2\n",
        ),
    );
    check_answer(
        "redeclare",
        &[
            (
                "main.php",
                "<?php\nfunction main_fn() {}\n$f = 'lib/again.php';\ninclude $f;",
            ),
            ("lib/again.php", "<?php\nfunction main_fn() {}"),
        ],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Cannot redeclare function main_fn() (previously declared in ROOT/main.php:2) in ROOT/lib/again.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "early-call",
        &[
            (
                "main.php",
                "<?php\necho early_fn();\n$f = 'early.inc';\ninclude $f;",
            ),
            ("early.inc", "<?php function early_fn() { return 1; }"),
        ],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Call to undefined function early_fn() in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
}

/// A compiled program reads the files a worked-out path names when it
/// runs, next to the script it was compiled from, wherever it runs.
#[test]
fn run_compiled_program_alone() {
    let test_folder = create_test_folder("alone");
    write_files(
        &test_folder,
        &[
            ("main.php", "<?php\n$n = 'part';\necho include $n . '.php';"),
            ("part.php", "<?php return 'from part';"),
        ],
    );
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_output = Command::new(test_folder.join("main"))
        .current_dir(std::env::temp_dir())
        .env_clear()
        .output_within_limit()
        .expect("the program runs");
    let _ = std::fs::remove_dir_all(&test_folder);
    assert_eq!(
        describe_output(program_output),
        RunAnswer {
            exit_code: Some(0),
            output_text: "from part".to_string(),
            error_text: String::new(),
        }
    );
}

/// Paths that are long, name a device or a program: nphp stops or runs,
/// and never crashes.
#[test]
fn survive_hostile_paths() {
    let long_answer = run_both_modes(
        "long",
        &[(
            "main.php",
            "<?php\n$p = 'a/';\nfor ($i = 0; $i < 14; $i++) { $p = $p . $p; }\ninclude $p . 'x.php';",
        )],
    );
    // PHP can't open a path that long: its warnings name it as given.
    assert_eq!(
        (long_answer.exit_code, long_answer.error_text.as_str()),
        (Some(0), "")
    );
    let long_path = format!("{}x.php", "a/".repeat(1 << 14));
    assert_eq!(
        long_answer.output_text,
        format!(
            "\nWarning: include({long_path}): Failed to open stream: Invalid argument in ROOT/main.php on line 4\n\
             \nWarning: include(): Failed opening '{long_path}' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 4\n"
        )
    );
    // A device is not read: PHP's warnings, as for a folder.
    let device_answer = run_both_modes(
        "device",
        &[("main.php", "<?php\n$p = '/dev/zero';\ninclude $p;")],
    );
    assert_eq!(
        device_answer,
        RunAnswer {
            exit_code: Some(0),
            output_text: "\nWarning: include(/dev/zero): Failed to open stream: Inappropriate ioctl for device in ROOT/main.php on line 3\n\
                 \nWarning: include(): Failed opening '/dev/zero' for inclusion (include_path='.:/usr/share/php') in ROOT/main.php on line 3\n"
                .to_string(),
            error_text: String::new(),
        }
    );
    // A file that isn't PHP is printed, as PHP prints it.
    let program_answer = run_both_modes(
        "program",
        &[(
            "main.php",
            "<?php\n$p = '/bin/true';\ninclude $p;\necho 'after';",
        )],
    );
    assert_eq!(program_answer.exit_code, Some(0));
    assert!(program_answer.output_text.starts_with("\u{7f}ELF"));
    assert!(program_answer.output_text.ends_with("after"));
}

/// A file larger than nphp reads (64 MiB) stops the script with nphp's
/// own message, in both modes.
#[test]
fn refuse_huge_files() {
    let test_folder = create_test_folder("huge-file");
    std::fs::write(
        test_folder.join("main.php"),
        "<?php\necho 'before';\n$p = 'big.php';\ninclude $p;",
    )
    .expect("test file");
    let big_file = std::fs::File::create(test_folder.join("big.php")).expect("big file");
    // Sparse: it takes no room on the disk.
    big_file.set_len(65 * 1024 * 1024).expect("its length");
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &["main.php"]));
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_answer = describe_output(
        Command::new(test_folder.join("main"))
            .current_dir(&test_folder)
            .output_within_limit()
            .expect("the program runs"),
    );
    let _ = std::fs::remove_dir_all(&test_folder);
    let expected_answer = RunAnswer {
        exit_code: Some(FAILURE_EXIT_CODE),
        output_text: "before".to_string(),
        error_text: "nphp: cannot read a file: include(\"big.php\"): the file is larger than 64 MiB in main.php on line 4\n".to_string(),
    };
    assert_eq!(interpreter_answer, expected_answer);
    assert_eq!(program_answer, expected_answer);
}

/// The functions of a file that code from `eval` includes by a fixed name
/// exist for the whole script, and each run of that code reads the file.
#[test]
fn keep_functions_of_eval_includes() {
    check_answer(
        "eval-functions",
        &[
            (
                "main.php",
                "<?php\nfor ($i = 1; $i < 3; $i++) { eval(\"require_once __DIR__ . '/r1.php'; echo work_one($i), ' ';\"); }\n$f = 'work_one'; echo $f(3), ' ', work_one(4), ' ';\neval('require_once \"r1.php\"; require_once \"r2.php\"; echo work_one(5), \" \", work_two(6), \" \";');\necho work_two(7);\n",
            ),
            (
                "r1.php",
                "<?php\nfunction work_one($v) { return $v + 10; }\n",
            ),
            (
                "r2.php",
                "<?php\nfunction work_two($v) { return work_one($v) + 100; }\n",
            ),
        ],
        (0, "11 12 13 14 15 116 117", ""),
    );
}

/// PHP leaves the path out of an include that is the innermost frame of a
/// stack trace, for each of the four words; one further out has its path.
#[test]
fn shorten_innermost_include() {
    for include_word in ["include", "include_once", "require", "require_once"] {
        for (test_name, include_code, frames_text) in [
            (
                "written",
                "WORD __DIR__ . '/outer.inc';",
                "#1 ROOT/main.php(3): WORD('/tmp/nphp-inclu...')\n#2 {main}\n",
            ),
            (
                "worked-out",
                "WORD __DIR__ . \"/$file_name.inc\";",
                "#1 ROOT/main.php(3): WORD('/tmp/nphp-inclu...')\n#2 {main}\n",
            ),
            (
                "in-eval",
                "eval('WORD \"' . __DIR__ . '/outer.inc\";');",
                "#1 ROOT/main.php(3) : eval()'d code(1): WORD('/tmp/nphp-inclu...')\n#2 ROOT/main.php(3): eval()\n#3 {main}\n",
            ),
        ] {
            let main_text = format!("<?php\n$file_name = 'outer';\n{include_code}\n")
                .replace("WORD", include_word);
            let outer_text = "<?php\nWORD __DIR__ . '/inner.inc';\n".replace("WORD", include_word);
            let run_answer = run_both_modes(
                &format!("{include_word}-{test_name}"),
                &[
                    ("main.php", &main_text),
                    ("outer.inc", &outer_text),
                    ("inner.inc", "<?php\n\nmissing_one();\n"),
                ],
            );
            let expected_text = format!(
                "\nFatal error: Uncaught Error: Call to undefined function missing_one() in ROOT/inner.inc:3\nStack trace:\n#0 ROOT/outer.inc(2): WORD()\n{frames_text}  thrown in ROOT/inner.inc on line 3\n"
            )
            .replace("WORD", include_word);
            assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE));
            assert_eq!(run_answer.output_text, expected_text);
        }
    }
}
