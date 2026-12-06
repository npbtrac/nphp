//! `nphp compile`: a folder into a bundle, every error reported at once
//! as PHP 8.5 words it, byte-identical output, `--data` and `--base`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nphp_bundle::{EntryKind, open_bundle};

fn create_work_dir(test_name: &str) -> PathBuf {
    let work_dir = std::env::temp_dir().join(format!(
        "nphp-compile-test-{test_name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work_dir);
    std::fs::create_dir_all(&work_dir).expect("the work folder is created");
    work_dir
}

fn write_site_file(folder_path: &Path, relative_path: &str, file_text: &str) {
    let file_path = folder_path.join(relative_path);
    std::fs::create_dir_all(file_path.parent().expect("a parent folder"))
        .expect("the folder is created");
    std::fs::write(file_path, file_text).expect("the file is written");
}

fn run_nphp_compile(arg_items: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        .arg("compile")
        .args(arg_items)
        .output()
        .expect("nphp runs")
}

fn show_path_text(file_path: &Path) -> &str {
    file_path.to_str().expect("a UTF-8 path")
}

/// A small site: two PHP files, a stylesheet and an image.
fn write_small_site(site_path: &Path) {
    write_site_file(
        site_path,
        "index.php",
        "<?php\nrequire __DIR__ . '/lib/greet.php';\necho greet_visitor('nphp');\n",
    );
    write_site_file(
        site_path,
        "lib/greet.php",
        "<?php\nfunction greet_visitor(string $visitor_name): string { return \"Hello, $visitor_name\\n\"; }\n",
    );
    write_site_file(site_path, "css/site.css", "body { margin: 0 }\n");
    write_site_file(site_path, "img/logo.png", "not really a png");
}

#[test]
fn test_compile_folder_into_bundle() {
    let work_dir = create_work_dir("folder");
    let site_path = work_dir.join("site");
    write_small_site(&site_path);
    let bundle_path = work_dir.join("site.nphpc");
    let compile_output = run_nphp_compile(&[
        show_path_text(&site_path),
        "-o",
        show_path_text(&bundle_path),
        "--data",
        "*.css",
    ]);
    assert!(
        compile_output.status.success(),
        "{}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let bundle_bytes = std::fs::read(&bundle_path).expect("the bundle is written");
    let bundle_view = open_bundle(&bundle_bytes).expect("the bundle opens");
    let entry_items: Vec<(String, EntryKind)> = bundle_view
        .list_entries()
        .map(|bundle_entry| {
            (
                String::from_utf8_lossy(bundle_entry.relative_path).into_owned(),
                bundle_entry.entry_kind,
            )
        })
        .collect();
    assert_eq!(
        entry_items,
        vec![
            ("css/site.css".to_string(), EntryKind::DataFile),
            ("index.php".to_string(), EntryKind::ScriptFile),
            ("lib/greet.php".to_string(), EntryKind::ScriptFile),
        ]
    );
    let greet_entry = bundle_view
        .find_entry(b"lib/greet.php")
        .expect("greet.php is bundled");
    assert_eq!(
        greet_entry.source_bytes,
        std::fs::read(site_path.join("lib/greet.php")).expect("the source is read")
    );
    assert!(!greet_entry.unit_bytes.is_empty());
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_same_folder_gives_byte_identical_bundle() {
    let work_dir = create_work_dir("identical");
    let first_path = work_dir.join("first");
    let second_path = work_dir.join("somewhere/else/second");
    write_small_site(&first_path);
    write_small_site(&second_path);
    let mut bundle_bytes_items = Vec::new();
    for (site_path, bundle_name) in [
        (&first_path, "one.nphpc"),
        (&first_path, "two.nphpc"),
        (&second_path, "three.nphpc"),
    ] {
        let bundle_path = work_dir.join(bundle_name);
        let compile_output = run_nphp_compile(&[
            show_path_text(site_path),
            "-o",
            show_path_text(&bundle_path),
        ]);
        assert!(compile_output.status.success());
        bundle_bytes_items.push(std::fs::read(&bundle_path).expect("the bundle is written"));
    }
    // The same files compiled again, or in another folder, give the same
    // bytes: no time, no absolute path.
    assert_eq!(bundle_bytes_items[0], bundle_bytes_items[1]);
    assert_eq!(bundle_bytes_items[0], bundle_bytes_items[2]);
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_every_error_is_reported_and_no_bundle_written() {
    let work_dir = create_work_dir("errors");
    let site_path = work_dir.join("site");
    write_small_site(&site_path);
    write_site_file(&site_path, "broken/parse.php", "<?php\nfunction f() {\n");
    write_site_file(
        &site_path,
        "broken/fatal.php",
        "<?php\nclass A { function f() {} function f() {} }\n",
    );
    write_site_file(
        &site_path,
        "broken/loop.php",
        "<?php\nfunction g() {\n    break;\n}\n",
    );
    let bundle_path = work_dir.join("site.nphpc");
    let compile_output = run_nphp_compile(&[
        show_path_text(&site_path),
        "-o",
        show_path_text(&bundle_path),
    ]);
    assert_eq!(compile_output.status.code(), Some(1));
    assert!(!bundle_path.exists(), "no bundle is written");
    let error_text = String::from_utf8_lossy(&compile_output.stderr);
    for (relative_path, php_message) in [
        (
            "broken/parse.php",
            "Parse error: Unclosed '{' on line 2 in {path} on line 3",
        ),
        (
            "broken/fatal.php",
            "Fatal error: Cannot redeclare A::f() in {path} on line 2",
        ),
        (
            "broken/loop.php",
            "Fatal error: 'break' not in the 'loop' or 'switch' context in {path} on line 3",
        ),
    ] {
        let expected_line =
            php_message.replace("{path}", show_path_text(&site_path.join(relative_path)));
        assert!(
            error_text.contains(&expected_line),
            "missing {expected_line:?} in:\n{error_text}"
        );
    }
    assert!(
        error_text.contains("3 files with errors; no bundle written"),
        "{error_text}"
    );
    let _ = std::fs::remove_dir_all(&work_dir);
}

/// The messages are PHP's own: each matches what `php -l` prints for the
/// file (when PHP 8.5 is installed).
#[test]
fn test_error_messages_match_php_lint() {
    let Some(php_binary) = find_php_binary() else {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "no PHP 8.5 binary (php or php8.5) found on PATH"
        );
        eprintln!("skipped: no PHP 8.5 binary found on PATH");
        return;
    };
    let work_dir = create_work_dir("lint");
    let site_path = work_dir.join("site");
    write_site_file(&site_path, "parse.php", "<?php\n$x = );\n");
    write_site_file(
        &site_path,
        "fatal.php",
        "<?php\nclass A { function f() {} function f() {} }\n",
    );
    let compile_output = run_nphp_compile(&[
        show_path_text(&site_path),
        "-o",
        show_path_text(&work_dir.join("site.nphpc")),
    ]);
    let error_text = String::from_utf8_lossy(&compile_output.stderr);
    for file_name in ["parse.php", "fatal.php"] {
        let file_path = site_path.join(file_name);
        let php_output = Command::new(&php_binary)
            .args(["-n", "-l", show_path_text(&file_path)])
            .output()
            .expect("php runs");
        let php_text = String::from_utf8_lossy(&php_output.stdout);
        let php_message = php_text
            .lines()
            .find(|output_line| !output_line.is_empty())
            .expect("php prints an error");
        assert!(
            error_text.contains(php_message),
            "missing PHP's {php_message:?} in:\n{error_text}"
        );
    }
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_base_bundle_leaves_out_its_files() {
    let work_dir = create_work_dir("base");
    let core_path = work_dir.join("core");
    write_small_site(&core_path);
    let core_bundle_path = work_dir.join("core.nphpc");
    let core_output = run_nphp_compile(&[
        show_path_text(&core_path),
        "-o",
        show_path_text(&core_bundle_path),
        "--data",
        "*.css",
    ]);
    assert!(core_output.status.success());

    // The site: the core's files as they are, and its own.
    let site_path = work_dir.join("site");
    write_small_site(&site_path);
    write_site_file(
        &site_path,
        "config.php",
        "<?php\nconst SITE_NAME = 'one';\n",
    );
    write_site_file(&site_path, "css/own.css", "p { color: blue }\n");
    let site_bundle_path = work_dir.join("site.nphpc");
    let site_output = run_nphp_compile(&[
        show_path_text(&site_path),
        "--base",
        show_path_text(&core_bundle_path),
        "-o",
        show_path_text(&site_bundle_path),
        "--data",
        "*.css",
    ]);
    assert!(
        site_output.status.success(),
        "{}",
        String::from_utf8_lossy(&site_output.stderr)
    );
    let site_bytes = std::fs::read(&site_bundle_path).expect("the site bundle is written");
    let site_view = open_bundle(&site_bytes).expect("the site bundle opens");
    let path_items: Vec<&[u8]> = site_view
        .list_entries()
        .map(|bundle_entry| bundle_entry.relative_path)
        .collect();
    assert_eq!(path_items, vec![&b"config.php"[..], b"css/own.css"]);

    // A core file changed in the site is an error naming it, even one
    // that is not PHP.
    write_site_file(
        &site_path,
        "lib/greet.php",
        "<?php\nfunction greet_visitor() {}\n",
    );
    write_site_file(&site_path, "css/site.css", "body { margin: 1px }\n");
    let changed_output = run_nphp_compile(&[
        show_path_text(&site_path),
        "--base",
        show_path_text(&core_bundle_path),
        "-o",
        show_path_text(&work_dir.join("changed.nphpc")),
    ]);
    assert_eq!(changed_output.status.code(), Some(1));
    let error_text = String::from_utf8_lossy(&changed_output.stderr);
    for changed_path in ["lib/greet.php", "css/site.css"] {
        let expected_text = format!(
            "{} differs from the same file in the base bundle",
            show_path_text(&site_path.join(changed_path))
        );
        assert!(error_text.contains(&expected_text), "{error_text}");
    }
    assert!(!work_dir.join("changed.nphpc").exists());
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_damaged_base_bundle_is_an_error() {
    let work_dir = create_work_dir("damaged");
    let site_path = work_dir.join("site");
    write_small_site(&site_path);
    let base_path = work_dir.join("base.nphpc");
    std::fs::write(&base_path, b"NPHPBNDL and then nothing useful").expect("written");
    let compile_output = run_nphp_compile(&[
        show_path_text(&site_path),
        "--base",
        show_path_text(&base_path),
        "-o",
        show_path_text(&work_dir.join("site.nphpc")),
    ]);
    assert_eq!(compile_output.status.code(), Some(1));
    let error_text = String::from_utf8_lossy(&compile_output.stderr);
    assert!(error_text.contains("the base bundle"), "{error_text}");
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn test_compile_usage_errors() {
    assert_eq!(run_nphp_compile(&[]).status.code(), Some(2));
    assert_eq!(run_nphp_compile(&["folder"]).status.code(), Some(2));
    assert_eq!(run_nphp_compile(&["folder", "-o"]).status.code(), Some(2));
    assert_eq!(
        run_nphp_compile(&["folder", "-o", "x", "--bogus"])
            .status
            .code(),
        Some(2)
    );
    let missing_output = run_nphp_compile(&["/nphp/no/such/folder", "-o", "/tmp/x.nphpc"]);
    assert_eq!(missing_output.status.code(), Some(1));
    assert!(run_nphp_compile(&["--help"]).status.success());
}

fn find_php_binary() -> Option<String> {
    ["php8.5", "php"].into_iter().find_map(|binary_name| {
        let version_output = Command::new(binary_name)
            .args([
                "-n",
                "-r",
                "echo PHP_MAJOR_VERSION . '.' . PHP_MINOR_VERSION;",
            ])
            .output()
            .ok()?;
        (version_output.stdout == b"8.5").then(|| binary_name.to_string())
    })
}
