//! Differential tests: every `.php` file under `tests/differential_run/` is
//! run with real PHP and with `nphp run`, and the two must agree byte for
//! byte on standard output, standard error and the exit code.
//!
//! Each script also runs from a bundle of its own, mounted at its folder
//! (`nphp run --bundle-round-trip`, #20), and must print exactly what the
//! normal run prints.
//!
//! A new test is added by dropping a `.php` file into that folder (any
//! depth). Run only some of them with `NPHP_RUN_FILTER=<part of the path>`
//! (several parts separated by commas).
//!
//! PHP 8.5 is the reference, and every newer PHP found on `PATH` is
//! compared too. Without any, the test is skipped, unless
//! `NPHP_REQUIRE_PHP=1` (as in CI) makes that a failure.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The settings both engines run with: the same as php-src's test runner,
/// so that warnings and errors are printed to standard output, in plain
/// text, and nothing depends on a local `php.ini`. `include_path` is set
/// too: its default is a path of the PHP build (`/usr/share/php` in
/// Ubuntu's, `/usr/local/lib/php` in the official image).
const INI_SETTING_ITEMS: &[&str] = &[
    "include_path=.",
    "display_errors=1",
    "display_startup_errors=1",
    "error_reporting=-1",
    "html_errors=0",
    "log_errors=0",
    "output_buffering=0",
    "precision=14",
    "serialize_precision=-1",
];

#[test]
fn check_nphp_run_matches_php() {
    let php_binary_items = find_installed_php_items();
    if php_binary_items.is_empty() {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "no PHP 8.5+ binary (php or php8.5) found on PATH"
        );
        eprintln!("skipped: no PHP 8.5+ binary found on PATH");
        return;
    }

    let script_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/differential_run")
        .canonicalize()
        .expect("the tests/differential_run folder exists");
    let mut script_path_items = Vec::new();
    collect_script_path_items(&script_dir, &mut script_path_items);
    script_path_items.sort();
    if let Ok(filter_text) = std::env::var("NPHP_RUN_FILTER") {
        // Several parts may be given, separated by commas.
        script_path_items.retain(|script_path| {
            let path_text = script_path.to_string_lossy();
            filter_text
                .split(',')
                .any(|filter_part| path_text.contains(filter_part))
        });
    }
    assert!(
        !script_path_items.is_empty(),
        "no .php files in {}",
        script_dir.display()
    );

    let mut mismatch_items = Vec::new();
    for script_path in &script_path_items {
        let nphp_output = run_script_with_nphp(script_path, false);
        let bundle_output = run_script_with_nphp(script_path, true);
        if let Some(mismatch_text) = describe_output_mismatch(&nphp_output, &bundle_output) {
            mismatch_items.push(format!(
                "{} (from a bundle, vs a normal run):\n{mismatch_text}",
                script_path
                    .strip_prefix(&script_dir)
                    .unwrap_or(script_path)
                    .display()
            ));
        }
        for php_binary in &php_binary_items {
            let php_output = run_script_with_php(php_binary, script_path);
            if let Some(mismatch_text) = describe_output_mismatch(&php_output, &nphp_output) {
                mismatch_items.push(format!(
                    "{} (vs {php_binary}):\n{mismatch_text}",
                    script_path
                        .strip_prefix(&script_dir)
                        .unwrap_or(script_path)
                        .display()
                ));
            }
        }
    }
    eprintln!(
        "compared {} scripts against {}",
        script_path_items.len(),
        php_binary_items.join(", ")
    );
    assert!(
        mismatch_items.is_empty(),
        "{} of {} scripts differ from PHP:\n\n{}",
        mismatch_items.len(),
        script_path_items.len() * php_binary_items.len(),
        mismatch_items.join("\n\n")
    );
}

/// The extensions nphp has that a PHP build may have as shared modules,
/// which `php -n` doesn't load by itself.
const SHARED_EXTENSION_ITEMS: &[&str] = &[
    "ctype",
    "json",
    "hash",
    "filter",
    "random",
    "pcre",
    "mbstring",
    "iconv",
    "tokenizer",
    "xml",
    "dom",
    "simplexml",
    "xsl",
    "xmlwriter",
    "zip",
    "phar",
    "curl",
    "openssl",
    "fileinfo",
    "mysqlnd",
    "pdo",
    "pdo_sqlite",
    "pdo_mysql",
    "pdo_pgsql",
    "mysqli",
    "gd",
    "exif",
    "intl",
    "ftp",
];

fn run_script_with_php(php_binary: &str, script_path: &Path) -> Output {
    let mut php_command = Command::new(php_binary);
    php_command.arg("-n");
    for ini_setting in INI_SETTING_ITEMS {
        php_command.args(["-d", ini_setting]);
    }
    for extension_name in find_shared_extension_items(php_binary) {
        php_command.args(["-d", &format!("extension={extension_name}")]);
    }
    run_in_script_dir(php_command.arg(script_path), script_path)
}

/// `nphp run`; with `is_bundle_round_trip`, from a bundle of the script
/// alone, mounted at its folder.
fn run_script_with_nphp(script_path: &Path, is_bundle_round_trip: bool) -> Output {
    let mut nphp_command = Command::new(env!("CARGO_BIN_EXE_nphp"));
    nphp_command.args(["run", "-n"]);
    if is_bundle_round_trip {
        nphp_command.arg("--bundle-round-trip");
    }
    for ini_setting in INI_SETTING_ITEMS {
        nphp_command.args(["-d", ini_setting]);
    }
    run_in_script_dir(nphp_command.arg(script_path), script_path)
}

/// Runs from the script's own folder, as php-src's test runner does, so
/// relative includes behave the same in both engines.
fn run_in_script_dir(engine_command: &mut Command, script_path: &Path) -> Output {
    engine_command
        .current_dir(script_path.parent().expect("a script is inside a folder"))
        .output()
        .unwrap_or_else(|run_error| panic!("cannot run {engine_command:?}: {run_error}"))
}

/// Explains how nphp's result differs from PHP's, or `None` if it doesn't.
fn describe_output_mismatch(php_output: &Output, nphp_output: &Output) -> Option<String> {
    let mut difference_items = Vec::new();
    if nphp_output.status.code() == Some(3) {
        difference_items.push(format!(
            "  nphp doesn't support this yet: {}",
            String::from_utf8_lossy(&nphp_output.stderr).trim()
        ));
    }
    if php_output.status.code() != nphp_output.status.code() {
        difference_items.push(format!(
            "  exit code: php {:?}, nphp {:?}",
            php_output.status.code(),
            nphp_output.status.code()
        ));
    }
    for (stream_name, php_byte_slice, nphp_byte_slice) in [
        ("stdout", &php_output.stdout, &nphp_output.stdout),
        ("stderr", &php_output.stderr, &nphp_output.stderr),
    ] {
        if php_byte_slice != nphp_byte_slice {
            difference_items.push(format!(
                "  {stream_name}:\n{}\n    php:  {}\n    nphp: {}",
                describe_first_difference(php_byte_slice, nphp_byte_slice),
                escape_output_text(php_byte_slice),
                escape_output_text(nphp_byte_slice)
            ));
        }
    }
    (!difference_items.is_empty()).then(|| difference_items.join("\n"))
}

/// Shows output on one line, with newlines and control bytes visible.
/// The first line where the two outputs part, with the line before it,
/// so a mismatch past the escaped prefix below still shows its cause.
fn describe_first_difference(php_byte_slice: &[u8], nphp_byte_slice: &[u8]) -> String {
    let php_line_items: Vec<&[u8]> = php_byte_slice
        .split(|output_byte| *output_byte == b'\n')
        .collect();
    let nphp_line_items: Vec<&[u8]> = nphp_byte_slice
        .split(|output_byte| *output_byte == b'\n')
        .collect();
    let line_index = php_line_items
        .iter()
        .zip(nphp_line_items.iter())
        .position(|(php_line, nphp_line)| php_line != nphp_line)
        .unwrap_or_else(|| php_line_items.len().min(nphp_line_items.len()));
    let read_line = |line_items: &[&[u8]], wanted_index: usize| match line_items.get(wanted_index) {
        Some(line_bytes) => format!("\"{}\"", line_bytes.escape_ascii()),
        None => "(output ends)".to_string(),
    };
    let mut description_text = format!("    first difference at line {}:", line_index + 1);
    if line_index > 0 {
        description_text.push_str(&format!(
            "\n      before: {}",
            read_line(&php_line_items, line_index - 1)
        ));
    }
    description_text.push_str(&format!(
        "\n      php:    {}\n      nphp:   {}",
        read_line(&php_line_items, line_index),
        read_line(&nphp_line_items, line_index)
    ));
    description_text
}

fn escape_output_text(output_byte_slice: &[u8]) -> String {
    let escaped_text: String = output_byte_slice.escape_ascii().to_string();
    let char_limit = 2000;
    if escaped_text.len() > char_limit {
        format!(
            "\"{}\"... ({} bytes)",
            &escaped_text[..char_limit],
            output_byte_slice.len()
        )
    } else {
        format!("\"{escaped_text}\"")
    }
}

fn collect_script_path_items(dir_path: &Path, script_path_items: &mut Vec<PathBuf>) {
    let dir_entry_iter = std::fs::read_dir(dir_path)
        .unwrap_or_else(|read_error| panic!("cannot read {}: {read_error}", dir_path.display()));
    for dir_entry in dir_entry_iter {
        let entry_path = dir_entry.expect("a readable folder entry").path();
        if entry_path.is_dir() {
            collect_script_path_items(&entry_path, script_path_items);
        } else if entry_path
            .extension()
            .is_some_and(|file_extension| file_extension == "php")
        {
            script_path_items.push(entry_path);
        }
    }
}

/// Every PHP 8.5+ binary on `PATH` (`php`, `php8.5`, ...), one per version.
fn find_installed_php_items() -> Vec<String> {
    let mut found_items: Vec<(String, (u32, u32))> = Vec::new();
    for binary_name in ["php", "php8.5", "php8.6", "php9.0"] {
        if let Some(php_version) = read_php_version(binary_name)
            && php_version >= (8, 5)
            && !found_items
                .iter()
                .any(|(_, found_version)| *found_version == php_version)
        {
            found_items.push((binary_name.to_string(), php_version));
        }
    }
    found_items.sort_by_key(|(_, found_version)| *found_version);
    found_items
        .into_iter()
        .map(|(binary_name, _)| binary_name)
        .collect()
}

/// The extensions of [`SHARED_EXTENSION_ITEMS`] that `php -n` lacks but
/// that are in the binary's extension folder, so both engines have them.
fn find_shared_extension_items(php_binary: &str) -> Vec<String> {
    let Ok(command_output) = Command::new(php_binary)
        .args([
            "-n",
            "-r",
            "echo ini_get('extension_dir'), PHP_EOL, implode(',', get_loaded_extensions());",
        ])
        .output()
    else {
        return Vec::new();
    };
    let output_text = String::from_utf8_lossy(&command_output.stdout).into_owned();
    let (extension_dir, loaded_text) = output_text.split_once('\n').unwrap_or((&output_text, ""));
    let loaded_items: Vec<String> = loaded_text
        .trim()
        .split(',')
        .map(|loaded_name| loaded_name.to_ascii_lowercase())
        .collect();
    SHARED_EXTENSION_ITEMS
        .iter()
        .filter(|extension_name| {
            !loaded_items
                .iter()
                .any(|loaded_name| loaded_name == *extension_name)
        })
        .filter(|extension_name| {
            Path::new(extension_dir.trim())
                .join(format!("{extension_name}.so"))
                .exists()
        })
        .map(|extension_name| extension_name.to_string())
        .collect()
}

fn read_php_version(binary_name: &str) -> Option<(u32, u32)> {
    let command_output = Command::new(binary_name)
        .args([
            "-n",
            "-r",
            "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;",
        ])
        .output()
        .ok()?;
    let version_text = String::from_utf8(command_output.stdout).ok()?;
    let (major_text, minor_text) = version_text.trim().split_once('.')?;
    Some((major_text.parse().ok()?, minor_text.parse().ok()?))
}
