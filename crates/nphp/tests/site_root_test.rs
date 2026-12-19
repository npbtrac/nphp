//! Where a compiled program finds itself when it runs, epic 16 (#126),
//! story 1: a program keeps, for each file compiled into it, the part of
//! its path below the site's root, and finds the root when it starts
//! (the folder its file is in, or `--root`). Every test compiles in one
//! folder and runs the program in another.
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

/// An empty folder for a test, with its real path (every link followed).
fn create_test_folder(test_name: &str) -> (PathBuf, String) {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-root-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    let real_folder = std::fs::canonicalize(&test_folder)
        .expect("a real path")
        .to_string_lossy()
        .into_owned();
    (test_folder, real_folder)
}

fn write_files(test_folder: &Path, file_items: &[(&str, &str)]) {
    for (file_name, file_text) in file_items {
        let file_path = test_folder.join(file_name);
        std::fs::create_dir_all(file_path.parent().expect("a folder")).expect("folder");
        std::fs::write(file_path, file_text).expect("test file");
    }
}

/// Runs a program from the temporary folder, with no environment. A
/// program just copied can be busy for a moment (another test's thread
/// may be starting a process while the copy's file is open): it is run
/// again then.
fn run_program(program_path: &Path, argument_items: &[&str]) -> Output {
    for _ in 0..50 {
        match Command::new(program_path)
            .current_dir(std::env::temp_dir())
            .env_clear()
            .args(argument_items)
            .output_within_limit()
        {
            Ok(program_output) => return program_output,
            Err(run_error) if run_error.raw_os_error() == Some(26) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(run_error) => panic!("the program runs: {run_error}"),
        }
    }
    panic!("the program stays busy");
}

fn read_text(output_bytes: &[u8]) -> String {
    String::from_utf8_lossy(output_bytes).into_owned()
}

const SITE_SCRIPT: &str = "<?php
echo __DIR__, \"\\n\";
require __DIR__ . '/lib/part.php';
$path = 'lib/' . 'other.php';
include $path;
echo __FILE__ === __DIR__ . '/main.php', \"\\n\";
eval('echo __FILE__, \"\\n\";');
function show_folder() { return __DIR__; }
echo show_folder(), \"\\n\";
$once_path = 'lib/part.php';
echo include_once $once_path, \"\\n\";
echo __DIR__ . 'z' . '/a', \"\\n\";
";

/// The ticket's scenario: compiled in one folder, the program and the
/// file it includes by a worked-out path are copied to another, and it
/// gives the second folder everywhere; the file it includes by
/// `__DIR__` and a fixed text is compiled in, and needs no copy. A text
/// joined to `__DIR__` is joined to the second folder, even with no `/`.
#[test]
fn give_running_folder_everywhere() {
    let (build_folder, build_real) = create_test_folder("build");
    let (run_folder, run_real) = create_test_folder("run");
    write_files(
        &build_folder,
        &[
            ("main.php", SITE_SCRIPT),
            ("lib/part.php", "<?php echo 'part ', __FILE__, \"\\n\";"),
            ("lib/other.php", "<?php echo 'other ', __DIR__, \"\\n\";"),
        ],
    );
    let compile_output = run_nphp_in(&build_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_bytes = std::fs::read(build_folder.join("main")).expect("the program");
    write_files(
        &run_folder,
        &[("lib/other.php", "<?php echo 'other ', __DIR__, \"\\n\";")],
    );
    std::fs::copy(build_folder.join("main"), run_folder.join("main")).expect("a copy");
    let program_output = run_program(&run_folder.join("main"), &[]);
    let _ = std::fs::remove_dir_all(&build_folder);
    let _ = std::fs::remove_dir_all(&run_folder);
    assert_eq!(
        read_text(&program_output.stdout),
        format!(
            "{run_real}\npart {run_real}/lib/part.php\nother {run_real}/lib\n1\n{run_real}/main.php(7) : eval()'d code\n{run_real}\n1\n{run_real}z/a\n"
        ),
        "{}",
        read_text(&program_output.stderr)
    );
    assert_eq!(program_output.status.code(), Some(0));
    // The folder it was compiled in is nowhere in the program.
    let build_bytes = build_real.as_bytes();
    assert!(
        !program_bytes
            .windows(build_bytes.len())
            .any(|byte_window| byte_window == build_bytes),
        "the program holds {build_real}"
    );
}

/// `--root` when compiling: Laravel's script is `public/index.php`, and
/// its root is one folder up. The program, put in the root, gives the
/// script's path below it.
#[test]
fn take_root_when_compiling() {
    let (build_folder, _) = create_test_folder("laravel");
    let (run_folder, run_real) = create_test_folder("laravel-run");
    write_files(
        &build_folder,
        &[
            (
                "public/index.php",
                "<?php require __DIR__ . '/../bootstrap/app.php'; echo __FILE__, \"\\n\";",
            ),
            ("bootstrap/app.php", "<?php echo __DIR__, \"\\n\";"),
        ],
    );
    let compile_output = run_nphp_in(
        &build_folder,
        &["compile", "public/index.php", "--root", ".", "-o", "site"],
    );
    assert!(compile_output.status.success(), "{compile_output:?}");
    assert_eq!(read_text(&compile_output.stderr), "");
    std::fs::copy(build_folder.join("site"), run_folder.join("site")).expect("a copy");
    let program_output = run_program(&run_folder.join("site"), &[]);
    let _ = std::fs::remove_dir_all(&build_folder);
    let _ = std::fs::remove_dir_all(&run_folder);
    assert_eq!(
        read_text(&program_output.stdout),
        format!("{run_real}/bootstrap\n{run_real}/public/index.php\n")
    );
}

/// `--root` when running: the program, wherever its file is, gives that
/// folder; the option is taken out of the arguments, so the web server's
/// options still follow it.
#[test]
fn take_root_when_running() {
    let (build_folder, _) = create_test_folder("option");
    let (site_folder, site_real) = create_test_folder("option-site");
    write_files(&build_folder, &[("main.php", "<?php echo __FILE__;")]);
    let compile_output = run_nphp_in(&build_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    let program_path = build_folder.join("main");
    let site_text = site_folder.to_string_lossy().into_owned();
    let program_output = run_program(&program_path, &["--root", &site_text]);
    assert_eq!(
        read_text(&program_output.stdout),
        format!("{site_real}/main.php")
    );
    assert_eq!(program_output.status.code(), Some(0));
    // A wrong server option after it is still a wrong option.
    let server_output = run_program(&program_path, &["--root", &site_text, "--nothing", "1"]);
    assert_eq!(server_output.status.code(), Some(2));
    assert!(read_text(&server_output.stderr).starts_with("usage: program [--root folder]"));
    // A root that is not a folder, and `--root` with nothing after it.
    let missing_output = run_program(&program_path, &["--root", "/nonexistent-nphp-root"]);
    assert_eq!(missing_output.status.code(), Some(2));
    assert_eq!(
        read_text(&missing_output.stderr),
        "the program's root is not a folder it can open: /nonexistent-nphp-root\n"
    );
    assert_eq!(read_text(&missing_output.stdout), "");
    let file_output = run_program(
        &program_path,
        &["--root", &build_folder.join("main.php").to_string_lossy()],
    );
    assert_eq!(file_output.status.code(), Some(2));
    let empty_output = run_program(&program_path, &["--root"]);
    assert_eq!(empty_output.status.code(), Some(2));
    assert!(read_text(&empty_output.stderr).starts_with("usage: program [--root folder]"));
    let _ = std::fs::remove_dir_all(&build_folder);
    let _ = std::fs::remove_dir_all(&site_folder);
}

/// A program run through a link finds the folder its file really is in.
#[test]
fn follow_link_to_program() {
    let (build_folder, build_real) = create_test_folder("link");
    let (link_folder, _) = create_test_folder("link-other");
    write_files(&build_folder, &[("main.php", "<?php echo __DIR__;")]);
    let compile_output = run_nphp_in(&build_folder, &["compile", "main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    std::os::unix::fs::symlink(build_folder.join("main"), link_folder.join("main"))
        .expect("a link");
    let program_output = run_program(&link_folder.join("main"), &[]);
    let _ = std::fs::remove_dir_all(&build_folder);
    let _ = std::fs::remove_dir_all(&link_folder);
    assert_eq!(read_text(&program_output.stdout), build_real);
}

/// A file compiled in from outside the root keeps its full path, and
/// `nphp compile` says so.
#[test]
fn keep_outside_file_path() {
    let (build_folder, build_real) = create_test_folder("outside");
    let (run_folder, run_real) = create_test_folder("outside-run");
    write_files(
        &build_folder,
        &[
            (
                "site/main.php",
                "<?php include '../shared.php'; echo __FILE__, \"\\n\";",
            ),
            ("shared.php", "<?php echo __FILE__, \"\\n\";"),
        ],
    );
    let compile_output = run_nphp_in(&build_folder, &["compile", "site/main.php", "-o", "main"]);
    assert!(compile_output.status.success(), "{compile_output:?}");
    assert_eq!(
        read_text(&compile_output.stderr),
        format!(
            "nphp: {build_real}/shared.php is outside the site's root {build_real}/site: the program keeps its full path\n"
        )
    );
    std::fs::copy(build_folder.join("main"), run_folder.join("main")).expect("a copy");
    let program_output = run_program(&run_folder.join("main"), &[]);
    let _ = std::fs::remove_dir_all(&build_folder);
    let _ = std::fs::remove_dir_all(&run_folder);
    assert_eq!(
        read_text(&program_output.stdout),
        format!("{build_real}/shared.php\n{run_real}/main.php\n")
    );
}

/// `nphp compile` with a root that is not a folder, or wrong options.
#[test]
fn refuse_wrong_compile_options() {
    let (build_folder, _) = create_test_folder("options");
    write_files(&build_folder, &[("main.php", "<?php echo 1;")]);
    for argument_items in [
        &[
            "compile",
            "main.php",
            "-o",
            "main",
            "--root",
            "missing-folder",
        ][..],
        &["compile", "main.php", "-o", "main", "--root", "main.php"][..],
        &["compile", "main.php", "-o"][..],
        &["compile", "main.php", "-o", "main", "--root"][..],
        &["compile", "main.php", "other.php", "-o", "main"][..],
        &["compile", "main.php", "-o", "main", "-o", "other"][..],
        &["compile", "main.php", "-o", "main", "--unknown"][..],
    ] {
        let compile_output = run_nphp_in(&build_folder, argument_items);
        assert_eq!(compile_output.status.code(), Some(2), "{argument_items:?}");
        assert!(!build_folder.join("main").exists(), "{argument_items:?}");
    }
    let _ = std::fs::remove_dir_all(&build_folder);
}
