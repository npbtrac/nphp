//! PHP settings as JSON (`--settings`, #20): a script sees them as PHP
//! 8.5 sees the same settings given with `-d`, `-d` wins over them, a
//! bad file stops nphp before anything runs, and a setting that changes
//! how files compile must match every layer of the site.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn create_work_dir(test_name: &str) -> PathBuf {
    let work_dir = std::env::temp_dir().join(format!(
        "nphp-setting-json-{test_name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work_dir);
    std::fs::create_dir_all(&work_dir).expect("the work folder is created");
    work_dir
}

fn show_path_text(file_path: &Path) -> &str {
    file_path.to_str().expect("a UTF-8 path")
}

fn run_nphp(arg_items: &[&str], current_dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(arg_items)
        .current_dir(current_dir)
        .output()
        .expect("nphp runs")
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

/// What the script prints: the settings, then `ini_set()`,
/// `ini_restore()` and `ini_get_all()` on them, which see the JSON
/// values as the startup values, as PHP sees `-d` ones.
const SHOW_SCRIPT_SOURCE: &str = r#"<?php
foreach (['memory_limit', 'precision', 'display_errors', 'html_errors', 'date.timezone',
          'error_reporting', 'arg_separator.output', 'serialize_precision'] as $name) {
    echo $name, '=', var_export(ini_get($name), true), "\n";
}
echo 1/3, ' ', date_default_timezone_get(), "\n";
var_dump(ini_set('precision', '3'), ini_get('precision'), 1/3);
ini_restore('precision');
var_dump(ini_get('precision'));
var_dump(ini_get_all('date')['date.timezone']);
var_dump(ini_set('memory_limit', '1G'), ini_get('memory_limit'));
"#;

#[test]
fn check_json_settings_match_php() {
    let Some(php_binary) = find_php_binary() else {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "no PHP 8.5 binary (php or php8.5) found on PATH"
        );
        eprintln!("skipped: no PHP 8.5 binary found on PATH");
        return;
    };
    let work_dir = create_work_dir("match");
    std::fs::write(work_dir.join("show.php"), SHOW_SCRIPT_SOURCE).unwrap();
    std::fs::write(
        work_dir.join("site.json"),
        r#"{
            "memory_limit": "256M",
            "precision": 5,
            "display_errors": false,
            "html_errors": true,
            "date.timezone": "Asia/Ho_Chi_Minh",
            "error_reporting": 22527,
            "arg_separator.output": "&amp;",
            "serialize_precision": -1
        }"#,
    )
    .unwrap();
    // -d wins over the JSON.
    let nphp_output = run_nphp(
        &[
            "run",
            "-n",
            "--settings",
            "site.json",
            "-d",
            "arg_separator.output=;",
            "show.php",
        ],
        &work_dir,
    );
    // PHP with the same settings as -d; `false` is `Off`.
    let php_output = Command::new(&php_binary)
        .args([
            "-n",
            "-d",
            "memory_limit=256M",
            "-d",
            "precision=5",
            "-d",
            "display_errors=Off",
            "-d",
            "html_errors=On",
            "-d",
            "date.timezone=Asia/Ho_Chi_Minh",
            "-d",
            "error_reporting=22527",
            "-d",
            "arg_separator.output=;",
            "-d",
            "serialize_precision=-1",
            "show.php",
        ])
        .current_dir(&work_dir)
        .output()
        .expect("php runs");
    assert_eq!(
        String::from_utf8_lossy(&nphp_output.stdout),
        String::from_utf8_lossy(&php_output.stdout),
        "nphp's stderr: {}",
        String::from_utf8_lossy(&nphp_output.stderr)
    );
    assert!(nphp_output.status.success());
    let _ = std::fs::remove_dir_all(&work_dir);
}

#[test]
fn check_bad_settings_stop_before_running() {
    let work_dir = create_work_dir("bad");
    std::fs::write(work_dir.join("show.php"), "<?php echo 'ran';\n").unwrap();
    let error_item_list: &[(&str, &str)] = &[
        (
            "{\"memory_limit\": \"1G\",\n \"memory_limt\": \"2G\"}",
            "\"memory_limt\" is not a PHP setting this nphp knows",
        ),
        (
            "{\"precision\": {\"value\": 3}}",
            "the setting \"precision\" is an object; give a string, a number, true or false",
        ),
        (
            "{\"precision\": 3,\n  \"precision\": 4}",
            "line 2, column 3: the key \"precision\" is given twice",
        ),
        (
            "{\"precision\": 3",
            "line 1, column 16: expected ',' or '}'",
        ),
        (
            "\"precision=3\"",
            "it must be an object of settings, as in {\"memory_limit\": \"256M\"}, not a string",
        ),
    ];
    for (document_text, expected_error) in error_item_list {
        std::fs::write(work_dir.join("bad.json"), document_text).unwrap();
        let nphp_output = run_nphp(&["run", "--settings", "bad.json", "show.php"], &work_dir);
        assert_eq!(nphp_output.status.code(), Some(1), "{document_text}");
        assert_eq!(nphp_output.stdout, b"", "{document_text}");
        assert_eq!(
            String::from_utf8_lossy(&nphp_output.stderr),
            format!("nphp run: the settings file bad.json: {expected_error}\n")
        );
    }
    let missing_output = run_nphp(
        &["run", "--settings", "missing.json", "show.php"],
        &work_dir,
    );
    assert_eq!(missing_output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&missing_output.stderr)
            .starts_with("nphp run: cannot read the settings file missing.json: "),
        "{}",
        String::from_utf8_lossy(&missing_output.stderr)
    );
    let _ = std::fs::remove_dir_all(&work_dir);
}

/// A layer compiled with `short_open_tag=1` (what `nphp compile` records)
/// runs only where the setting agrees, wherever the setting comes from.
#[test]
fn check_compile_setting_must_match_layers() {
    let work_dir = create_work_dir("layers");
    let site_dir = work_dir.join("site");
    std::fs::create_dir_all(&site_dir).unwrap();
    std::fs::write(site_dir.join("index.php"), "<?php echo 'from the layer';\n").unwrap();
    let compile_output = run_nphp(&["compile", "site", "-o", "site.bundle"], &work_dir);
    assert!(compile_output.status.success());
    let bundle_path = work_dir.join("site.bundle");
    let mismatch_text = format!(
        "nphp run: the setting short_open_tag is off here, but the layer {} was compiled with it on; set short_open_tag=1 for this site\n",
        show_path_text(&bundle_path)
    );
    std::fs::write(work_dir.join("off.json"), r#"{"short_open_tag": false}"#).unwrap();
    std::fs::write(work_dir.join("on.json"), r#"{"short_open_tag": "On"}"#).unwrap();
    let run_site = |extra_items: &[&str]| {
        // -n: no php.ini of the machine (CI's sets short_open_tag=Off).
        let mut arg_items = vec!["run", "-n"];
        arg_items.extend_from_slice(extra_items);
        arg_items.extend_from_slice(&[
            "--bundle",
            show_path_text(&bundle_path),
            "--mount",
            "site",
            "site/index.php",
        ]);
        run_nphp(&arg_items, &work_dir)
    };
    for refused_items in [
        &["--settings", "off.json"][..],
        &["-d", "short_open_tag=0"],
        // -d wins over the JSON.
        &["--settings", "on.json", "-d", "short_open_tag=off"],
    ] {
        let refused_output = run_site(refused_items);
        assert_eq!(refused_output.status.code(), Some(1), "{refused_items:?}");
        assert_eq!(refused_output.stdout, b"", "{refused_items:?}");
        assert_eq!(
            String::from_utf8_lossy(&refused_output.stderr),
            mismatch_text,
            "{refused_items:?}"
        );
    }
    for accepted_items in [
        &[][..],
        &["--settings", "on.json"],
        &["--settings", "off.json", "-d", "short_open_tag=1"],
    ] {
        let accepted_output = run_site(accepted_items);
        assert_eq!(
            String::from_utf8_lossy(&accepted_output.stdout),
            "from the layer",
            "{accepted_items:?}: {}",
            String::from_utf8_lossy(&accepted_output.stderr)
        );
    }
    let _ = std::fs::remove_dir_all(&work_dir);
}
