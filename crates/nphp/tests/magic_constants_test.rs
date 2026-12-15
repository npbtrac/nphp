//! `__FILE__`, `__DIR__` and `__LINE__`, epic 15 (#107), story 7, in
//! both modes: in the script, an included file (by a link too), a
//! function and code from `eval`, and in a compiled program run from
//! another folder (which gives the folder it runs in, epic 16, story 1).
//! What PHP prints is checked in
//! `comparison/same_output/magic_constants.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
        std::env::temp_dir().join(format!("nphp-magic-{}-{test_name}", std::process::id()));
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
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
}

/// The test folder's path with every link followed, as `__FILE__`
/// gives it.
fn find_real_folder(test_name: &str) -> String {
    let test_folder = create_test_folder(test_name);
    std::fs::canonicalize(&test_folder)
        .expect("a real path")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn give_files_folders_and_lines() {
    let real_folder = find_real_folder("places");
    let run_answer = run_both_modes(
        "places",
        &[
            (
                "main.php",
                "<?php\necho __FILE__, \"\\n\", __DIR__, \"\\n\", __LINE__, \"\\n\";\ninclude __DIR__ . '/lib/part.php';\n$p = 'lib/' . 'part.php';\ninclude $p;\nfunction show_line() { return __line__; }\necho show_line(), \"\\n\";\necho 'a' . __LINE__ . '\n' . __LINE__, \"\\n\";\n",
            ),
            (
                "lib/part.php",
                "<?php\n\necho __FILE__, ' ', __DIR__, ' ', __LINE__, \"\\n\";\n",
            ),
        ],
    );
    assert_eq!(
        run_answer,
        RunAnswer {
            exit_code: Some(0),
            output_text: format!(
                "{real_folder}/main.php\n{real_folder}\n2\n{real_folder}/lib/part.php {real_folder}/lib 3\n{real_folder}/lib/part.php {real_folder}/lib 3\n6\na8\n9\n"
            ),
            error_text: String::new(),
        }
    );
}

/// Inside `eval`: the file and line of the `eval`, then
/// ` : eval()'d code`, and the line inside the code.
#[test]
fn give_eval_places() {
    let real_folder = find_real_folder("eval");
    let run_answer = run_both_modes(
        "eval",
        &[(
            "main.php",
            "<?php\neval(\"echo __FILE__, '|', __DIR__, '|', __LINE__, \\\"\\\\n\\\";\\n echo __LINE__, \\\"\\\\n\\\";\");\neval('eval(\"echo __FILE__, __LINE__;\");');\n",
        )],
    );
    assert_eq!(
        run_answer.output_text,
        format!(
            "{real_folder}/main.php(2) : eval()'d code|{real_folder}|1\n2\n{real_folder}/main.php(3) : eval()'d code(1) : eval()'d code1"
        )
    );
    assert_eq!(run_answer.exit_code, Some(0));
}

/// A file included through a link is named by its real path; code from
/// `eval` in a file of a subfolder includes from that subfolder.
#[test]
fn follow_links_and_folders() {
    let real_folder = find_real_folder("links");
    let test_folder = create_test_folder("links");
    write_files(
        &test_folder,
        &[
            (
                "main.php",
                "<?php\ninclude 'link/part.php';\ninclude 'lib/run.php';",
            ),
            ("lib/part.php", "<?php echo __FILE__, \"\\n\";"),
            ("lib/run.php", "<?php eval(\"include 'near.php';\");"),
            ("lib/near.php", "<?php echo 'near ', __DIR__;"),
        ],
    );
    std::os::unix::fs::symlink("lib", test_folder.join("link")).expect("a link");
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
        exit_code: Some(0),
        output_text: format!("{real_folder}/lib/part.php\nnear {real_folder}/lib"),
        error_text: String::new(),
    };
    assert_eq!(interpreter_answer, expected_answer);
    assert_eq!(program_answer, expected_answer);
}

/// A compiled program gives the folder it runs in (epic 16, story 1):
/// compiled in one folder and copied alone to another, it names the
/// second.
#[test]
fn give_running_folder() {
    let test_folder = create_test_folder("alone");
    let running_folder = create_test_folder("alone-run");
    write_files(
        &test_folder,
        &[("main.php", "<?php echo __FILE__, ' ', __DIR__;")],
    );
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    std::fs::copy(test_folder.join("main"), running_folder.join("main")).expect("a copy");
    let _ = std::fs::remove_dir_all(&test_folder);
    let real_folder = std::fs::canonicalize(&running_folder)
        .expect("a real path")
        .to_string_lossy()
        .into_owned();
    // A program just copied can be busy for a moment, while another
    // test's thread starts a process: it is run again then.
    let program_output = (0..50)
        .find_map(|_| {
            match Command::new(running_folder.join("main"))
                .current_dir(std::env::temp_dir())
                .env_clear()
                .output_within_limit()
            {
                Err(run_error) if run_error.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    None
                }
                run_result => Some(run_result.expect("the program runs")),
            }
        })
        .expect("the program is not busy for long");
    let _ = std::fs::remove_dir_all(&running_folder);
    assert_eq!(
        String::from_utf8_lossy(&program_output.stdout),
        format!("{real_folder}/main.php {real_folder}")
    );
}
