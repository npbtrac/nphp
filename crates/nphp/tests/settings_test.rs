//! The settings (epic 16, #126, story 4), in both modes: `-d`, `-c`, `-n`,
//! `PHPRC` and `PHP_INI_SCAN_DIR`, as PHP 8.5.13's command line reads
//! them (each answer here is PHP's own, with the test's folder as
//! `ROOT`), and a compiled program, which has the settings it was
//! compiled with and reads no ini file, no `PHPRC` and no scan folder
//! when it runs. Ini files and values nphp can't read end with nphp's
//! error, never a crash. `comparison/same_output/settings.php` checks the
//! functions of the settings against PHP itself.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The script every case runs: what the settings are, and two messages.
const MAIN_SCRIPT: &str = r#"<?php
echo 'display_errors=', ini_get('display_errors'), "\n";
echo 'error_reporting=', ini_get('error_reporting'), ' ', error_reporting(), "\n";
echo 'log_errors=', ini_get('log_errors'), "\n";
echo 'memory_limit=', ini_get('memory_limit'), "\n";
echo 'max_execution_time=', ini_get('max_execution_time'), "\n";
echo 'site.name=', get_cfg_var('site.name'), "\n";
echo 'site.mask=', get_cfg_var('site.mask'), "\n";
echo 'loaded=', php_ini_loaded_file(), "\n";
echo 'scanned=', php_ini_scanned_files(), "\n";
echo $missing_value;
trigger_error('a notice');
echo "end\n";
"#;

/// The site's ini file, in `conf/php.ini`.
const SITE_INI: &str = "; the site's settings
[PHP]
memory_limit = 64M
error_reporting = E_ALL & ~E_NOTICE
display_errors = stderr
log_errors = On
max_execution_time = 30
site.name = \"the ${SITE_PART:-main} site\"
site.mask = (1 | 4) ^ 2
[HOST=example.com]
memory_limit = 1M
";

/// The files of the test's folder: the script, the ini file, two scan
/// folders (a file not ending in `.ini` is not read), and an ini file
/// only a compiled program could wrongly read when it runs.
const FOLDER_FILES: &[(&str, &str)] = &[
    ("main.php", MAIN_SCRIPT),
    ("conf/php.ini", SITE_INI),
    ("scan_one/a.ini", "memory_limit = 48M\n"),
    ("scan_one/b.ini", "display_errors = Off\n"),
    ("scan_two/c.ini", "log_errors = 0\nsite.name = scanned\n"),
    ("scan_two/ignored.txt", "memory_limit=1M\n"),
    ("late/php.ini", "memory_limit = 1M\ndisplay_errors = 0\n"),
];

/// One way to start the script: the environment, the options, and what
/// PHP prints.
struct SettingCase {
    case_name: &'static str,
    environment_items: &'static [(&'static str, &'static str)],
    option_items: &'static [&'static str],
    expected_output: &'static str,
    expected_errors: &'static str,
}

const SETTING_CASES: &[SettingCase] = &[
    SettingCase {
        case_name: "-c with a folder",
        environment_items: &[],
        option_items: &["-c", "conf"],
        expected_output: "display_errors=stderr
error_reporting=30711 30711
log_errors=1
memory_limit=64M
max_execution_time=0
site.name=the main site
site.mask=7
loaded=ROOT/conf/php.ini
scanned=
end
",
        expected_errors:
            "PHP Warning:  Undefined variable $missing_value in ROOT/main.php on line 11
Warning: Undefined variable $missing_value in ROOT/main.php on line 11
PHP Notice:  a notice in ROOT/main.php on line 12
Notice: a notice in ROOT/main.php on line 12
",
    },
    SettingCase {
        case_name: "PHPRC with a file, and two scan folders",
        environment_items: &[
            ("PHPRC", "conf/php.ini"),
            ("PHP_INI_SCAN_DIR", "scan_one:scan_two"),
        ],
        option_items: &[],
        expected_output: "display_errors=
error_reporting=30711 30711
log_errors=0
memory_limit=48M
max_execution_time=0
site.name=scanned
site.mask=7
loaded=ROOT/conf/php.ini
scanned=scan_one/a.ini,
scan_one/b.ini,
scan_two/c.ini

end
",
        expected_errors: "",
    },
    SettingCase {
        case_name: "-n with -d",
        environment_items: &[("PHPRC", "conf"), ("PHP_INI_SCAN_DIR", "scan_one")],
        option_items: &[
            "-n",
            "-d",
            "memory_limit=-1",
            "-d",
            "display_errors",
            "-d",
            "error_reporting=E_ALL & ~E_WARNING",
        ],
        expected_output: "display_errors=1
error_reporting=30717 30717
log_errors=0
memory_limit=-1
max_execution_time=0
site.name=
site.mask=
loaded=
scanned=

Notice: a notice in ROOT/main.php on line 12
end
",
        expected_errors: "",
    },
    SettingCase {
        case_name: "-d after -c, and a variable of the environment",
        environment_items: &[("SITE_PART", "other")],
        option_items: &[
            "-c",
            "conf/php.ini",
            "-dlog_errors=0",
            "-d",
            "site.mask=defined",
        ],
        expected_output: "display_errors=stderr
error_reporting=30711 30711
log_errors=0
memory_limit=64M
max_execution_time=0
site.name=the other site
site.mask=defined
loaded=ROOT/conf/php.ini
scanned=
end
",
        expected_errors: "Warning: Undefined variable $missing_value in ROOT/main.php on line 11
Notice: a notice in ROOT/main.php on line 12
",
    },
    SettingCase {
        case_name: "-c with a file that is not there",
        environment_items: &[],
        option_items: &["-c", "conf/missing.ini"],
        expected_output: "display_errors=1
error_reporting= 30719
log_errors=0
memory_limit=128M
max_execution_time=0
site.name=
site.mask=
loaded=
scanned=

Warning: Undefined variable $missing_value in ROOT/main.php on line 11

Notice: a notice in ROOT/main.php on line 12
end
",
        expected_errors: "",
    },
];

fn create_test_folder(test_name: &str) -> PathBuf {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-settings-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    // The path PHP prints: every link followed.
    test_folder.canonicalize().expect("a full path")
}

fn write_folder_files(test_folder: &Path, folder_files: &[(&str, &str)]) {
    for (file_name, file_text) in folder_files {
        let file_path = test_folder.join(file_name);
        std::fs::create_dir_all(file_path.parent().expect("a folder")).expect("a folder");
        std::fs::write(file_path, file_text).expect("a file");
    }
}

/// A command with no ini file, `PHPRC` or scan folder of the machine.
fn create_command(program_path: &Path, test_folder: &Path) -> Command {
    let mut program_command = Command::new(program_path);
    program_command
        .current_dir(test_folder)
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .env_remove("SITE_PART");
    program_command
}

fn run_nphp(
    test_folder: &Path,
    environment_items: &[(&str, &str)],
    argument_items: &[&str],
) -> Output {
    create_command(Path::new(env!("CARGO_BIN_EXE_nphp")), test_folder)
        .envs(environment_items.iter().copied())
        .args(argument_items)
        .output_within_limit()
        .expect("nphp runs")
}

/// What a run gave: exit code, output, error output, with the test's
/// folder as `ROOT`.
fn describe_run(run_output: &Output, test_folder: &Path) -> (Option<i32>, String, String) {
    let root_text = test_folder.to_string_lossy();
    let describe_bytes =
        |output_bytes: &[u8]| String::from_utf8_lossy(output_bytes).replace(&*root_text, "ROOT");
    (
        run_output.status.code(),
        describe_bytes(&run_output.stdout),
        describe_bytes(&run_output.stderr),
    )
}

#[test]
fn read_settings_as_php_does() {
    let test_folder = create_test_folder("cases");
    write_folder_files(&test_folder, FOLDER_FILES);
    for (case_index, setting_case) in SETTING_CASES.iter().enumerate() {
        let expected_run = (
            Some(0),
            setting_case.expected_output.to_string(),
            setting_case.expected_errors.to_string(),
        );
        let mut argument_items = setting_case.option_items.to_vec();
        argument_items.push("main.php");
        let interpreter_output = run_nphp(
            &test_folder,
            setting_case.environment_items,
            &argument_items,
        );
        assert_eq!(
            describe_run(&interpreter_output, &test_folder),
            expected_run,
            "{} (interpreter mode)",
            setting_case.case_name
        );

        let program_name = format!("program_{case_index}");
        let mut compile_items = vec!["compile"];
        compile_items.extend(setting_case.option_items);
        compile_items.extend(["main.php", "-o", &program_name]);
        let compile_output = run_nphp(&test_folder, setting_case.environment_items, &compile_items);
        assert_eq!(
            compile_output.status.code(),
            Some(0),
            "{}: {}",
            setting_case.case_name,
            String::from_utf8_lossy(&compile_output.stderr)
        );
        // The program has the settings it was compiled with: it reads no
        // ini file, no PHPRC and no scan folder, and the environment's
        // variables were read when it was compiled.
        let program_output = create_command(&test_folder.join(&program_name), &test_folder)
            .env("PHPRC", "late")
            .env("PHP_INI_SCAN_DIR", "scan_one:scan_two")
            .env("SITE_PART", "late")
            .output_within_limit()
            .expect("the program runs");
        assert_eq!(
            describe_run(&program_output, &test_folder),
            expected_run,
            "{} (compiler mode)",
            setting_case.case_name
        );
    }
}

#[test]
fn compile_built_in_settings_without_reading_files() {
    // Compiled with no ini file, the program has PHP's built-in settings,
    // whatever PHPRC says when it runs.
    let test_folder = create_test_folder("built-in");
    write_folder_files(&test_folder, FOLDER_FILES);
    let compile_output = run_nphp(&test_folder, &[], &["compile", "main.php", "-o", "program"]);
    assert_eq!(compile_output.status.code(), Some(0));
    let program_output = create_command(&test_folder.join("program"), &test_folder)
        .env("PHPRC", "conf")
        .env("PHP_INI_SCAN_DIR", "scan_one")
        .output_within_limit()
        .expect("the program runs");
    let (_, program_text, error_text) = describe_run(&program_output, &test_folder);
    assert!(
        program_text.starts_with(
            "display_errors=1\nerror_reporting= 30719\nlog_errors=0\nmemory_limit=128M\n"
        ),
        "{program_text}"
    );
    assert!(
        program_text.contains("\nloaded=\nscanned=\n"),
        "{program_text}"
    );
    assert_eq!(error_text, "");
}

/// Ini files and values nphp can't read: nphp's error and exit 255,
/// before the script runs, in both modes; options with no value: the
/// usage and exit 2. Never a crash.
#[test]
fn refuse_settings_nphp_cant_read() {
    let test_folder = create_test_folder("refused");
    write_folder_files(&test_folder, FOLDER_FILES);
    let huge_expression = format!("x = {}1\n", "(".repeat(100_000));
    let huge_negation = format!("x = {}1\n", "~".repeat(100_000));
    let refused_files: &[(&str, &str, &str)] = &[
        (
            "syntax.ini",
            "memory_limit = 32M\nfoo = = bar\n",
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/syntax.ini on line 2\n",
        ),
        (
            "array.ini",
            "list[] = 1\n",
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/array.ini on line 1\n",
        ),
        (
            "constant.ini",
            "x = PHP_VERSION\n",
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/constant.ini on line 1\n",
        ),
        (
            "quote.ini",
            "\u{7f}a = \"\n\"\n\"\n",
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/quote.ini on line 3\n",
        ),
        (
            "open.ini",
            "a = \"no end\n",
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/open.ini on line 1\n",
        ),
        (
            "nested.ini",
            &huge_expression,
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/nested.ini on line 1\n",
        ),
        (
            "negated.ini",
            &huge_negation,
            "nphp: error: nphp can't read this line of an ini file yet in ROOT/negated.ini on line 1\n",
        ),
        (
            "precision.ini",
            "precision = 17\n",
            "nphp: error: the setting \"precision\" with the value \"17\" is not supported by nphp yet: nphp has PHP's built-in value of it\n",
        ),
    ];
    for (file_name, file_text, expected_errors) in refused_files {
        std::fs::write(test_folder.join(file_name), file_text).expect("a file");
        for argument_items in [
            &["-c", file_name, "main.php"][..],
            &["compile", "-c", file_name, "main.php", "-o", "program"][..],
        ] {
            let run_output = run_nphp(&test_folder, &[], argument_items);
            assert_eq!(
                describe_run(&run_output, &test_folder),
                (Some(255), String::new(), expected_errors.to_string()),
                "{argument_items:?}"
            );
        }
    }
    let refused_defines: &[(&str, &str)] = &[
        (
            "precision=17",
            "nphp: error: the setting \"precision\" with the value \"17\" is not supported by nphp yet: nphp has PHP's built-in value of it\n",
        ),
        (
            "x[]=1",
            "nphp: error: nphp can't read this line of an ini file yet in -d on line 1\n",
        ),
    ];
    for (define_text, expected_errors) in refused_defines {
        let run_output = run_nphp(&test_folder, &[], &["-n", "-d", define_text, "main.php"]);
        assert_eq!(
            describe_run(&run_output, &test_folder),
            (Some(255), String::new(), expected_errors.to_string()),
            "-d {define_text}"
        );
    }
    // PHP's built-in value, and a section for web servers: fine.
    let run_output = run_nphp(
        &test_folder,
        &[],
        &[
            "-n",
            "-d",
            "precision=14",
            "-d",
            "short_open_tag=On",
            "main.php",
        ],
    );
    assert_eq!(run_output.status.code(), Some(0));
    for option_name in ["-c", "-d"] {
        let run_output = run_nphp(&test_folder, &[], &[option_name]);
        assert_eq!(run_output.status.code(), Some(2), "{option_name}");
        assert!(
            String::from_utf8_lossy(&run_output.stderr)
                .starts_with(&format!("nphp: {option_name} takes a value\n")),
            "{option_name}"
        );
    }
}

#[test]
fn refuse_changing_settings_nphp_has_not() {
    let test_folder = create_test_folder("fixed");
    write_folder_files(
        &test_folder,
        &[(
            "fixed.php",
            "<?php\necho \"start\\n\";\necho ini_set('precision', '14'), \"|\\n\";\necho ini_set('precision', '17'), \"|\\n\";\necho \"end\\n\";\n",
        )],
    );
    let expected_run = (
        Some(255),
        "start\n14|\n".to_string(),
        "nphp: error: changing the setting \"precision\" is not supported by nphp yet: nphp has PHP's built-in value of it in fixed.php on line 4\n".to_string(),
    );
    let interpreter_output = run_nphp(&test_folder, &[], &["fixed.php"]);
    assert_eq!(
        describe_run(&interpreter_output, &test_folder),
        expected_run
    );
    let compile_output = run_nphp(
        &test_folder,
        &[],
        &["compile", "fixed.php", "-o", "program"],
    );
    assert_eq!(compile_output.status.code(), Some(0));
    let program_output = create_command(&test_folder.join("program"), &test_folder)
        .output_within_limit()
        .expect("the program runs");
    assert_eq!(describe_run(&program_output, &test_folder), expected_run);
}
